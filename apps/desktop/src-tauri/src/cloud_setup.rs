//! What a project needs to build on Dray Cloud, read off its own files: the
//! runtime, the install command and each app's build and test. Settings ›
//! Cloud fills a project's base setup with it, marked Detected, and the reader
//! changes what is wrong. A guess, never run: nothing here executes anything.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedSetup {
    /// "Node 22.19 · pnpm 10.4", or null where nothing says.
    pub runtime: Option<String>,
    pub install: Option<String>,
    /// "pnpm workspace", or null for a single app.
    pub workspace: Option<String>,
    pub apps: Vec<DetectedApp>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedApp {
    pub name: String,
    /// Relative to the repo root, "." for the root itself.
    pub path: String,
    pub build: Option<String>,
    pub test: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Pm {
    Pnpm,
    Yarn,
    Npm,
    Bun,
}

impl Pm {
    fn name(self) -> &'static str {
        match self {
            Pm::Pnpm => "pnpm",
            Pm::Yarn => "yarn",
            Pm::Npm => "npm",
            Pm::Bun => "bun",
        }
    }

    /// The command that runs `script` in one workspace package.
    fn filtered(self, name: &str, path: &str, script: &str) -> String {
        match self {
            Pm::Pnpm => format!("pnpm --filter {name} {script}"),
            Pm::Yarn => format!("yarn workspace {name} {script}"),
            Pm::Npm => format!("npm run {script} -w {path}"),
            Pm::Bun => format!("bun run --filter {name} {script}"),
        }
    }

    fn root(self, script: &str) -> String {
        match self {
            Pm::Npm => format!("npm run {script}"),
            pm => format!("{} {script}", pm.name()),
        }
    }
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn read_text(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// `major.minor` out of a version or range ("v22.19.0", ">=22.19", "22").
fn short_version(raw: &str) -> Option<String> {
    let start = raw.find(|c: char| c.is_ascii_digit())?;
    let digits: String = raw[start..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let parts: Vec<&str> = digits.split('.').filter(|p| !p.is_empty()).take(2).collect();
    (!parts.is_empty()).then(|| parts.join("."))
}

/// The package manager and its version: `packageManager` first, since it is
/// exact, then whichever lockfile the repo carries.
fn package_manager(root: &Path, manifest: Option<&Value>) -> Option<(Pm, Option<String>)> {
    if let Some(field) = manifest.and_then(|m| m["packageManager"].as_str()) {
        let (name, version) = field.split_once('@').unwrap_or((field, ""));
        let pm = match name {
            "pnpm" => Pm::Pnpm,
            "yarn" => Pm::Yarn,
            "npm" => Pm::Npm,
            "bun" => Pm::Bun,
            _ => return None,
        };
        return Some((pm, short_version(version)));
    }
    let has = |f: &str| root.join(f).exists();
    let pm = if has("pnpm-lock.yaml") {
        Pm::Pnpm
    } else if has("bun.lock") || has("bun.lockb") {
        Pm::Bun
    } else if has("yarn.lock") {
        Pm::Yarn
    } else if has("package-lock.json") || manifest.is_some() {
        Pm::Npm
    } else {
        return None;
    };
    Some((pm, None))
}

fn node_version(root: &Path, manifest: Option<&Value>) -> Option<String> {
    [".nvmrc", ".node-version"]
        .iter()
        .find_map(|f| read_text(&root.join(f)).and_then(|t| short_version(t.trim())))
        .or_else(|| manifest.and_then(|m| m["engines"]["node"].as_str()).and_then(short_version))
}

fn install_for(pm: Pm, root: &Path) -> String {
    match pm {
        Pm::Pnpm => "pnpm install --frozen-lockfile".into(),
        // Berry renamed the flag; its `.yarnrc.yml` is what tells them apart.
        Pm::Yarn if root.join(".yarnrc.yml").exists() => "yarn install --immutable".into(),
        Pm::Yarn => "yarn install --frozen-lockfile".into(),
        Pm::Npm if root.join("package-lock.json").exists() => "npm ci".into(),
        Pm::Npm => "npm install".into(),
        Pm::Bun => "bun install --frozen-lockfile".into(),
    }
}

/// `packages:` entries of a `pnpm-workspace.yaml`, read by line: the file is
/// a short list, and no YAML crate is worth carrying for it.
fn pnpm_globs(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if !line.starts_with([' ', '\t', '-']) && !trimmed.is_empty() {
            inside = trimmed.starts_with("packages:");
            continue;
        }
        if let Some(item) = inside.then(|| trimmed.strip_prefix('-')).flatten() {
            let item = item.split('#').next().unwrap_or("").trim().trim_matches(['"', '\'']);
            if !item.is_empty() {
                out.push(item.to_string());
            }
        }
    }
    out
}

fn manifest_globs(manifest: &Value) -> Vec<String> {
    let list = match &manifest["workspaces"] {
        Value::Array(a) => a.clone(),
        Value::Object(o) => o.get("packages").and_then(Value::as_array).cloned().unwrap_or_default(),
        _ => vec![],
    };
    list.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()
}

/// Folders a workspace glob names. `*` matches one folder name and `**` any
/// depth up to three, which covers every layout seen in practice without
/// walking a `node_modules`.
fn expand(root: &Path, glob: &str) -> Vec<PathBuf> {
    fn walk(dir: &Path, parts: &[&str], out: &mut Vec<PathBuf>, depth: usize) {
        let Some((first, rest)) = parts.split_first() else {
            out.push(dir.to_path_buf());
            return;
        };
        let children = || -> Vec<PathBuf> {
            let Ok(read) = std::fs::read_dir(dir) else { return vec![] };
            let mut dirs: Vec<PathBuf> = read
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.path())
                .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| !n.starts_with('.') && n != "node_modules"))
                .collect();
            dirs.sort();
            dirs
        };
        match *first {
            "*" => children().iter().for_each(|c| walk(c, rest, out, depth)),
            "**" => {
                walk(dir, rest, out, depth);
                if depth < 3 {
                    children().iter().for_each(|c| walk(c, parts, out, depth + 1));
                }
            }
            name => walk(&dir.join(name), rest, out, depth),
        }
    }
    let parts: Vec<&str> = glob.trim_start_matches("./").trim_end_matches('/').split('/').filter(|p| !p.is_empty() && *p != ".").collect();
    let mut out = Vec::new();
    walk(root, &parts, &mut out, 0);
    out
}

