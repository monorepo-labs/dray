//! An agent's files as they stood before its update, put back where that
//! update is stopped partway. npm killed mid-install leaves no agent at all,
//! and Homebrew interrupted mid-cask leaves the old version renamed.
//!
//! What is kept follows how the agent was installed: every link on the way to
//! it, then npm's one package, the shared `node_modules` of bun and pnpm,
//! Homebrew's folder for it, or its one file.

use crate::untracked::Stamp;
use std::collections::HashSet;
use std::ffi::OsString;
use std::io;
use std::path::{Component, Path, PathBuf};

pub(crate) struct Kept {
    /// Holds the copies, one numbered entry each. Deleted on drop, unless left.
    dir: PathBuf,
    left: bool,
    items: Vec<Item>,
    /// `(folder, name)` of what npm renames to `.name-XXXXXXXX` while it
    /// works, with those there already: one left behind is swept.
    retired: Vec<(PathBuf, String, HashSet<OsString>)>,
}

struct Item {
    at: PathBuf,
    /// Relative to `at`, parents first; empty for `at` itself.
    entries: Vec<(PathBuf, Kind)>,
    /// Other packages live here too, so a package new here is left alone.
    shared: bool,
}

enum Kind {
    Dir,
    /// Its target, and whether that is a folder, which Windows has to be told.
    Link(PathBuf, bool),
    File(Option<Id>),
}

/// The same file, unwritten: npm gives every file it unpacks one fixed date,
/// so a size and a date alone would take a new version's for the old one's.
#[derive(PartialEq)]
struct Id(Stamp, #[cfg(windows)] Option<(u64, u64)>);

impl Id {
    fn of(path: &Path) -> Option<Self> {
        Some(Self(
            Stamp::read(path)?,
            #[cfg(windows)]
            crate::platform::file_id(path),
        ))
    }
}

impl Kept {
    /// Copies the agent `bin` starts into a folder of its own in `folder`,
    /// which is that agent's alone. Blocking.
    pub(crate) fn take(bin: &Path, folder: &Path) -> io::Result<Self> {
        let dir = folder.join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir)?;
        let mut kept = Self { dir, left: false, items: Vec::new(), retired: Vec::new() };
        for launcher in launchers(bin) {
            kept.follow(&launcher, 0)?;
        }
        Ok(kept)
    }

    /// Keeps `path` and what it leads to: a link's target, or the package a
    /// launcher script starts. A folder on the way can be a link too, as
    /// Homebrew's `opt/<name>` and pnpm's projects are.
    fn follow(&mut self, path: &Path, hops: usize) -> io::Result<()> {
        if hops > 32 || self.items.iter().any(|item| item.at == path) {
            return Ok(());
        }
        let package = package_of(path);
        let inside = match &package {
            Some(Package::Shared(project)) => Some(project.as_path()),
            Some(Package::Npm(root) | Package::Brew(root)) => root.parent(),
            None => path.parent(),
        };
        let folders: Vec<&Path> = inside.into_iter().flat_map(Path::ancestors).collect();
        for folder in folders.into_iter().rev() {
            if let Ok(target) = std::fs::read_link(folder) {
                self.keep(folder, false)?;
                let rest = path.strip_prefix(folder).unwrap_or(Path::new(""));
                return self.follow(&beside(folder, &target).join(rest), hops + 1);
            }
        }
        if let Some(package) = package {
            return self.keep_package(package);
        }
        self.note_retired(path);
        self.keep(path, false)?;
        let target = match std::fs::read_link(path) {
            Ok(target) => Some(beside(path, &target)),
            Err(_) => launched_by(path),
        };
        match target {
            Some(target) => self.follow(&target, hops + 1),
            None => Ok(()),
        }
    }

    fn keep_package(&mut self, package: Package) -> io::Result<()> {
        match package {
            Package::Npm(root) => {
                self.note_retired(&root);
                self.keep(&root, false)
            }
            Package::Shared(project) => {
                for name in PROJECT_FILES {
                    self.keep(&project.join(name), true)?;
                }
                Ok(())
            }
            Package::Brew(root) => {
                if let Some((prefix, name)) = root.parent().and_then(Path::parent).zip(root.file_name()) {
                    self.keep(&prefix.join("opt").join(name), false)?;
                    self.keep(&prefix.join("var/homebrew/linked").join(name), false)?;
                }
                self.keep(&root, false)
            }
        }
    }

    fn note_retired(&mut self, path: &Path) {
        if let Some((folder, name)) = path.parent().zip(path.file_name().and_then(|n| n.to_str())) {
            let there = retired_in(folder, name).collect();
            self.retired.push((folder.to_path_buf(), name.to_string(), there));
        }
    }

    /// Copies `at`, whole where it is a folder. One not there is not kept.
    fn keep(&mut self, at: &Path, shared: bool) -> io::Result<()> {
        if self.items.iter().any(|item| item.at == at) || std::fs::symlink_metadata(at).is_err() {
            return Ok(());
        }
        let mut entries = Vec::new();
        copy_tree(at, &self.dir.join(self.items.len().to_string()), PathBuf::new(), &mut entries)?;
        self.items.push(Item { at: at.to_path_buf(), entries, shared });
        Ok(())
    }

    /// Makes the agent's files what they were. What the update never reached
    /// is left as it is, so a program running from there keeps running. Goes
    /// on past a failure and answers the first. Blocking.
    pub(crate) fn put_back(self) -> io::Result<()> {
        let mut first = Ok(());
        let mut note = |done: io::Result<()>| {
            if first.is_ok() {
                first = done;
            }
        };
        for (n, item) in self.items.iter().enumerate() {
            let copy = self.dir.join(n.to_string());
            if let Some(parent) = item.at.parent() {
                note(std::fs::create_dir_all(parent));
            }
            for (rel, kind) in &item.entries {
                note(put(&under(&copy, rel), &under(&item.at, rel), kind));
            }
            let had: HashSet<&Path> = item.entries.iter().map(|(rel, _)| rel.as_path()).collect();
            sweep(item, Path::new(""), &had);
        }
        if let Err(err) = first {
            let said = io::Error::new(err.kind(), format!("{err}; a copy is in {}", self.dir.display()));
            self.leave();
            return Err(said);
        }
        for (folder, name, there) in &self.retired {
            for left in retired_in(folder, name).filter(|left| !there.contains(left)) {
                let _ = remove(&folder.join(left));
            }
        }
        Ok(())
    }
}

