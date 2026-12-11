//! What a project needs to build on Dray Cloud, read off its own files: the
//! runtime, the install command and each app's build and test. Settings ›
//! Cloud fills a project's base setup with it, marked Detected, and the reader
//! changes what is wrong. A guess, never run: nothing here executes anything.
//! A repo with no checkout here is read off GitHub instead, through `gh`.

use std::collections::{HashMap, HashSet};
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

/// The files detection reads, by path relative to the repo root ("" for the
/// root itself): a checkout on disk, or a GitHub repo read through `gh`.
trait Tree {
    fn read(&self, rel: &str) -> Option<Vec<u8>>;
    fn exists(&self, rel: &str) -> bool;
    /// Child folders of `rel`, sorted, without dot folders or `node_modules`.
    fn dirs(&self, rel: &str) -> Vec<String>;
    /// What a root app with no `name` of its own is called.
    fn name(&self) -> String;
}

struct Disk(PathBuf);

impl Tree for Disk {
    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        std::fs::read(self.0.join(rel)).ok()
    }

    fn exists(&self, rel: &str) -> bool {
        self.0.join(rel).exists()
    }

    fn dirs(&self, rel: &str) -> Vec<String> {
        let Ok(read) = std::fs::read_dir(self.0.join(rel)) else { return vec![] };
        let mut dirs: Vec<String> = read
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| e.file_name().to_str().map(str::to_string))
            .filter(|n| listed(n))
            .collect();
        dirs.sort();
        dirs
    }

    fn name(&self) -> String {
        self.0.file_name().and_then(|n| n.to_str()).unwrap_or("app").to_string()
    }
}

fn listed(name: &str) -> bool {
    !name.starts_with('.') && name != "node_modules"
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") }
}

fn read_json(tree: &dyn Tree, rel: &str) -> Option<Value> {
    serde_json::from_slice(&tree.read(rel)?).ok()
}