fn has_script(manifest: &Value, script: &str) -> bool {
    manifest["scripts"][script].as_str().is_some_and(|s| !s.trim().is_empty())
}

fn rel(root: &Path, dir: &Path) -> String {
    let path = dir.strip_prefix(root).unwrap_or(dir).to_string_lossy().replace('\\', "/");
    if path.is_empty() { ".".into() } else { path }
}

fn detect_node(root: &Path, manifest: Option<&Value>) -> Option<DetectedSetup> {
    let (pm, pm_version) = package_manager(root, manifest)?;
    let node = node_version(root, manifest);
    let runtime = [
        Some(node.map_or("Node".to_string(), |v| format!("Node {v}"))),
        Some(pm_version.map_or(pm.name().to_string(), |v| format!("{} {v}", pm.name()))),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");

    let (globs, workspace) = match read_text(&root.join("pnpm-workspace.yaml")) {
        Some(text) => (pnpm_globs(&text), Some("pnpm workspace".to_string())),
        None => {
            let globs = manifest.map(manifest_globs).unwrap_or_default();
            let label = (!globs.is_empty()).then(|| format!("{} workspaces", pm.name()));
            (globs, label)
        }
    };

    let mut apps = Vec::new();
    if globs.is_empty() {
        let m = manifest.cloned().unwrap_or(Value::Null);
        let name = m["name"].as_str().map(str::to_string).unwrap_or_else(|| folder_name(root));
        apps.push(DetectedApp {
            name,
            path: ".".into(),
            build: has_script(&m, "build").then(|| pm.root("build")),
            test: has_script(&m, "test").then(|| pm.root("test")),
        });
    } else {
        let excluded: Vec<PathBuf> =
            globs.iter().filter_map(|g| g.strip_prefix('!')).flat_map(|g| expand(root, g)).collect();
        let mut seen = std::collections::HashSet::new();
        for dir in globs.iter().filter(|g| !g.starts_with('!')).flat_map(|g| expand(root, g)) {
            if excluded.contains(&dir) || !seen.insert(dir.clone()) {
                continue;
            }
            let Some(m) = read_json(&dir.join("package.json")) else { continue };
            let path = rel(root, &dir);
            let name = m["name"].as_str().map(str::to_string).unwrap_or_else(|| folder_name(&dir));
            let build = has_script(&m, "build").then(|| pm.filtered(&name, &path, "build"));
            let test = has_script(&m, "test").then(|| pm.filtered(&name, &path, "test"));
            apps.push(DetectedApp { name, path, build, test });
        }
    }
    Some(DetectedSetup { runtime: Some(runtime), install: Some(install_for(pm, root)), workspace, apps })
}

fn folder_name(dir: &Path) -> String {
    dir.file_name().and_then(|n| n.to_str()).unwrap_or("app").to_string()
}

/// One root app for a repo in a language whose tooling names one command for
/// everything.
fn single(root: &Path, runtime: &str, install: Option<&str>, build: &str, test: &str) -> DetectedSetup {
    DetectedSetup {
        runtime: Some(runtime.into()),
        install: install.map(str::to_string),
        workspace: None,
        apps: vec![DetectedApp { name: folder_name(root), path: ".".into(), build: Some(build.into()), test: Some(test.into()) }],
    }
}

/// Reads `root` for its setup. A repo nothing here recognises answers empty,
/// which the page shows as fields to fill.
pub fn detect(root: &Path) -> DetectedSetup {
    let manifest = read_json(&root.join("package.json"));
    if let Some(found) = detect_node(root, manifest.as_ref()) {
        return found;
    }
    if root.join("Cargo.toml").exists() {
        return single(root, "Rust", Some("cargo fetch"), "cargo build", "cargo test");
    }
    if root.join("go.mod").exists() {
        return single(root, "Go", Some("go mod download"), "go build ./...", "go test ./...");
    }
    if root.join("uv.lock").exists() {
        return single(root, "Python · uv", Some("uv sync"), "uv build", "uv run pytest");
    }
    if root.join("requirements.txt").exists() {
        return single(root, "Python", Some("pip install -r requirements.txt"), "python -m build", "pytest");
    }
    DetectedSetup::default()
}

/// [`detect`] on a project folder this server holds.
pub async fn detect_cloud_setup(path: String) -> Result<DetectedSetup, String> {
    let root = PathBuf::from(&path);
    if !root.is_dir() {
        return Err(format!("{path} isn't a folder on this machine"));
    }
    tokio::task::spawn_blocking(move || detect(&root)).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder under the system's temp dir, removed on drop.
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("dray-cloud-setup-{}", uuid::Uuid::now_v7()));
            std::fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write(root: &Path, file: &str, text: &str) {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn reads_a_pnpm_workspace() {
        let dir = Scratch::new();
        let root = dir.path();
        write(root, "package.json", r#"{"name":"pennant","packageManager":"pnpm@10.4.1","engines":{"node":">=20"}}"#);
        write(root, ".nvmrc", "v22.19.0\n");
        write(root, "pnpm-lock.yaml", "");
        write(root, "pnpm-workspace.yaml", "packages:\n  - \"apps/*\"\n  - '!apps/skip'\nonlyBuiltDependencies:\n  - esbuild\n");
        write(root, "apps/web/package.json", r#"{"name":"web","scripts":{"build":"next build","test":"vitest"}}"#);
        write(root, "apps/api/package.json", r#"{"name":"@p/api","scripts":{"build":"tsc"}}"#);
        write(root, "apps/skip/package.json", r#"{"name":"skip"}"#);
        write(root, "apps/notes/README.md", "");

        let found = detect(root);
        assert_eq!(found.runtime.as_deref(), Some("Node 22.19 · pnpm 10.4"));
        assert_eq!(found.install.as_deref(), Some("pnpm install --frozen-lockfile"));
        assert_eq!(found.workspace.as_deref(), Some("pnpm workspace"));
        assert_eq!(
            found.apps,
            vec![
                DetectedApp { name: "@p/api".into(), path: "apps/api".into(), build: Some("pnpm --filter @p/api build".into()), test: None },
                DetectedApp {
                    name: "web".into(),
                    path: "apps/web".into(),
                    build: Some("pnpm --filter web build".into()),
                    test: Some("pnpm --filter web test".into()),
                },
            ]
        );
    }

    #[test]
    fn reads_a_single_npm_app() {
        let dir = Scratch::new();
        let root = dir.path();
        write(root, "package.json", r#"{"name":"site","scripts":{"build":"vite build"}}"#);
        write(root, "package-lock.json", "{}");
        let found = detect(root);
        assert_eq!(found.runtime.as_deref(), Some("Node · npm"));
        assert_eq!(found.install.as_deref(), Some("npm ci"));
        assert_eq!(found.workspace, None);
        assert_eq!(found.apps[0].build.as_deref(), Some("npm run build"));
        assert_eq!(found.apps[0].test, None);
    }

    #[test]
    fn reads_npm_workspaces_and_deep_globs() {
        let dir = Scratch::new();
        let root = dir.path();
        write(root, "package.json", r#"{"workspaces":{"packages":["packages/**"]}}"#);
        write(root, "yarn.lock", "");
        write(root, "packages/a/package.json", r#"{"name":"a","scripts":{"test":"jest"}}"#);
        write(root, "packages/group/b/package.json", r#"{"name":"b","scripts":{"build":"tsc"}}"#);
        let found = detect(root);
        assert_eq!(found.workspace.as_deref(), Some("yarn workspaces"));
        assert_eq!(found.install.as_deref(), Some("yarn install --frozen-lockfile"));
        let names: Vec<_> = found.apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
        assert_eq!(found.apps[0].test.as_deref(), Some("yarn workspace a test"));
    }

    #[test]
    fn reads_rust_and_answers_empty_for_the_unknown() {
        let dir = Scratch::new();
        assert_eq!(detect(dir.path()), DetectedSetup::default());
        write(dir.path(), "Cargo.toml", "[package]\nname = \"x\"\n");
        let found = detect(dir.path());
        assert_eq!(found.runtime.as_deref(), Some("Rust"));
        assert_eq!(found.apps[0].test.as_deref(), Some("cargo test"));
    }
}