impl Kept {
    /// Leaves the copies on disk: they may be the only whole agent left. One
    /// left earlier is the better one, and enough.
    pub(crate) fn leave(mut self) {
        let copies = self.dir.parent().and_then(|folder| std::fs::read_dir(folder).ok()).into_iter().flatten().count();
        self.left = copies == 1;
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        if self.left {
            return;
        }
        let _ = remove(&self.dir);
        // Kept where an earlier copy is still in it.
        if let Some(folder) = self.dir.parent() {
            let _ = std::fs::remove_dir(folder);
        }
    }
}

enum Package {
    /// `node_modules/<name>`, its own dependencies inside it.
    Npm(PathBuf),
    /// The project bun, pnpm or yarn installs global packages into, their
    /// dependencies side by side.
    Shared(PathBuf),
    /// `Cellar/<name>` or `Caskroom/<name>`, every version in it.
    Brew(PathBuf),
}

const PROJECT_FILES: [&str; 7] =
    ["package.json", "bun.lock", "bun.lockb", "pnpm-lock.yaml", "yarn.lock", ".pnpm", "node_modules"];

fn package_of(path: &Path) -> Option<Package> {
    let parts: Vec<Component> = path.components().collect();
    let to = |n: usize| parts.get(..n).map(|p| p.iter().collect::<PathBuf>());
    let named = |names: &[&str]| parts.iter().position(|c| names.iter().any(|n| c.as_os_str() == *n));
    if let Some(at) = named(&["Cellar", "Caskroom"]) {
        return to(at + 2).map(Package::Brew);
    }
    let at = named(&["node_modules"])?;
    let project = to(at)?;
    if project.join("package.json").is_file() {
        return Some(Package::Shared(project));
    }
    let scoped = parts.get(at + 1)?.as_os_str().to_string_lossy().starts_with('@');
    to(at + if scoped { 3 } else { 2 }).map(Package::Npm)
}