fn read_text(tree: &dyn Tree, rel: &str) -> Option<String> {
    String::from_utf8(tree.read(rel)?).ok()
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
fn package_manager(tree: &dyn Tree, manifest: Option<&Value>) -> Option<(Pm, Option<String>)> {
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
    let has = |f: &str| tree.exists(f);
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

/// Every file detection opens at the root; any other it opens is a workspace's
/// `package.json`. What the GitHub read fetches up front.
const READ_AT_ROOT: [&str; 4] = ["package.json", "pnpm-workspace.yaml", ".nvmrc", ".node-version"];

fn node_version(tree: &dyn Tree, manifest: Option<&Value>) -> Option<String> {
    [".nvmrc", ".node-version"]
        .iter()
        .find_map(|f| read_text(tree, f).and_then(|t| short_version(t.trim())))
        .or_else(|| manifest.and_then(|m| m["engines"]["node"].as_str()).and_then(short_version))
}

fn install_for(pm: Pm, tree: &dyn Tree) -> String {
    match pm {
        Pm::Pnpm => "pnpm install --frozen-lockfile".into(),
        // Berry renamed the flag; its `.yarnrc.yml` is what tells them apart.
        Pm::Yarn if tree.exists(".yarnrc.yml") => "yarn install --immutable".into(),
        Pm::Yarn => "yarn install --frozen-lockfile".into(),
        Pm::Npm if tree.exists("package-lock.json") => "npm ci".into(),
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
fn expand(tree: &dyn Tree, glob: &str) -> Vec<String> {
    fn walk(tree: &dyn Tree, dir: &str, parts: &[&str], out: &mut Vec<String>, depth: usize) {
        let Some((first, rest)) = parts.split_first() else {
            out.push(dir.to_string());
            return;
        };
        let children = || tree.dirs(dir).into_iter().map(|n| join(dir, &n)).collect::<Vec<_>>();
        match *first {
            "*" => children().iter().for_each(|c| walk(tree, c, rest, out, depth)),
            "**" => {
                walk(tree, dir, rest, out, depth);
                if depth < 3 {
                    children().iter().for_each(|c| walk(tree, c, parts, out, depth + 1));
                }
            }
            name => walk(tree, &join(dir, name), rest, out, depth),
        }
    }
    let parts: Vec<&str> = glob.trim_start_matches("./").trim_end_matches('/').split('/').filter(|p| !p.is_empty() && *p != ".").collect();
    let mut out = Vec::new();
    walk(tree, "", &parts, &mut out, 0);
    out
}

fn has_script(manifest: &Value, script: &str) -> bool {
    manifest["scripts"][script].as_str().is_some_and(|s| !s.trim().is_empty())
}

fn detect_node(tree: &dyn Tree, manifest: Option<&Value>) -> Option<DetectedSetup> {
    let (pm, pm_version) = package_manager(tree, manifest)?;
    let node = node_version(tree, manifest);
    let runtime = [
        Some(node.map_or("Node".to_string(), |v| format!("Node {v}"))),
        Some(pm_version.map_or(pm.name().to_string(), |v| format!("{} {v}", pm.name()))),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");

    let (globs, workspace) = match read_text(tree, "pnpm-workspace.yaml") {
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
        let name = m["name"].as_str().map(str::to_string).unwrap_or_else(|| tree.name());
        apps.push(DetectedApp {
            name,
            path: ".".into(),
            build: has_script(&m, "build").then(|| pm.root("build")),
            test: has_script(&m, "test").then(|| pm.root("test")),
        });
    } else {
        let excluded: Vec<String> = globs.iter().filter_map(|g| g.strip_prefix('!')).flat_map(|g| expand(tree, g)).collect();
        let mut seen = HashSet::new();
        for dir in globs.iter().filter(|g| !g.starts_with('!')).flat_map(|g| expand(tree, g)) {
            if excluded.contains(&dir) || !seen.insert(dir.clone()) {
                continue;
            }
            let Some(m) = read_json(tree, &join(&dir, "package.json")) else { continue };
            let (path, folder) = match dir.rsplit('/').next() {
                Some(last) if !dir.is_empty() => (dir.clone(), last.to_string()),
                _ => (".".to_string(), tree.name()),
            };
            let name = m["name"].as_str().map(str::to_string).unwrap_or(folder);
            let build = has_script(&m, "build").then(|| pm.filtered(&name, &path, "build"));
            let test = has_script(&m, "test").then(|| pm.filtered(&name, &path, "test"));
            apps.push(DetectedApp { name, path, build, test });
        }
    }
    Some(DetectedSetup { runtime: Some(runtime), install: Some(install_for(pm, tree)), workspace, apps })
}

/// One root app for a repo in a language whose tooling names one command for
/// everything.
fn single(tree: &dyn Tree, runtime: &str, install: Option<&str>, build: &str, test: &str) -> DetectedSetup {
    DetectedSetup {
        runtime: Some(runtime.into()),
        install: install.map(str::to_string),
        workspace: None,
        apps: vec![DetectedApp { name: tree.name(), path: ".".into(), build: Some(build.into()), test: Some(test.into()) }],
    }
}

/// Reads `tree` for its setup. A repo nothing here recognises answers empty,
/// which the page shows as fields to fill.
fn detect_in(tree: &dyn Tree) -> DetectedSetup {
    let manifest = read_json(tree, "package.json");
    if let Some(found) = detect_node(tree, manifest.as_ref()) {
        return found;
    }
    if tree.exists("Cargo.toml") {
        return single(tree, "Rust", Some("cargo fetch"), "cargo build", "cargo test");
    }
    if tree.exists("go.mod") {
        return single(tree, "Go", Some("go mod download"), "go build ./...", "go test ./...");
    }
    if tree.exists("uv.lock") {
        return single(tree, "Python · uv", Some("uv sync"), "uv build", "uv run pytest");
    }
    if tree.exists("requirements.txt") {
        return single(tree, "Python", Some("pip install -r requirements.txt"), "python -m build", "pytest");
    }
    DetectedSetup::default()
}

/// Reads the checkout at `root` for its setup.
pub fn detect(root: &Path) -> DetectedSetup {
    detect_in(&Disk(root.to_path_buf()))
}

/// [`detect`] on a project folder this server holds.
pub async fn detect_cloud_setup(path: String) -> Result<DetectedSetup, String> {
    let root = PathBuf::from(&path);
    if !root.is_dir() {
        return Err(format!("{path} isn't a folder on this machine"));
    }
    tokio::task::spawn_blocking(move || detect(&root)).await.map_err(|e| e.to_string())
}

/// A GitHub repo's default branch, held in memory: the file list from one tree
/// read and every file detection may open from one GraphQL read, so the
/// detection itself never waits on the network.
struct Remote {
    name: String,
    files: HashSet<String>,
    dirs: HashMap<String, Vec<String>>,
    contents: HashMap<String, Vec<u8>>,
}

impl Tree for Remote {
    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        self.contents.get(rel).cloned()
    }

    fn exists(&self, rel: &str) -> bool {
        self.files.contains(rel) || self.dirs.contains_key(rel)
    }

    fn dirs(&self, rel: &str) -> Vec<String> {
        self.dirs.get(rel).cloned().unwrap_or_default()
    }

    fn name(&self) -> String {
        self.name.clone()
    }
}

/// A `git/trees?recursive=1` answer as `(path, blob id)` per file and each
/// folder's listed children. A truncated listing is used as far as it goes.
fn index_listing(listing: &Value) -> (Vec<(String, String)>, HashMap<String, Vec<String>>) {
    let mut blobs = Vec::new();
    let mut dirs: HashMap<String, Vec<String>> = HashMap::from([(String::new(), vec![])]);
    for entry in listing["tree"].as_array().into_iter().flatten() {
        let (Some(path), Some(kind)) = (entry["path"].as_str(), entry["type"].as_str()) else { continue };
        match kind {
            "blob" => blobs.push((path.to_string(), entry["sha"].as_str().unwrap_or_default().to_string())),
            "tree" => {
                dirs.entry(path.to_string()).or_default();
                let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
                if listed(name) {
                    dirs.entry(parent.to_string()).or_default().push(name.to_string());
                }
            }
            _ => {}
        }
    }
    dirs.values_mut().for_each(|d| d.sort());
    (blobs, dirs)
}

/// The files [`detect_in`] can open, shallowest first and capped, so a repo
/// vendoring hundreds of packages still costs one bounded read.
fn wanted(blobs: &[(String, String)]) -> Vec<&(String, String)> {
    let mut out: Vec<&(String, String)> = blobs
        .iter()
        .filter(|(path, sha)| {
            sha.chars().all(|c| c.is_ascii_hexdigit())
                && !sha.is_empty()
                && (READ_AT_ROOT.contains(&path.as_str()) || (path.ends_with("/package.json") && path.split('/').all(listed)))
        })
        .collect();
    out.sort_by_key(|(path, _)| path.matches('/').count());
    out.truncate(150);
    out
}

/// [`detect`] on a GitHub repo with no checkout here, read through `gh` on
/// its default branch: no clone, two API calls.
pub async fn detect_cloud_setup_github(repo: String) -> Result<DetectedSetup, String> {
    let Some((owner, name)) = repo.split_once('/').filter(|(o, n)| !o.is_empty() && !n.is_empty() && !n.contains('/')) else {
        return Err(format!("{repo} isn't an owner/name"));
    };
    // A slug in place of a folder runs `gh` from home.
    let at = format!("{}{repo}", crate::github::SLUG_PREFIX);
    let listing = crate::github::gh(&at, &["api", &format!("repos/{repo}/git/trees/HEAD?recursive=1")]).await?;
    let listing: Value = serde_json::from_str(&listing).map_err(|e| e.to_string())?;
    let (blobs, dirs) = index_listing(&listing);

    let wanted = wanted(&blobs);
    let mut contents = HashMap::new();
    if !wanted.is_empty() {
        // Blob ids are checked hex, so they go into the query as they are.
        let fields: String =
            wanted.iter().enumerate().map(|(i, (_, sha))| format!("f{i}: object(oid: \"{sha}\") {{ ... on Blob {{ text }} }} ")).collect();
        let query = format!("query($owner: String!, $name: String!) {{ repository(owner: $owner, name: $name) {{ {fields}}} }}");
        let args = ["api", "graphql", "-f", &format!("query={query}"), "-f", &format!("owner={owner}"), "-f", &format!("name={name}")];
        let answer: Value = serde_json::from_str(&crate::github::gh(&at, &args).await?).map_err(|e| e.to_string())?;
        for (i, (path, _)) in wanted.iter().enumerate() {
            if let Some(text) = answer["data"]["repository"][format!("f{i}")]["text"].as_str() {
                contents.insert(path.clone(), text.as_bytes().to_vec());
            }
        }
    }

    let files = blobs.into_iter().map(|(path, _)| path).collect();
    Ok(detect_in(&Remote { name: name.to_string(), files, dirs, contents }))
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

    /// A GitHub tree listing, read the way `detect_cloud_setup_github` reads
    /// one, answers what the same files on disk would.
    #[test]
    fn reads_a_github_listing_like_a_checkout() {
        let entry = |path: &str, kind: &str| serde_json::json!({ "path": path, "type": kind, "sha": "ab12" });
        let listing = serde_json::json!({ "truncated": false, "tree": [
            entry("package.json", "blob"),
            entry("pnpm-lock.yaml", "blob"),
            entry("pnpm-workspace.yaml", "blob"),
            entry(".github", "tree"),
            entry(".github/package.json", "blob"),
            entry("apps", "tree"),
            entry("apps/web", "tree"),
            entry("apps/web/package.json", "blob"),
            entry("apps/web/node_modules", "tree"),
            entry("apps/web/node_modules/x/package.json", "blob"),
            entry("apps/docs", "tree"),
            entry("apps/docs/README.md", "blob"),
            entry("apps/api", "tree"),
            entry("apps/api/package.json", "blob"),
        ]});
        let (blobs, dirs) = index_listing(&listing);
        let mut picked: Vec<&str> = wanted(&blobs).iter().map(|(p, _)| p.as_str()).collect();
        picked.sort();
        assert_eq!(picked, ["apps/api/package.json", "apps/web/package.json", "package.json", "pnpm-workspace.yaml"]);
        assert_eq!(dirs[""], ["apps"]);

        let contents = HashMap::from([
            ("package.json".to_string(), br#"{"packageManager":"pnpm@11.9.0"}"#.to_vec()),
            ("pnpm-workspace.yaml".to_string(), b"packages:\n  - \"apps/*\"\n".to_vec()),
            ("apps/web/package.json".to_string(), br#"{"name":"@x/web","scripts":{"build":"next build"}}"#.to_vec()),
            ("apps/api/package.json".to_string(), br#"{"scripts":{"test":"vitest"}}"#.to_vec()),
        ]);
        let files = blobs.into_iter().map(|(p, _)| p).collect();
        let found = detect_in(&Remote { name: "x".into(), files, dirs, contents });
        assert_eq!(found.runtime.as_deref(), Some("Node · pnpm 11.9"));
        assert_eq!(found.install.as_deref(), Some("pnpm install --frozen-lockfile"));
        assert_eq!(found.workspace.as_deref(), Some("pnpm workspace"));
        assert_eq!(
            found.apps,
            vec![
                DetectedApp { name: "api".into(), path: "apps/api".into(), build: None, test: Some("pnpm --filter api test".into()) },
                DetectedApp { name: "@x/web".into(), path: "apps/web".into(), build: Some("pnpm --filter @x/web build".into()), test: None },
            ]
        );
    }
}
