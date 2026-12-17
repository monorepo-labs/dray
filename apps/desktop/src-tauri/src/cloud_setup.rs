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
    /// Every runtime the repo uses: "Node 22.19 · pnpm 10.4 · Rust", or null
    /// where nothing says.
    pub runtime: Option<String>,
    /// Each runtime's install, joined with `&&`.
    pub install: Option<String>,
    /// "pnpm workspace", or null for a single app.
    pub workspace: Option<String>,
    pub apps: Vec<DetectedApp>,
    /// Variable names out of the repo's `.env.example` and its kin.
    pub env: Vec<String>,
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
    /// Names of the files directly in `rel`, sorted.
    fn files(&self, rel: &str) -> Vec<String>;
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

    fn files(&self, rel: &str) -> Vec<String> {
        let Ok(read) = std::fs::read_dir(self.0.join(rel)) else { return vec![] };
        let mut files: Vec<String> = read
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().to_str().map(str::to_string))
            .collect();
        files.sort();
        files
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

/// Node's files at the root. With every `package.json`, [`MARKERS`] and
/// [`ENV_FILES`], what the GitHub read fetches up front.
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
    Some(DetectedSetup { runtime: Some(runtime), install: Some(install_for(pm, tree)), workspace, apps, env: vec![] })
}

/// How far below the root a Rust, Go or Python project is looked for:
/// `apps/desktop/src-tauri` is three.
const DEPTH: usize = 3;

/// Folders the walk never enters: their manifests are build output, vendored
/// code or test inputs, not the repo's own projects.
const SKIP: [&str; 9] = ["target", "vendor", "dist", "build", "fixtures", "testdata", "tests", "examples", "third_party"];

/// Files that name a project's language or its version, read wherever the
/// walk finds them.
const MARKERS: [&str; 13] = [
    "Cargo.toml",
    "go.mod",
    "rust-toolchain",
    "rust-toolchain.toml",
    ".python-version",
    "requirements.txt",
    "pyproject.toml",
    "build.rs",
    "CMakeLists.txt",
    "settings.gradle",
    "settings.gradle.kts",
    "build.gradle",
    "build.gradle.kts",
];

/// Where a repo says which env vars it needs, values left out.
const ENV_FILES: [&str; 5] = [".env.example", ".env.sample", ".env.template", ".env.dist", ".env.local.example"];

/// A Rust, Go, Python or Gradle project the walk found.
struct Project {
    name: String,
    path: String,
    /// Label parts: "Rust 1.85", or "Python 3.12" and "uv".
    runtime: Vec<String>,
    /// Empty where the project installs nothing of its own.
    install: String,
    /// apt packages it needs, such as a JDK.
    packages: Vec<String>,
    build: String,
    test: String,
    cargo_workspace: bool,
}

/// `name = "…"` under a Cargo.toml's `[package]`, read by line.
fn package_name(toml: &str) -> Option<String> {
    let mut inside = false;
    for line in toml.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[package]";
        } else if let Some(value) = inside.then(|| line.strip_prefix("name")).flatten() {
            let value = value.trim_start().strip_prefix('=')?.trim().trim_matches('"');
            return (!value.is_empty()).then(|| value.to_string());
        }
    }
    None
}

/// The version the root pins. Only the root's makes the label: rustup and
/// pyenv already honour a subfolder's own pin there, and one crate pinning a
/// newer toolchain shouldn't read as the whole repo's.
fn pinned(tree: &dyn Tree, files: &[&str]) -> Option<String> {
    files.iter().find_map(|f| {
        let text = read_text(tree, f)?;
        // rust-toolchain.toml says `channel = "1.85.0"`; the others are the version alone.
        let raw = text.lines().map(str::trim).find(|l| l.starts_with("channel")).unwrap_or(text.trim()).to_string();
        let value = raw.split_once('=').map_or(raw.as_str(), |(_, v)| v).trim().trim_matches('"');
        value.starts_with(|c: char| c.is_ascii_digit()).then(|| short_version(value)).flatten()
    })
}