/// The files that start an agent: on Windows npm writes three beside each
/// other, `pi`, `pi.cmd` and `pi.ps1`.
fn launchers(bin: &Path) -> Vec<PathBuf> {
    let mut all = vec![bin.to_path_buf()];
    if cfg!(windows) {
        all.extend(["", "cmd", "ps1"].map(|ext| bin.with_extension(ext)).into_iter().filter(|p| p != bin && p.is_file()));
    }
    all
}

/// The script inside a `node_modules` that a launcher script starts: npm's
/// and pnpm's name it relative to themselves.
fn launched_by(launcher: &Path) -> Option<PathBuf> {
    // A shim is a page at most, and an agent can be a 400 MB binary.
    if std::fs::metadata(launcher).ok()?.len() > 64 * 1024 {
        return None;
    }
    let text = std::fs::read_to_string(launcher).ok()?;
    text.split(['"', '\''])
        .filter(|quoted| quoted.contains("node_modules"))
        .map(|quoted| {
            let rel = ["$basedir", "%dp0%", "%~dp0"].iter().find_map(|own| quoted.strip_prefix(own)).unwrap_or(quoted);
            beside(launcher, Path::new(&rel.trim_start_matches(['/', '\\']).replace('\\', "/")))
        })
        .find(|target| target.is_file())
}

/// `target` as a link at `path` names it, with its `..` walked by name.
fn beside(path: &Path, target: &Path) -> PathBuf {
    let mut out = path.parent().map(Path::to_path_buf).unwrap_or_default();
    for part in target.components() {
        match part {
            Component::ParentDir => drop(out.pop()),
            Component::CurDir => {}
            part => out.push(part),
        }
    }
    out
}

/// `root` itself where `rel` is empty: joining that adds a slash, which turns
/// a file's path into one that names nothing.
fn under(root: &Path, rel: &Path) -> PathBuf {
    if rel.as_os_str().is_empty() { root.to_path_buf() } else { root.join(rel) }
}

fn copy_tree(from: &Path, to: &Path, rel: PathBuf, entries: &mut Vec<(PathBuf, Kind)>) -> io::Result<()> {
    let (source, copy) = (under(from, &rel), under(to, &rel));
    let meta = std::fs::symlink_metadata(&source)?;
    if meta.is_symlink() {
        entries.push((rel, Kind::Link(std::fs::read_link(&source)?, source.is_dir())));
    } else if meta.is_dir() {
        std::fs::create_dir_all(&copy)?;
        entries.push((rel.clone(), Kind::Dir));
        for entry in std::fs::read_dir(&source)? {
            copy_tree(from, to, rel.join(entry?.file_name()), entries)?;
        }
    } else if meta.is_file() {
        // Read first: a file written while it is copied then reads as moved.
        let id = Id::of(&source);
        std::fs::copy(&source, &copy)?;
        entries.push((rel, Kind::File(id)));
    }
    Ok(())
}

fn put(copy: &Path, dest: &Path, kind: &Kind) -> io::Result<()> {
    let there = std::fs::symlink_metadata(dest).ok();
    match kind {
        Kind::Dir => {
            if there.as_ref().is_some_and(|m| m.is_dir()) {
                return Ok(());
            }
            remove(dest)?;
            std::fs::create_dir_all(dest)
        }
        Kind::Link(target, folder) => {
            if std::fs::read_link(dest).is_ok_and(|now| now == *target) {
                return Ok(());
            }
            remove(dest)?;
            link(target, dest, *folder)
        }
        Kind::File(id) => {
            if id.is_some() && Id::of(dest) == *id {
                return Ok(());
            }
            if there.is_some_and(|m| m.is_dir()) {
                remove(dest)?;
            }
            // Moved, so that an update that filled the disk is undone too. A
            // copy on another disk has to be copied.
            if replace(copy, dest).is_ok() {
                return Ok(());
            }
            let mut name = OsString::from(".dray-back-");
            name.push(dest.file_name().unwrap_or_default());
            let beside = dest.with_file_name(name);
            std::fs::copy(copy, &beside)?;
            replace(&beside, dest).inspect_err(|_| drop(std::fs::remove_file(&beside)))
        }
    }
}

#[cfg(unix)]
fn replace(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::rename(from, to)
}

#[cfg(windows)]
fn replace(from: &Path, to: &Path) -> io::Result<()> {
    crate::platform::replace_running(from, to)
}

#[cfg(unix)]
fn link(target: &Path, at: &Path, _folder: bool) -> io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}

