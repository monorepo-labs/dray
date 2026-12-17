//! The public ACP agent registry, and installing an agent from what it lists.
//!
//! One JSON file at `cdn.agentclientprotocol.com`. Each agent names one or
//! more ways to get it: a `binary` archive per platform, an `npx` package, or
//! a `uvx` package. Dray installs into `<config_dir>/acp-agents/<id>/<version>`
//! so a remove takes it all away and nothing lands on the reader's `PATH`.

use super::{install_root, AcpAgent};
use anyhow::{bail, Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use ts_rs::TS;

const REGISTRY_URL: &str = "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";

/// Read at most hourly: the menu opens far more often than agents ship.
static CACHE: LazyLock<crate::harness::ProbeCache<Vec<Listing>>> =
    LazyLock::new(|| crate::harness::ProbeCache::new(Duration::from_secs(3600)));

#[derive(Debug, Clone, Deserialize)]
struct RegistryFile {
    #[serde(default)]
    agents: Vec<Listing>,
}

/// One agent as the registry lists it. Only what installing needs is read.
#[derive(Debug, Clone, Deserialize)]
pub struct Listing {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub distribution: Distribution,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Distribution {
    #[serde(default)]
    pub binary: Option<BTreeMap<String, BinaryTarget>>,
    #[serde(default)]
    pub npx: Option<Package>,
    #[serde(default)]
    pub uvx: Option<Package>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BinaryTarget {
    pub archive: String,
    pub cmd: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Package {
    pub package: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

/// A registry row as Add agent draws it.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct RegistryAgent {
    pub id: String,
    pub label: String,
    pub version: String,
    pub icon: Option<String>,
}

/// The agents this machine could install, minus the ones Dray already runs
/// through a harness of its own.
pub async fn agents() -> Result<Vec<RegistryAgent>> {
    let listings = CACHE.get_or_probe("", fetch).await?;
    Ok(listings
        .into_iter()
        .filter(|l| !BUILT_IN.contains(&l.id.as_str()) && super::valid_id(&l.id) && route(&l.distribution).is_some())
        .map(|l| RegistryAgent {
            label: if l.name.is_empty() { l.id.clone() } else { l.name },
            id: l.id,
            version: l.version,
            icon: l.icon,
        })
        .collect())
}

/// Registry ids for agents Dray already drives through its own harness, each
/// with its own sign-in and models. Offering them again would be two rows for
/// one agent.
const BUILT_IN: &[&str] = &["claude-acp", "codex-acp", "opencode", "opencode-v2", "antigravity-acp", "grok-build"];

async fn fetch() -> Result<Vec<Listing>> {
    let response = crate::http()
        .get(REGISTRY_URL)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .context("couldn't reach the ACP registry")?;
    if !response.status().is_success() {
        bail!("the ACP registry answered {}", response.status());
    }
    let file: RegistryFile = response.json().await.context("couldn't read the ACP registry")?;
    Ok(file.agents)
}

/// This machine's key in a `binary` map: `linux-x86_64`, `darwin-aarch64`.
fn platform() -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    format!("{os}-{}", std::env::consts::ARCH)
}

enum Route<'a> {
    Binary(&'a BinaryTarget),
    Npx(&'a Package),
    Uvx(&'a Package),
}

/// How this machine gets the agent: its own build first, then npm, then uv.
fn route(dist: &Distribution) -> Option<Route<'_>> {
    let key = platform();
    if let Some(targets) = &dist.binary {
        if let Some(target) = targets.get(&key).or_else(|| targets.get(&format!("{key}-musl"))) {
            return Some(Route::Binary(target));
        }
    }
    if let Some(package) = &dist.npx {
        return Some(Route::Npx(package));
    }
    dist.uvx.as_ref().map(Route::Uvx)
}

/// One plain path component: no separator, no `.` or `..`, nothing hidden.
fn safe_component(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
}

/// Installs `id` from the registry and answers the agent to save.
pub async fn install(id: &str) -> Result<AcpAgent> {
    let listings = CACHE.get_or_probe("", fetch).await?;
    let listing = listings
        .iter()
        .find(|l| l.id == id)
        .with_context(|| format!("{id} isn't in the ACP registry"))?;
    let route = route(&listing.distribution).with_context(|| format!("{} has no build for this machine", listing.name))?;
    // Both name a folder that is emptied before the install, so neither may
    // reach outside the agent's own.
    anyhow::ensure!(super::valid_id(id), "{id} isn't an agent id Dray can install");
    let version = if listing.version.is_empty() { "latest" } else { &listing.version };
    anyhow::ensure!(safe_component(version), "{} lists a version Dray can't install under: {version}", listing.name);
    let root = install_root().await?.join(id);
    let dir = root.join(version);

    let (command, args, env) = match route {
        Route::Binary(target) => {
            let program = install_binary(&dir, target).await?;
            (program.to_string_lossy().into_owned(), target.args.clone(), target.env.clone())
        }
        Route::Npx(package) => {
            let program = install_npm(&dir, &package.package).await?;
            (program.to_string_lossy().into_owned(), package.args.clone(), package.env.clone())
        }
        Route::Uvx(package) => {
            let Some(uvx) = super::resolve("uvx").await else {
                bail!("{} needs uv. Install it from https://docs.astral.sh/uv/", listing.name);
            };
            let mut args = vec![package.package.clone()];
            args.extend(package.args.clone());
            (uvx.to_string_lossy().into_owned(), args, package.env.clone())
        }
    };
    sweep(&root, version).await;

    let icon = match &listing.icon {
        Some(url) => inline_icon(url).await,
        None => None,
    };
    Ok(AcpAgent {
        id: id.to_string(),
        label: if listing.name.is_empty() { id.to_string() } else { listing.name.clone() },
        command,
        args,
        env,
        version: Some(listing.version.clone()),
        from_registry: true,
        icon,
    })
}

/// Downloads and unpacks one archive into `dir`, checked against the
/// registry's sha256, and answers the program inside it.
async fn install_binary(dir: &Path, target: &BinaryTarget) -> Result<PathBuf> {
    let stage = dir.with_extension("part");
    let _ = tokio::fs::remove_dir_all(&stage).await;
    tokio::fs::create_dir_all(&stage).await?;
    let name = target.archive.rsplit('/').next().unwrap_or("archive").to_string();
    let archive = stage.join(format!(".download-{name}"));
    download(&target.archive, &archive, target.sha256.as_deref()).await?;

    let (from, into) = (archive.clone(), stage.clone());
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        tokio::task::spawn_blocking(move || -> Result<()> {
            zip::ZipArchive::new(std::fs::File::open(&from)?)?.extract(&into)?;
            Ok(())
        })
        .await
        .context("unpack task failed")??;
    } else if lower.contains(".tar") || lower.ends_with(".tgz") || lower.ends_with(".tbz2") {
        // The system's tar reads every compression a registry archive uses.
        let out = tokio::process::Command::new("tar")
            .arg("-xf")
            .arg(&from)
            .arg("-C")
            .arg(&into)
            .output()
            .await
            .context("couldn't run tar")?;
        if !out.status.success() {
            bail!("couldn't unpack {name}: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
    } else {
        // A bare executable.
        let program = into.join(target.cmd.trim_start_matches("./"));
        tokio::fs::rename(&from, &program).await?;
    }
    let _ = tokio::fs::remove_file(&archive).await;

    let relative = target.cmd.trim_start_matches("./").replace('\\', "/");
    if relative.split('/').any(|part| part == "..") {
        bail!("the registry names a program outside its archive");
    }
    let _ = tokio::fs::remove_dir_all(dir).await;
    tokio::fs::rename(&stage, dir).await.context("couldn't move the agent into place")?;
    let program = dir.join(&relative);
    if !program.is_file() {
        bail!("the archive has no {relative}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = tokio::fs::metadata(&program).await?.permissions();
        perms.set_mode(perms.mode() | 0o755);
        tokio::fs::set_permissions(&program, perms).await?;
    }
    Ok(program)
}

/// Streams `url` to `to`, refusing a file whose sha256 differs from `sha256`.
async fn download(url: &str, to: &Path, sha256: Option<&str>) -> Result<()> {
    let mut response = crate::http()
        .get(url)
        .timeout(Duration::from_secs(600))
        .send()
        .await
        .context("couldn't reach the download server")?;
    if !response.status().is_success() {
        bail!("download failed with status {}", response.status());
    }
    let mut file = tokio::fs::File::create(to).await?;
    let mut hasher = Sha256::new();
    while let Some(chunk) = response.chunk().await.context("the download was interrupted")? {
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    if let Some(want) = sha256 {
        let got = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>();
        if !got.eq_ignore_ascii_case(want) {
            let _ = tokio::fs::remove_file(to).await;
            bail!("the download doesn't match the registry's checksum");
        }
    }
    Ok(())
}

/// `npm install`s `spec` into its own prefix and answers the package's own
/// program there, so it runs without npx fetching it again on every spawn.
async fn install_npm(dir: &Path, spec: &str) -> Result<PathBuf> {
    let Some(npm) = super::resolve(if cfg!(windows) { "npm.cmd" } else { "npm" }).await else {
        bail!("This agent installs with npm. Install Node.js from https://nodejs.org");
    };
    let stage = dir.with_extension("part");
    let _ = tokio::fs::remove_dir_all(&stage).await;
    tokio::fs::create_dir_all(&stage).await?;
    let out = tokio::process::Command::new(&npm)
        .args(["install", "--no-audit", "--no-fund", "--omit=dev", "--prefix"])
        .arg(&stage)
        .arg(spec)
        .env("PATH", crate::harness::agent_path(&npm))
        .stdin(std::process::Stdio::null())
        .output()
        .await
        .context("couldn't run npm")?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        let last = said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
        bail!("npm couldn't install {spec}: {last}");
    }
    let _ = tokio::fs::remove_dir_all(dir).await;
    tokio::fs::rename(&stage, dir).await.context("couldn't move the agent into place")?;

    let name = package_name(spec);
    let manifest: serde_json::Value = serde_json::from_slice(
        &tokio::fs::read(dir.join("node_modules").join(name).join("package.json")).await?,
    )?;
    let bin = bin_name(&manifest, name).with_context(|| format!("{name} names no program to run"))?;
    let program = dir.join("node_modules").join(".bin").join(if cfg!(windows) { format!("{bin}.cmd") } else { bin });
    if !program.exists() {
        bail!("npm installed {name} without its program");
    }
    Ok(program)
}

/// `@scope/pkg@1.2.3` → `@scope/pkg`.
fn package_name(spec: &str) -> &str {
    match spec.rfind('@') {
        Some(at) if at > 0 => &spec[..at],
        _ => spec,
    }
}

/// The program a package installs: its only `bin`, or the one named like the
/// package where it has several.
fn bin_name(manifest: &serde_json::Value, package: &str) -> Option<String> {
    let short = package.rsplit('/').next().unwrap_or(package);
    match manifest.get("bin")? {
        serde_json::Value::String(_) => Some(short.to_string()),
        serde_json::Value::Object(bins) => bins
            .keys()
            .find(|k| k.as_str() == short)
            .or_else(|| bins.keys().next())
            .cloned(),
        _ => None,
    }
}

/// Every version folder but the one just installed.
async fn sweep(root: &Path, keep: &str) {
    let Ok(mut entries) = tokio::fs::read_dir(root).await else { return };
    while let Ok(Some(entry)) = entries.next_entry().await {
        if entry.file_name() != keep {
            let _ = tokio::fs::remove_dir_all(entry.path()).await;
        }
    }
}

/// The icon as a `data:` URL, or `None` where it can't be had: a row without
/// one draws the generic glyph.
async fn inline_icon(url: &str) -> Option<String> {
    let response = crate::http().get(url).timeout(Duration::from_secs(10)).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let kind = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or(v).trim().to_string())
        .unwrap_or_else(|| "image/svg+xml".to_string());
    if !kind.starts_with("image/") {
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    if bytes.len() > 64 * 1024 {
        return None;
    }
    Some(format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_spec_names_its_package() {
        assert_eq!(package_name("@github/copilot@1.0.128"), "@github/copilot");
        assert_eq!(package_name("pi-acp@0.0.36"), "pi-acp");
        assert_eq!(package_name("pi-acp"), "pi-acp");
        assert_eq!(package_name("@scope/x"), "@scope/x");
    }

    #[test]
    fn a_package_program_is_its_bin() {
        let one = serde_json::json!({"bin": "dist/cli.js"});
        assert_eq!(bin_name(&one, "@github/copilot").as_deref(), Some("copilot"));
        let many = serde_json::json!({"bin": {"other": "a.js", "pi-acp": "b.js"}});
        assert_eq!(bin_name(&many, "pi-acp").as_deref(), Some("pi-acp"));
        assert!(bin_name(&serde_json::json!({}), "x").is_none());
    }

    #[test]
    fn this_machine_picks_its_own_build_first() {
        let dist: Distribution = serde_json::from_value(serde_json::json!({
            "binary": {platform(): {"archive": "https://x/a.tar.gz", "cmd": "./a", "args": ["acp"]}},
            "npx": {"package": "a@1"}
        }))
        .unwrap();
        assert!(matches!(route(&dist), Some(Route::Binary(t)) if t.cmd == "./a"));
        let npm_only: Distribution = serde_json::from_value(serde_json::json!({"npx": {"package": "a@1"}})).unwrap();
        assert!(matches!(route(&npm_only), Some(Route::Npx(_))));
        assert!(route(&Distribution::default()).is_none());
    }

    #[test]
    fn a_version_names_one_folder() {
        assert!(safe_component("0.0.36"));
        assert!(safe_component("1.2.3-beta+4"));
        for bad in ["", "..", ".", "../x", "/abs", "a/b", ".hidden"] {
            assert!(!safe_component(bad), "{bad}");
        }
    }
}