/// The project in `dir`, if it holds one. A folder is one project: the first
/// marker found names it.
fn project_at(tree: &dyn Tree, dir: &str) -> Option<Project> {
    let root = dir.is_empty();
    let path = if root { ".".to_string() } else { dir.to_string() };
    let folder = || if root { tree.name() } else { dir.rsplit('/').next().unwrap_or(dir).to_string() };
    let versioned = |label: &str, v: Option<String>| v.map_or(label.to_string(), |v| format!("{label} {v}"));
    // The root keeps the bare commands; a subfolder names itself in each.
    let pick = |at_root: &str, below: String| if root { at_root.to_string() } else { below };

    if let Some(toml) = read_text(tree, &join(dir, "Cargo.toml")).or_else(|| tree.exists(&join(dir, "Cargo.toml")).then(String::new)) {
        let manifest = format!("--manifest-path {}", join(dir, "Cargo.toml"));
        let test = pick("cargo test", format!("cargo test {manifest}"));
        return Some(Project {
            name: package_name(&toml).unwrap_or_else(folder),
            runtime: vec![versioned("Rust", pinned(tree, &["rust-toolchain.toml", "rust-toolchain"]))],
            install: pick("cargo fetch", format!("cargo fetch {manifest}")),
            // Test targets compile apart from the build, so the base warms them
            // too and a task's first test run doesn't start cold.
            build: format!("{} && {test} --no-run", pick("cargo build", format!("cargo build {manifest}"))),
            test,
            cargo_workspace: toml.lines().any(|l| l.trim() == "[workspace]"),
            packages: vec![],
            path,
        });
    }
    if tree.exists(&join(dir, "go.mod")) {
        let gomod = read_text(tree, &join(dir, "go.mod")).unwrap_or_default();
        let module = gomod.lines().find_map(|l| l.trim().strip_prefix("module ")).map(|m| m.trim().rsplit('/').next().unwrap_or(m).to_string());
        let version = gomod.lines().find_map(|l| l.trim().strip_prefix("go ")).and_then(short_version);
        return Some(Project {
            name: module.filter(|m| !m.is_empty()).unwrap_or_else(folder),
            runtime: vec![versioned("Go", version)],
            install: pick("go mod download", format!("go -C {dir} mod download")),
            build: pick("go build ./...", format!("go -C {dir} build ./...")),
            test: pick("go test ./...", format!("go -C {dir} test ./...")),
            cargo_workspace: false,
            packages: vec![],
            path,
        });
    }
    if let Some(gradle) = gradle_at(tree, dir) {
        return Some(gradle);
    }
    let python = || versioned("Python", pinned(tree, &[".python-version"]));
    if tree.exists(&join(dir, "uv.lock")) {
        return Some(Project {
            name: folder(),
            runtime: vec![python(), "uv".into()],
            install: pick("uv sync", format!("uv --directory {dir} sync")),
            build: pick("uv build", format!("uv --directory {dir} build")),
            test: pick("uv run pytest", format!("uv --directory {dir} run pytest")),
            cargo_workspace: false,
            packages: vec![],
            path,
        });
    }
    if tree.exists(&join(dir, "requirements.txt")) {
        return Some(Project {
            name: folder(),
            runtime: vec![python()],
            install: format!("pip install -r {}", join(dir, "requirements.txt")),
            build: pick("python -m build", format!("python -m build {dir}")),
            test: pick("pytest", format!("cd {dir} && pytest")),
            cargo_workspace: false,
            packages: vec![],
            path,
        });
    }
    None
}

/// Where the Android SDK goes, and the release of Google's command-line tools
/// fetched there. AGP downloads the platform and build tools a build names on
/// its own once the licenses are accepted, so nothing reads `compileSdk`.
const ANDROID_SDK: &str = "/opt/android-sdk";
const ANDROID_TOOLS: &str = "https://dl.google.com/android/repository/commandlinetools-linux-13114758_latest.zip";

/// The Android SDK's install: the command-line tools where they are missing,
/// the licenses accepted, and `ANDROID_HOME` in `/etc/profile.d`, which every
/// later step's login shell reads.
fn android_sdk_install() -> String {
    let sdk = ANDROID_SDK;
    let tools = format!("{sdk}/cmdline-tools");
    [
        format!(
            "(test -x {tools}/latest/bin/sdkmanager || (curl -fsSLo /tmp/android-tools.zip {ANDROID_TOOLS} && sudo mkdir -p {tools} && sudo unzip -qo /tmp/android-tools.zip -d {tools} && sudo rm -rf {tools}/latest && sudo mv {tools}/cmdline-tools {tools}/latest))"
        ),
        format!("sudo chown -R \"$(id -un)\" {sdk}"),
        format!("(yes | {tools}/latest/bin/sdkmanager --licenses >/dev/null)"),
        format!("printf 'export ANDROID_HOME={sdk}\\nexport ANDROID_SDK_ROOT={sdk}\\n' | sudo tee /etc/profile.d/android.sh >/dev/null"),
    ]
    .join(" && ")
}

/// The Java release a Gradle build asks for, the highest its scripts name:
/// `JavaVersion.VERSION_17`, `jvmToolchain(21)`, `JavaLanguageVersion.of(21)`
/// or `JvmTarget.JVM_17`.
fn java_release(text: &str) -> Option<u32> {
    let mut best = None;
    for marker in ["JavaVersion.VERSION_", "jvmToolchain(", "JavaLanguageVersion.of(", "JvmTarget.JVM_"] {
        for (at, _) in text.match_indices(marker) {
            let digits: String = text[at + marker.len()..].chars().take_while(char::is_ascii_digit).collect();
            let release = match digits.parse::<u32>() {
                // `VERSION_1_8` is Java 8.
                Ok(1) => 8,
                Ok(n) => n,
                Err(_) => continue,
            };
            best = best.max(Some(release));
        }
    }
    best
}

/// Ubuntu's JDK for `release`: that one where Ubuntu ships it, else the next
/// up, since a newer JDK builds for an older release.
fn jdk_package(release: u32) -> String {
    let jdk = [11, 17, 21, 25].into_iter().find(|&j| j >= release).unwrap_or(25);
    format!("openjdk-{jdk}-jdk-headless")
}