/// A junction where Windows refuses a link, as it does for most users: pnpm
/// links its folders with those.
#[cfg(windows)]
fn link(target: &Path, at: &Path, folder: bool) -> io::Result<()> {
    if !folder {
        return std::os::windows::fs::symlink_file(target, at);
    }
    std::os::windows::fs::symlink_dir(target, at).or_else(|refused| {
        let mut mklink = std::process::Command::new("cmd");
        std::os::windows::process::CommandExt::creation_flags(&mut mklink, crate::platform::CREATE_NO_WINDOW);
        let made = mklink.args(["/C", "mklink", "/J"]).arg(at).arg(beside(at, target)).output()?;
        if made.status.success() { Ok(()) } else { Err(refused) }
    })
}

/// Deletes what the update added under `item`.
fn sweep(item: &Item, rel: &Path, had: &HashSet<&Path>) {
    let at = under(&item.at, rel);
    if !std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_dir()) {
        return;
    }
    for entry in std::fs::read_dir(&at).into_iter().flatten().flatten() {
        let rel = rel.join(entry.file_name());
        if had.contains(rel.as_path()) {
            sweep(item, &rel, had);
        } else if !(item.shared && is_package(&rel)) {
            let _ = remove(&entry.path());
        }
    }
}

/// `name`, `@scope` or `@scope/name`: a package's own folder, and not one an
/// installer works in, as bun does in `.old-XXXXXXXXXXXXXXXX`.
fn is_package(rel: &Path) -> bool {
    let mut parts = rel.iter().map(|part| part.to_string_lossy());
    let first = parts.next().unwrap_or_default();
    !first.starts_with('.') && parts.count() <= usize::from(first.starts_with('@'))
}

/// What npm has renamed `name` to in `folder`.
fn retired_in(folder: &Path, name: &str) -> impl Iterator<Item = OsString> {
    let start = format!(".{name}-");
    std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.file_name()).filter(move |file| {
        file.to_str().and_then(|f| f.strip_prefix(&start)).is_some_and(|hash| hash.len() == 8)
    })
}