/// A Gradle build in `dir`, named by a `settings.gradle(.kts)` or a `gradlew`.
/// An Android one builds and tests its debug variant and needs the SDK.
fn gradle_at(tree: &dyn Tree, dir: &str) -> Option<Project> {
    let root = dir.is_empty();
    let has = |file: &str| tree.exists(&join(dir, file));
    if !["settings.gradle", "settings.gradle.kts", "gradlew"].into_iter().any(has) {
        return None;
    }
    // The build's own scripts and its modules' one folder down, where an
    // Android app (`app/`) names its plugin and Java release.
    let mut folders = vec![dir.to_string()];
    folders.extend(tree.dirs(dir).into_iter().filter(|n| !SKIP.contains(&n.as_str())).map(|n| join(dir, &n)));
    let mut scripts = String::new();
    for folder in &folders {
        for file in ["settings.gradle", "settings.gradle.kts", "build.gradle", "build.gradle.kts"] {
            scripts.push_str(&read_text(tree, &join(folder, file)).unwrap_or_default());
        }
    }
    let android = scripts.contains("com.android.");
    // AGP 8 and later run on Java 17 whatever the app targets.
    let release = java_release(&scripts).unwrap_or(17).max(if android { 17 } else { 0 });
    let gradle = if has("gradlew") { "./gradlew" } else { "gradle" };
    let (build, test) = if android { ("assembleDebug", "testDebugUnitTest") } else { ("assemble", "test") };
    let run = |task: &str| if root { format!("{gradle} {task}") } else { format!("cd {dir} && {gradle} {task}") };
    let mut runtime = vec![format!("JDK {release}")];
    let mut packages = vec![jdk_package(release)];
    if android {
        runtime.push("Android SDK".into());
        packages.extend(["curl".into(), "unzip".into()]);
    }
    if gradle == "gradle" {
        packages.push("gradle".into());
    }
    Some(Project {
        name: if root { tree.name() } else { dir.rsplit('/').next().unwrap_or(dir).to_string() },
        path: if root { ".".into() } else { dir.to_string() },
        runtime,
        install: if android { android_sdk_install() } else { String::new() },
        packages,
        build: run(build),
        test: run(test),
        cargo_workspace: false,
    })
}

/// Every Rust, Go, Python and Gradle project down to [`DEPTH`], root first. A crate
/// inside a Cargo workspace is the workspace's, so only the workspace counts;
/// likewise a Gradle build inside another, such as an included `build-logic/`,
/// which its outer build's wrapper builds and which has no wrapper of its own.
fn projects(tree: &dyn Tree) -> Vec<Project> {
    let mut out: Vec<Project> = Vec::new();
    let mut workspaces: Vec<String> = Vec::new();
    let mut gradle_builds: Vec<String> = Vec::new();
    let under = |roots: &[String], dir: &str| roots.iter().any(|w| w.is_empty() || dir.starts_with(&format!("{w}/")));
    let mut level = vec![String::new()];
    for depth in 0..=DEPTH {
        let mut next = Vec::new();
        for dir in level {
            if let Some(found) = project_at(tree, &dir) {
                let gradle = found.runtime[0].starts_with("JDK");
                let member = (found.runtime[0].starts_with("Rust") && under(&workspaces, &dir))
                    || (gradle && under(&gradle_builds, &dir));
                if !member {
                    if found.cargo_workspace {
                        workspaces.push(dir.clone());
                    }
                    if gradle {
                        gradle_builds.push(dir.clone());
                    }
                    out.push(found);
                }
            }
            if depth < DEPTH {
                next.extend(tree.dirs(&dir).into_iter().filter(|n| !SKIP.contains(&n.as_str())).map(|n| join(&dir, &n)));
            }
        }
        level = next;
    }
    out
}

/// A dotenv line's variable name: `NAME=…` or `export NAME=…`.
fn env_name(line: &str) -> Option<&str> {
    let line = line.trim();
    let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
    let name = line.split_once('=')?.0.trim();
    let valid = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    valid.then_some(name)
}

/// The names every env example at the root or in an app's folder lists, in
/// the order first met.
fn env_names(tree: &dyn Tree, apps: &[DetectedApp]) -> Vec<String> {
    let mut dirs = vec![""];
    dirs.extend(apps.iter().map(|a| a.path.as_str()).filter(|p| *p != "."));
    let mut out: Vec<String> = Vec::new();
    for file in dirs.iter().flat_map(|d| ENV_FILES.iter().map(move |f| join(d, f))) {
        for name in read_text(tree, &file).iter().flat_map(|t| t.lines().filter_map(env_name)) {
            if !out.iter().any(|n| n == name) {
                out.push(name.to_string());
            }
        }
    }
    out
}

/// Where a repo's CI lives: its workflows, and the local actions they call,
/// which is where a setup shared across jobs keeps its `apt-get` line.
fn ci_files(tree: &dyn Tree) -> Vec<String> {
    let yaml = |f: &str| f.ends_with(".yml") || f.ends_with(".yaml");
    let mut out: Vec<String> =
        tree.files(".github/workflows").into_iter().filter(|f| yaml(f)).map(|f| join(".github/workflows", &f)).collect();
    for action in tree.dirs(".github/actions") {
        let dir = join(".github/actions", &action);
        out.extend(tree.files(&dir).into_iter().filter(|f| f == "action.yml" || f == "action.yaml").map(|f| join(&dir, &f)));
    }
    out
}

fn is_ci_file(path: &str) -> bool {
    let yaml = path.ends_with(".yml") || path.ends_with(".yaml");
    match path.strip_prefix(".github/workflows/") {
        Some(name) => yaml && !name.contains('/'),
        None => path.strip_prefix(".github/actions/").is_some_and(|rest| {
            rest.split_once('/').is_some_and(|(_, file)| file == "action.yml" || file == "action.yaml")
        }),
    }
}