/// Deletes `path`, whatever it is. One not there is no error.
pub(crate) fn remove(path: &Path) -> io::Result<()> {
    let gone = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
        // A folder's link on Windows goes as a folder.
        Ok(_) => std::fs::remove_file(path).or_else(|e| std::fs::remove_dir(path).map_err(|_| e)),
        Err(e) => Err(e),
    };
    gone.or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Root(PathBuf);

    impl Root {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("dray-keep-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&root).unwrap();
            // A Mac's temp folder is behind a link, which would be kept too.
            #[cfg(unix)]
            let root = root.canonicalize().unwrap();
            Self(root)
        }

        fn at(&self, path: &str) -> PathBuf {
            self.0.join(path)
        }

        fn write(&self, path: &str, text: &str) {
            let path = self.at(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn link(&self, target: &str, path: &str) {
            let path = self.at(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            link(Path::new(target), &path, beside(&path, Path::new(target)).is_dir()).unwrap();
        }

        fn keep(&self, bin: &str) -> Kept {
            Kept::take(&self.at(bin), &self.at("copies")).unwrap()
        }

        /// Everything there, links by where they point.
        fn all(&self) -> Vec<String> {
            fn walk(root: &Path, at: &Path, out: &mut Vec<String>) {
                for entry in std::fs::read_dir(at).unwrap().flatten() {
                    let path = entry.path();
                    let name = path.strip_prefix(root).unwrap().display().to_string().replace('\\', "/");
                    match std::fs::read_link(&path) {
                        _ if name == "copies" => {}
                        Ok(target) => out.push(format!("{name} -> {}", target.display())),
                        Err(_) if path.is_dir() => walk(root, &path, out),
                        Err(_) => out.push(format!("{name}: {}", std::fs::read_to_string(&path).unwrap())),
                    }
                }
            }
            let mut out = Vec::new();
            walk(&self.0, &self.0, &mut out);
            out.sort();
            out
        }
    }

    impl Drop for Root {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn delete(path: PathBuf) {
        std::fs::symlink_metadata(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        remove(&path).unwrap();
    }

    /// Written over where it stands, as Antigravity's updater does.
    #[test]
    fn a_single_file_cut_off_half_written_is_put_back() {
        let root = Root::new();
        root.write("bin/agy", "the whole old program");
        root.write("bin/other", "x");
        let before = root.all();
        let kept = root.keep("bin/agy");
        std::fs::write(root.at("bin/agy"), "the new").unwrap();
        kept.put_back().unwrap();
        assert_eq!(root.all(), before);
        assert!(!root.at("copies").exists());
    }

    /// What the update never reached is not touched: a session may be running
    /// from it.
    #[cfg(unix)]
    #[test]
    fn a_file_the_update_never_reached_stays_the_same_file() {
        use std::os::unix::fs::MetadataExt;
        let root = Root::new();
        root.write("bin/agy", "the whole old program");
        let id = || std::fs::metadata(root.at("bin/agy")).unwrap().ino();
        let before = id();
        root.keep("bin/agy").put_back().unwrap();
        assert_eq!(id(), before);
    }

    /// npm's own launchers on Windows, which name the package's script.
    #[test]
    fn a_package_named_by_a_launcher_script_is_put_back() {
        let root = Root::new();
        let script = "node_modules/@earendil-works/pi-coding-agent/dist/cli.js";
        root.write("npm/pi", &format!("#!/bin/sh\nexec node  \"$basedir/{script}\" \"$@\"\n"));
        root.write("npm/pi.cmd", &format!("@ECHO off\r\n\"%_prog%\"  \"%dp0%\\{}\" %*\r\n", script.replace('/', "\\")));
        root.write(&format!("npm/{script}"), "old");
        root.write("npm/node_modules/@earendil-works/pi-coding-agent/node_modules/dep/index.js", "old");
        root.write("npm/node_modules/other/index.js", "other");
        let before = root.all();
        for launcher in ["npm/pi", "npm/pi.cmd"] {
            let kept = root.keep(launcher);
            let scope = root.at("npm/node_modules/@earendil-works");
            std::fs::rename(scope.join("pi-coding-agent"), scope.join(".pi-coding-agent-x1Y2z3W4")).unwrap();
            root.write(&format!("npm/{script}"), "new");
            delete(root.at(launcher));
            kept.put_back().unwrap();
            assert_eq!(root.all(), before, "{launcher}");
        }
    }

    /// bun installs every global package side by side in one project.
    #[cfg(unix)]
    #[test]
    fn a_shared_project_gets_the_agent_back_and_keeps_what_is_new() {
        let root = Root::new();
        let project = "install/global";
        root.write(&format!("{project}/package.json"), "{pi 1}");
        root.write(&format!("{project}/bun.lock"), "pi 1");
        root.write(&format!("{project}/node_modules/@scope/pi/cli.js"), "old");
        root.write(&format!("{project}/node_modules/dep/index.js"), "old");
        root.link("../install/global/node_modules/@scope/pi/cli.js", "bin/pi");
        let before = root.all();
        let kept = root.keep("bin/pi");
        root.write(&format!("{project}/package.json"), "{pi 2}");
        root.write(&format!("{project}/node_modules/@scope/pi/new.js"), "new");
        std::fs::rename(root.at(&format!("{project}/node_modules/dep")), root.at(&format!("{project}/node_modules/.old-5AC9"))).unwrap();
        delete(root.at("bin/pi"));
        root.write(&format!("{project}/node_modules/mine/index.js"), "installed meanwhile");
        kept.put_back().unwrap();
        let after: Vec<_> = root.all().into_iter().filter(|line| !line.contains("/mine/")).collect();
        assert_eq!(after, before);
        assert!(root.at(&format!("{project}/node_modules/mine/index.js")).exists());
    }

    /// pnpm: a shim, naming a link to the project, whose packages are links.
    #[cfg(unix)]
    #[test]
    fn a_pnpm_install_is_put_back() {
        let root = Root::new();
        root.write("bin/pi", "#!/bin/sh\nexec node \"$basedir_abs\"/'../global/v11/ab12/node_modules/@scope/pi/cli.js' \"$@\"\n");
        root.write("store/pi@1/cli.js", "old");
        root.write("store/pi@2/cli.js", "new");
        root.write("global/v11/33b6b-1/package.json", "{pi 1}");
        root.link("../../../../../store/pi@1", "global/v11/33b6b-1/node_modules/@scope/pi");
        root.link("33b6b-1", "global/v11/ab12");
        let before = root.all();
        let kept = root.keep("bin/pi");
        delete(root.at("global/v11/ab12"));
        delete(root.at("global/v11/33b6b-1"));
        delete(root.at("bin/pi"));
        root.link("33b6b-2", "global/v11/ab12");
        kept.put_back().unwrap();
        assert_eq!(root.all(), before);
        assert_eq!(std::fs::read_to_string(root.at("global/v11/ab12/node_modules/@scope/pi/cli.js")).unwrap(), "old");
    }

    /// Homebrew caught mid-cask: the old version renamed, its link gone.
    #[cfg(unix)]
    #[test]
    fn a_homebrew_cask_is_put_back() {
        let root = Root::new();
        root.write("Caskroom/codex/1.0/codex", "old");
        root.write("Caskroom/codex/.metadata/1.0/codex.json", "old");
        root.link("../Caskroom/codex/1.0/codex", "bin/codex");
        let before = root.all();
        let kept = root.keep("bin/codex");
        std::fs::rename(root.at("Caskroom/codex/1.0"), root.at("Caskroom/codex/1.0.upgrading")).unwrap();
        root.write("Caskroom/codex/2.0/codex", "ne");
        delete(root.at("bin/codex"));
        kept.put_back().unwrap();
        assert_eq!(root.all(), before);
    }

    /// And mid-formula, whose version is also linked from `opt`.
    #[cfg(unix)]
    #[test]
    fn a_homebrew_formula_is_put_back() {
        let root = Root::new();
        root.write("Cellar/opencode/1.0/bin/opencode", "old");
        root.link("../Cellar/opencode/1.0/bin/opencode", "bin/opencode");
        root.link("../Cellar/opencode/1.0", "opt/opencode");
        root.link("../../../Cellar/opencode/1.0", "var/homebrew/linked/opencode");
        let before = root.all();
        let kept = root.keep("bin/opencode");
        root.write("Cellar/opencode/2.0/bin/opencode", "ne");
        for link in ["bin/opencode", "opt/opencode", "var/homebrew/linked/opencode"] {
            delete(root.at(link));
        }
        root.link("../Cellar/opencode/2.0", "opt/opencode");
        kept.put_back().unwrap();
        assert_eq!(root.all(), before);
    }

    /// A `PATH` through `opt`, a link to the version's own folder.
    #[cfg(unix)]
    #[test]
    fn a_formula_found_through_opt_is_put_back() {
        let root = Root::new();
        root.write("Cellar/opencode/1.0/bin/opencode", "old");
        root.link("../Cellar/opencode/1.0", "opt/opencode");
        let before = root.all();
        let kept = root.keep("opt/opencode/bin/opencode");
        root.write("Cellar/opencode/2.0/bin/opencode", "ne");
        delete(root.at("Cellar/opencode/1.0"));
        delete(root.at("opt/opencode"));
        root.link("../Cellar/opencode/2.0", "opt/opencode");
        kept.put_back().unwrap();
        assert_eq!(root.all(), before);
    }

    /// Where the old files can't go back, neither copy of them is deleted, not
    /// even by the next update.
    #[cfg(unix)]
    #[test]
    fn a_failed_put_back_deletes_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let root = Root::new();
        root.write("lib/node_modules/pi/cli.js", "old");
        root.link("../lib/node_modules/pi/cli.js", "bin/pi");
        let kept = root.keep("bin/pi");
        std::fs::rename(root.at("lib/node_modules/pi"), root.at("lib/node_modules/.pi-x1Y2z3W4")).unwrap();
        std::fs::set_permissions(root.at("lib/node_modules"), std::fs::Permissions::from_mode(0o555)).unwrap();
        let copy = kept.dir.join("1/cli.js");
        kept.put_back().unwrap_err();
        assert!(root.at("lib/node_modules/.pi-x1Y2z3W4/cli.js").exists());
        assert!(copy.exists());
        std::fs::set_permissions(root.at("lib/node_modules"), std::fs::Permissions::from_mode(0o755)).unwrap();
        root.keep("bin/pi").put_back().unwrap();
        root.keep("bin/pi").leave();
        assert!(copy.exists());
        assert_eq!(std::fs::read_dir(root.at("copies")).unwrap().count(), 1, "a second copy was left");
    }
}