/// What in a project's manifests names a framework.
#[derive(Clone, Copy)]
enum Uses {
    /// A Cargo dependency, or one named with it as a prefix (`gpui-…`, `iced_…`).
    Crate(&'static str),
    /// An npm dependency; one ending in `/` is a whole scope.
    Npm(&'static str),
    /// Text in `requirements.txt` or `pyproject.toml`, lowercased.
    Python(&'static str),
    /// A module path in `go.mod`.
    Go(&'static str),
    /// Text anywhere in a `Cargo.toml`: a feature turned on, `"vulkan"` or
    /// `"whisper-rs/vulkan"`, reads the same in every way a manifest spells it.
    CargoText(&'static str),
    /// Text in a file of the project's folder, such as a build script.
    FileText(&'static str, &'static str),
    /// A file in the project's folder.
    File(&'static str),
}

/// The Linux packages a framework's build or tests need beyond the image, by
/// what names it. Package names are Ubuntu's, and `-dev` ones where a library
/// was renamed for 64-bit time in 24.04, since those kept their names.
const FRAMEWORK_PACKAGES: &[(&[Uses], &[&str])] = &[
    (
        &[Uses::Crate("tauri"), Uses::Npm("@tauri-apps/")],
        &["libgtk-3-dev", "libwebkit2gtk-4.1-dev", "libsoup-3.0-dev", "librsvg2-dev", "libayatana-appindicator3-dev"],
    ),
    (
        &[Uses::Crate("winit"), Uses::Crate("gpui"), Uses::Crate("egui"), Uses::Crate("eframe"), Uses::Crate("iced")],
        &["libx11-dev", "libx11-xcb-dev", "libxkbcommon-dev", "libxkbcommon-x11-dev", "libvulkan-dev", "libgl-dev", "libegl-dev"],
    ),
    (
        &[Uses::Npm("electron")],
        &["libgtk-3-dev", "libnss3-dev", "libxss-dev", "libxtst-dev", "libgbm-dev", "libasound2-dev", "xvfb"],
    ),
    // The repo's own, never the image's: most projects never touch Vulkan.
    (
        &[
            Uses::Crate("ash"),
            Uses::Crate("vulkano"),
            Uses::Crate("wgpu"),
            Uses::CargoText("\"vulkan\""),
            Uses::CargoText("/vulkan\""),
            Uses::FileText("build.rs", "glslc"),
            Uses::FileText("CMakeLists.txt", "glslc"),
        ],
        &["glslc", "libvulkan-dev"],
    ),
    (&[Uses::Python("tkinter")], &["python3-tk"]),
    (
        &[Uses::Python("pyqt5"), Uses::Python("pyqt6"), Uses::Python("pyside2"), Uses::Python("pyside6")],
        &["libgl1", "libegl1", "libxkbcommon-x11-0", "libxcb-cursor0", "libdbus-1-3"],
    ),
    (&[Uses::Python("psycopg2")], &["libpq-dev"]),
    (
        &[Uses::Go("fyne.io/fyne"), Uses::Go("gioui.org")],
        &["libx11-dev", "libxcursor-dev", "libxrandr-dev", "libxinerama-dev", "libxi-dev", "libxxf86vm-dev", "libxkbcommon-x11-dev", "libgl-dev", "libegl-dev"],
    ),
    (&[Uses::Npm("node-gyp"), Uses::File("binding.gyp")], &["build-essential", "python3"]),
];

/// Dependency names in a Cargo.toml's dependency tables, read by line.
fn cargo_deps(toml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut inside = false;
    for line in toml.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let header = header.trim();
            // `[dependencies.tauri]` names one; `[target.'…'.dependencies]` opens a table.
            if let Some((_, name)) = header.rsplit_once('.').filter(|(t, _)| t.ends_with("dependencies")) {
                out.push(name.trim_matches('"').to_string());
                inside = false;
            } else {
                inside = header.ends_with("dependencies");
            }
        } else if inside {
            if let Some((name, _)) = line.split_once('=') {
                out.push(name.trim().trim_matches('"').to_string());
            }
        }
    }
    out
}

/// The packages [`FRAMEWORK_PACKAGES`] names for the frameworks used at the
/// root or in any app's folder, in table order.
fn framework_packages(tree: &dyn Tree, apps: &[DetectedApp]) -> Vec<String> {
    let mut dirs = vec![""];
    dirs.extend(apps.iter().map(|a| a.path.as_str()).filter(|p| *p != "."));
    let mut crates = Vec::new();
    let mut cargo_text = String::new();
    let mut npm = Vec::new();
    let mut python = String::new();
    let mut gomod = String::new();
    for dir in &dirs {
        if let Some(toml) = read_text(tree, &join(dir, "Cargo.toml")) {
            crates.extend(cargo_deps(&toml));
            cargo_text.push_str(&toml);
        }
        if let Some(manifest) = read_json(tree, &join(dir, "package.json")) {
            for table in ["dependencies", "devDependencies", "optionalDependencies"] {
                npm.extend(manifest[table].as_object().into_iter().flat_map(|o| o.keys().cloned()));
            }
        }
        for file in ["requirements.txt", "pyproject.toml"] {
            python.push_str(&read_text(tree, &join(dir, file)).unwrap_or_default().to_lowercase());
        }
        gomod.push_str(&read_text(tree, &join(dir, "go.mod")).unwrap_or_default());
    }
    let uses = |u: &Uses| match *u {
        Uses::Crate(name) => crates.iter().any(|c| {
            c == name || c.strip_prefix(name).is_some_and(|rest| rest.starts_with(['-', '_']))
        }),
        Uses::Npm(name) => npm.iter().any(|n| if name.ends_with('/') { n.starts_with(name) } else { n == name }),
        Uses::Python(text) => python.contains(text),
        Uses::Go(module) => gomod.contains(module),
        Uses::CargoText(text) => cargo_text.contains(text),
        Uses::FileText(file, text) => dirs.iter().any(|d| read_text(tree, &join(d, file)).is_some_and(|t| t.contains(text))),
        Uses::File(file) => dirs.iter().any(|d| tree.exists(&join(d, file))),
    };
    let mut out: Vec<String> = Vec::new();
    for (signals, packages) in FRAMEWORK_PACKAGES {
        if signals.iter().any(uses) {
            out.extend(packages.iter().map(|p| p.to_string()).filter(|p| !out.contains(p)).collect::<Vec<_>>());
        }
    }
    out
}

/// Every package an `apt-get install` or `apt install` in the repo's CI names,
/// in the order first met. apt runs on Linux alone, so a macOS or Windows
/// job's setup never lands here. Read by line rather than as YAML: the
/// command is shell inside a `run:` string either way.
fn ci_packages(tree: &dyn Tree) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for file in ci_files(tree) {
        for name in read_text(tree, &file).iter().flat_map(|t| apt_packages(t)) {
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

/// The packages the apt installs in one file of shell or YAML name.
fn apt_packages(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut held = String::new();
    for line in text.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        match line.strip_suffix('\\') {
            Some(head) => {
                held.push_str(head);
                held.push(' ');
            }
            None => {
                held.push_str(line);
                lines.push(std::mem::take(&mut held));
            }
        }
    }
    let package = |w: &str| {
        let name = w.split('=').next().unwrap_or(w);
        name.len() > 1
            && name.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
            && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "+-.".contains(c))
    };
    let mut out = Vec::new();
    for command in lines.iter().flat_map(|l| l.split([';', '|']).flat_map(|c| c.split("&&"))) {
        let words: Vec<&str> = command.split_whitespace().collect();
        let Some(at) = words.windows(2).position(|w| matches!(w[0], "apt-get" | "apt") && w[1] == "install") else { continue };
        for word in &words[at + 2..] {
            if !word.starts_with('-') && package(word) {
                let name = word.split('=').next().unwrap_or(word).to_string();
                if !out.contains(&name) {
                    out.push(name);
                }
            }
        }
    }
    out
}

/// Reads `tree` for its setup: Node from the root's `package.json` and its
/// workspaces, then every Rust, Go and Python project the walk finds, each
/// adding its runtime and install. A repo nothing here recognises answers
/// empty, which the page shows as fields to fill.
fn detect_in(tree: &dyn Tree) -> DetectedSetup {
    let manifest = read_json(tree, "package.json");
    let mut found = detect_node(tree, manifest.as_ref()).unwrap_or_default();
    let mut runtime: Vec<String> = found.runtime.take().map(|r| r.split(" · ").map(str::to_string).collect()).unwrap_or_default();
    let mut install: Vec<String> = found.install.take().into_iter().collect();
    // One label per tool: crates pinning different toolchains still read "Rust" once.
    let tool = |part: &str| part.split(' ').next().unwrap_or(part).to_lowercase();
    let mut wants: Vec<String> = Vec::new();
    for p in projects(tree) {
        for part in p.runtime {
            if !runtime.iter().any(|r| tool(r) == tool(&part)) {
                runtime.push(part);
            }
        }
        wants.extend(p.packages);
        if !p.install.is_empty() && !install.contains(&p.install) {
            install.push(p.install);
        }
        // A Node app already holds this folder; its runtime and install still count.
        if found.apps.iter().any(|a| a.path == p.path) {
            continue;
        }
        found.apps.push(DetectedApp { name: p.name, path: p.path, build: Some(p.build), test: Some(p.test) });
    }
    // System packages go first: a crate's build script or a native npm
    // module reaches for them during the project's own install.
    let mut packages = ci_packages(tree);
    for name in framework_packages(tree, &found.apps).into_iter().chain(wants) {
        if !packages.contains(&name) {
            packages.push(name);
        }
    }
    if !packages.is_empty() {
        install.insert(0, format!("sudo apt-get update && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y {}", packages.join(" ")));
    }
    found.runtime = (!runtime.is_empty()).then(|| runtime.join(" · "));
    found.install = (!install.is_empty()).then(|| install.join(" && "));
    found.env = env_names(tree, &found.apps);
    found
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

    fn files(&self, rel: &str) -> Vec<String> {
        let mut files: Vec<String> = self
            .files
            .iter()
            .filter_map(|f| {
                let (dir, name) = f.rsplit_once('/').unwrap_or(("", f));
                (dir == rel).then(|| name.to_string())
            })
            .collect();
        files.sort();
        files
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
            let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
            let folders = || dir.split('/').filter(|s| !s.is_empty());
            let walked = folders().count() <= DEPTH && folders().all(|s| listed(s) && !SKIP.contains(&s));
            sha.chars().all(|c| c.is_ascii_hexdigit())
                && !sha.is_empty()
                && (READ_AT_ROOT.contains(&path.as_str())
                    || PRECHECK_ROOT.contains(&path.as_str())
                    || is_ci_file(path)
                    || (file == "package.json" && folders().all(listed))
                    || ((MARKERS.contains(&file) || ENV_FILES.contains(&file)) && walked))
        })
        .collect();
    // CI first, then shallowest: the cap must never cost the system packages.
    out.sort_by_key(|(path, _)| if is_ci_file(path) { 0 } else { path.matches('/').count() + 1 });
    out.truncate(150);
    out
}

/// [`detect`] on a GitHub repo with no checkout here, read through `gh` on
/// its default branch: no clone, two API calls.
pub async fn detect_cloud_setup_github(repo: String) -> Result<DetectedSetup, String> {
    Ok(detect_in(&github_tree(&repo).await?))
}

/// `repo`'s default branch read off GitHub: its file list, and every file
/// detection or the precheck may open.
async fn github_tree(repo: &str) -> Result<Remote, String> {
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
    Ok(Remote { name: name.to_string(), files, dirs, contents })
}

/// A checkout of `repo` attached on this server, by its remote.
pub async fn checkout_of(repo: &str) -> Option<String> {
    let wanted = format!("github.com/{repo}").to_lowercase();
    let projects = crate::projects::list_projects().await.unwrap_or_default();
    projects.into_iter().find(|p| p.remote.as_deref().is_some_and(|r| r.to_lowercase() == wanted)).map(|p| p.path)
}

/// Files at the root that say how a project is built beyond its manifests:
/// what the precheck reads besides them and the CI.
const PRECHECK_ROOT: [&str; 14] = [
    "README.md",
    "README",
    "CONTRIBUTING.md",
    "Dockerfile",
    "docker-compose.yml",
    "compose.yaml",
    "Makefile",
    "justfile",
    "Aptfile",
    "apt.txt",
    ".tool-versions",
    ".devcontainer/devcontainer.json",
    ".devcontainer/Dockerfile",
    "flake.nix",
];

/// One file's share of what the precheck reads, and the whole of it: enough
/// for a README's setup section and a workflow, small enough for a cheap model.
const PRECHECK_FILE_MAX: usize = 6_000;
const PRECHECK_TOTAL_MAX: usize = 60_000;

/// What a repo says about building it, for the precheck: the root's docs and
/// container files, its CI, and each project's manifests and build scripts.
/// Read off a checkout here where there is one, else GitHub. Each file is cut
/// to [`PRECHECK_FILE_MAX`], the lot to [`PRECHECK_TOTAL_MAX`].
pub async fn repo_files(repo: &str) -> Result<Vec<(String, String)>, String> {
    match checkout_of(repo).await {
        Some(path) => tokio::task::spawn_blocking(move || files_in(&Disk(PathBuf::from(path)))).await.map_err(|e| e.to_string()),
        None => Ok(files_in(&github_tree(repo).await?)),
    }
}

fn files_in(tree: &dyn Tree) -> Vec<(String, String)> {
    let found = detect_in(tree);
    let mut paths: Vec<String> = PRECHECK_ROOT.iter().map(|f| f.to_string()).collect();
    paths.extend(ci_files(tree));
    let mut dirs = vec![String::new()];
    dirs.extend(found.apps.iter().map(|a| a.path.clone()).filter(|p| p != "."));
    for dir in &dirs {
        for file in [
            "package.json",
            "Cargo.toml",
            "go.mod",
            "pyproject.toml",
            "requirements.txt",
            "build.rs",
            "CMakeLists.txt",
            "settings.gradle.kts",
            "build.gradle.kts",
            "settings.gradle",
            "build.gradle",
        ] {
            paths.push(join(dir, file));
        }
    }
    let mut out = Vec::new();
    let mut total = 0;
    for path in paths {
        let Some(text) = read_text(tree, &path) else { continue };
        let cut: String = text.chars().take(PRECHECK_FILE_MAX).collect();
        if out.iter().any(|(p, _): &(String, String)| *p == path) || total + cut.len() > PRECHECK_TOTAL_MAX {
            continue;
        }
        total += cut.len();
        out.push((path, cut));
    }
    out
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
        assert_eq!(found.apps[0].build.as_deref(), Some("cargo build && cargo test --no-run"));
    }

    /// A Rust app below the root builds its tests too, so the base holds them warm.
    #[test]
    fn a_rust_app_builds_its_tests_without_running_them() {
        let dir = Scratch::new();
        write(dir.path(), "crates/core/Cargo.toml", "[package]\nname = \"core\"\n");
        let found = detect(dir.path());
        assert_eq!(
            found.apps[0].build.as_deref(),
            Some("cargo build --manifest-path crates/core/Cargo.toml && cargo test --manifest-path crates/core/Cargo.toml --no-run")
        );
        assert_eq!(found.apps[0].test.as_deref(), Some("cargo test --manifest-path crates/core/Cargo.toml"));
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

    /// A Node workspace with crates and a Go module in subfolders: every
    /// runtime is named once, each install runs in its own folder, and a
    /// Cargo workspace's members and anything under `target` don't count.
    #[test]
    fn reads_every_runtime_below_the_root() {
        let dir = Scratch::new();
        let root = dir.path();
        write(root, "package.json", r#"{"packageManager":"pnpm@11.9.0"}"#);
        write(root, "pnpm-workspace.yaml", "packages:\n  - apps/*\n");
        write(root, "apps/web/package.json", r#"{"name":"web","scripts":{"build":"next build"}}"#);
        write(root, "apps/desktop/src-tauri/Cargo.toml", "[package]\nname = \"dray\"\nversion = \"0.1.0\"\n");
        write(root, "apps/gpui/Cargo.toml", "[package]\nname = \"gpui-app\"\n");
        write(root, "apps/gpui/rust-toolchain.toml", "[toolchain]\nchannel = \"1.100.0\"\n");
        write(root, "crates/ws/Cargo.toml", "[workspace]\nmembers = [\"member\"]\n");
        write(root, "crates/ws/member/Cargo.toml", "[package]\nname = \"member\"\n");
        write(root, "crates/ws/target/x/Cargo.toml", "[package]\nname = \"built\"\n");
        write(root, "services/api/go.mod", "module github.com/x/api\n\ngo 1.22.3\n");

        let found = detect(root);
        assert_eq!(found.runtime.as_deref(), Some("Node · pnpm 11.9 · Rust · Go 1.22"));
        assert_eq!(
            found.install.as_deref(),
            Some(
                "pnpm install --frozen-lockfile && cargo fetch --manifest-path apps/gpui/Cargo.toml \
                 && cargo fetch --manifest-path crates/ws/Cargo.toml && go -C services/api mod download \
                 && cargo fetch --manifest-path apps/desktop/src-tauri/Cargo.toml"
            )
        );
        let apps: Vec<(&str, &str)> = found.apps.iter().map(|a| (a.name.as_str(), a.path.as_str())).collect();
        assert_eq!(
            apps,
            [
                ("web", "apps/web"),
                ("gpui-app", "apps/gpui"),
                ("ws", "crates/ws"),
                ("api", "services/api"),
                ("dray", "apps/desktop/src-tauri"),
            ]
        );
        assert_eq!(found.apps[4].test.as_deref(), Some("cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml"));
        assert_eq!(found.apps[3].build.as_deref(), Some("go -C services/api build ./..."));
    }

    #[test]
    fn reads_a_python_project_in_a_subfolder() {
        let dir = Scratch::new();
        write(dir.path(), "server/uv.lock", "");
        write(dir.path(), ".python-version", "3.12.4\n");
        let found = detect(dir.path());
        assert_eq!(found.runtime.as_deref(), Some("Python 3.12 · uv"));
        assert_eq!(found.install.as_deref(), Some("uv --directory server sync"));
        assert_eq!(found.apps[0].test.as_deref(), Some("uv --directory server run pytest"));
    }

    /// Dray's own Android app, laid out as `apps/android` is: its plugin and
    /// Java release sit in the module's script, one folder down.
    #[test]
    fn reads_an_android_app_in_a_subfolder() {
        let dir = Scratch::new();
        let root = dir.path();
        write(root, "apps/android/settings.gradle.kts", "rootProject.name = \"Dray\"\ninclude(\":app\")\n");
        write(root, "apps/android/build.gradle.kts", "plugins { id(\"com.android.application\") version \"9.5.2\" apply false }\n");
        write(root, "apps/android/gradlew", "#!/bin/sh\n");
        write(root, "apps/android/app/build.gradle.kts", "compileOptions { sourceCompatibility = JavaVersion.VERSION_17 }\n");
        // An included build is the outer build's, not an app of its own.
        write(root, "apps/android/build-logic/settings.gradle.kts", "rootProject.name = \"build-logic\"\n");
        let found = detect(root);
        assert_eq!(found.runtime.as_deref(), Some("JDK 17 · Android SDK"));
        let install = found.install.unwrap();
        assert!(install.starts_with("sudo apt-get update && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y openjdk-17-jdk-headless curl unzip && "));
        assert!(install.contains("sdkmanager --licenses") && install.contains("/etc/profile.d/android.sh"));
        assert_eq!(
            found.apps,
            vec![DetectedApp {
                name: "android".into(),
                path: "apps/android".into(),
                build: Some("cd apps/android && ./gradlew assembleDebug".into()),
                test: Some("cd apps/android && ./gradlew testDebugUnitTest".into()),
            }]
        );
    }

    /// A plain Gradle build at the root takes the JDK its toolchain names and
    /// Gradle's own tasks; with no wrapper, Gradle comes from apt.
    #[test]
    fn reads_a_gradle_build_at_the_root() {
        let dir = Scratch::new();
        write(dir.path(), "settings.gradle", "rootProject.name = 'svc'\n");
        write(dir.path(), "build.gradle", "java { toolchain { languageVersion = JavaLanguageVersion.of(21) } }\n");
        let found = detect(dir.path());
        assert_eq!(found.runtime.as_deref(), Some("JDK 21"));
        assert_eq!(
            found.install.as_deref(),
            Some("sudo apt-get update && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y openjdk-21-jdk-headless gradle")
        );
        assert_eq!(found.apps[0].build.as_deref(), Some("gradle assemble"));
        assert_eq!(found.apps[0].test.as_deref(), Some("gradle test"));
        assert_eq!((java_release("VERSION_1_8 JavaVersion.VERSION_1_8"), jdk_package(19)), (Some(8), "openjdk-21-jdk-headless".into()));
    }

    /// GitHub detection opens a module's build script three folders down.
    #[test]
    fn a_github_listing_reads_gradle_scripts() {
        let entry = |path: &str| serde_json::json!({ "path": path, "type": "blob", "sha": "ab12" });
        let listing = serde_json::json!({ "tree": [
            entry("apps/android/settings.gradle.kts"),
            entry("apps/android/gradlew"),
            entry("apps/android/app/build.gradle.kts"),
            entry("apps/android/app/src/main/AndroidManifest.xml"),
        ]});
        let (blobs, _) = index_listing(&listing);
        let mut picked: Vec<&str> = wanted(&blobs).iter().map(|(p, _)| p.as_str()).collect();
        picked.sort();
        assert_eq!(picked, ["apps/android/app/build.gradle.kts", "apps/android/settings.gradle.kts"]);
    }

    /// A workflow's own apt line and a local action's, continued over lines,
    /// go first in Install; brew, flags, versions and `$VARS` don't count.
    #[test]
    fn installs_the_system_packages_ci_installs() {
        let dir = Scratch::new();
        let root = dir.path();
        write(root, "Cargo.toml", "[package]\nname = \"x\"\n");
        write(
            root,
            ".github/workflows/ci.yml",
            "jobs:\n  linux:\n    runs-on: ubuntu-22.04\n    steps:\n      - run: sudo apt-get update && sudo apt-get install -y --no-install-recommends libssl-dev pkg-config=0.29 $EXTRA\n      # - run: sudo apt-get install -y commented-out\n  mac:\n    runs-on: macos-latest\n    steps:\n      - run: brew install xcodegen\n",
        );
        write(
            root,
            ".github/actions/setup/action.yml",
            "runs:\n  using: composite\n  steps:\n    - shell: bash\n      run: |\n        sudo apt-get install -y libwebkit2gtk-4.1-dev \\\n          libssl-dev libxkbcommon-x11-dev\n",
        );
        write(root, ".github/workflows/notes.md", "apt-get install -y ignored\n");
        let found = detect(root);
        assert_eq!(
            found.install.as_deref(),
            Some(
                "sudo apt-get update && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y \
                 libssl-dev pkg-config libwebkit2gtk-4.1-dev libxkbcommon-x11-dev && cargo fetch"
            )
        );

        let listing = serde_json::json!({ "tree": [
            { "path": ".github", "type": "tree", "sha": "ab" },
            { "path": ".github/workflows", "type": "tree", "sha": "ab" },
            { "path": ".github/workflows/ci.yml", "type": "blob", "sha": "ab" },
            { "path": ".github/workflows/notes.md", "type": "blob", "sha": "ab" },
            { "path": ".github/actions", "type": "tree", "sha": "ab" },
            { "path": ".github/actions/setup", "type": "tree", "sha": "ab" },
            { "path": ".github/actions/setup/action.yml", "type": "blob", "sha": "ab" },
        ]});
        let (blobs, dirs) = index_listing(&listing);
        let picked: Vec<&str> = wanted(&blobs).iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(picked, [".github/workflows/ci.yml", ".github/actions/setup/action.yml"]);
        let contents = HashMap::from([(
            ".github/actions/setup/action.yml".to_string(),
            b"run: sudo apt install -y libgtk-3-dev".to_vec(),
        )]);
        let files = blobs.into_iter().map(|(p, _)| p).collect();
        let remote = Remote { name: "x".into(), files, dirs, contents };
        assert_eq!(ci_packages(&remote), ["libgtk-3-dev"]);
    }

    /// Frameworks a manifest names bring their packages, after CI's and
    /// without repeating one.
    #[test]
    fn installs_the_packages_a_framework_needs() {
        let dir = Scratch::new();
        let root = dir.path();
        write(root, "package.json", r#"{"workspaces":["apps/*"],"devDependencies":{"@tauri-apps/cli":"2"}}"#);
        write(root, "apps/ui/package.json", r#"{"name":"ui","dependencies":{"electron":"30"}}"#);
        write(root, "apps/native/package.json", r#"{"name":"native"}"#);
        write(root, "apps/native/binding.gyp", "{}");
        write(root, "apps/win/Cargo.toml", "[package]\nname = \"win\"\n[dependencies]\ngpui-pre-macos = \"0.3\"\n[dependencies.tauri]\nversion = \"2\"\n");
        write(root, ".github/workflows/ci.yml", "- run: sudo apt-get install -y libgtk-3-dev ripgrep\n");
        let found = detect(root);
        let install = found.install.unwrap();
        let list = install.split(" && ").find(|c| c.contains("apt-get install")).unwrap();
        let names: Vec<&str> = list.split_whitespace().skip_while(|w| *w != "-y").skip(1).collect();
        assert_eq!(&names[..2], ["libgtk-3-dev", "ripgrep"]);
        for wanted in ["libwebkit2gtk-4.1-dev", "libxkbcommon-x11-dev", "libnss3-dev", "xvfb", "build-essential"] {
            assert!(names.contains(&wanted), "{wanted} missing from {names:?}");
        }
        assert_eq!(names.iter().filter(|n| **n == "libgtk-3-dev").count(), 1);
        assert!(!names.contains(&"libpq-dev"));
        assert!(!names.contains(&"glslc"), "nothing here uses Vulkan");
    }

    /// Vulkan comes in only where the repo asks for it: a feature turned on
    /// over several lines, a crate, or a build script calling `glslc`.
    #[test]
    fn installs_vulkan_only_where_the_repo_uses_it() {
        let vulkan = |found: &DetectedSetup| found.install.as_deref().is_some_and(|i| i.contains("glslc libvulkan-dev"));
        let cases = [
            (
                "[target.'cfg(target_os = \"linux\")'.dependencies]\ntranscribe-cpp = { version = \"0.4\", features = [\n  \"vulkan\",\n], optional = true }\n",
                None,
            ),
            ("[features]\ngpu = [\"whisper-rs/vulkan\"]\n[dependencies]\nwhisper-rs = \"0.13\"\n", None),
            ("[dependencies]\nash = \"0.38\"\n", None),
            ("[package]\nname = \"x\"\n", Some(("build.rs", "fn main() { std::process::Command::new(\"glslc\"); }"))),
        ];
        for (toml, file) in cases {
            let dir = Scratch::new();
            write(dir.path(), "Cargo.toml", toml);
            if let Some((name, text)) = file {
                write(dir.path(), name, text);
            }
            assert!(vulkan(&detect(dir.path())), "{toml}");
        }
        let plain = Scratch::new();
        write(plain.path(), "Cargo.toml", "[package]\nname = \"x\"\n[features]\nvulkan = []\n");
        assert!(!vulkan(&detect(plain.path())), "a crate's own feature named vulkan turns nothing on");
    }

    #[test]
    fn reads_env_names_from_examples() {
        let dir = Scratch::new();
        let root = dir.path();
        write(root, "package.json", r#"{"workspaces":["apps/*"]}"#);
        write(root, "apps/web/package.json", r#"{"name":"web"}"#);
        write(root, ".env.example", "# Database\nDATABASE_URL=postgres://localhost\nexport API_KEY=\n\nnot a var\n1BAD=x\n");
        write(root, "apps/web/.env.sample", "API_KEY=again\nNEXT_PUBLIC_URL=\"http://x\"\n");
        assert_eq!(detect(root).env, ["DATABASE_URL", "API_KEY", "NEXT_PUBLIC_URL"]);
    }
}
