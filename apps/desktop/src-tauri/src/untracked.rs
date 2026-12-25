//! Blob ids of a checkout's untracked files, remembered from one snapshot to
//! the next.
//!
//! [`crate::git::snapshot_tree`] runs `git add -A` on a throwaway copy of the
//! index. That copy carries git's stat cache for tracked files alone, so every
//! untracked one was read, hashed and compressed again on each send and each
//! turn's end: 1.5s for 40,000 small files, 15s for one of 600 MB.
//!
//! Only blob ids are kept, never the index that held them. An index carries
//! what was in it forward: a file since ignored stays listed, and a line-ending
//! conversion reads the blob already there. So git still builds every snapshot
//! off the real index and still decides what is untracked, and all this adds is
//! the id of a file nothing has touched.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant, SystemTime},
};

use anyhow::{bail, Result};
use tokio::{io::AsyncWriteExt, process::Command};

use crate::git::{stderr_or, IndexCopy, TempIndex};

/// Below both of these, hashing again costs less than asking.
const WORTH_FILES: usize = if cfg!(test) { 1 } else { 500 };
const WORTH_BYTES: u64 = 8 << 20;

/// A file touched this close to being read may change again and keep its stamp,
/// clocks being this coarse at worst.
const SETTLED: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 2000 });

/// Hashing again now and then renews the blobs, which `git gc` prunes once
/// nothing has written them for two weeks.
const LIVE: Duration = Duration::from_secs(24 * 60 * 60);

const MAX_FILES: usize = 200_000;
const MAX_CHECKOUTS: usize = if cfg!(test) { 1000 } else { 8 };

static CHECKOUTS: LazyLock<Mutex<HashMap<PathBuf, Arc<Checkout>>>> = LazyLock::new(Default::default);

type Files = HashMap<Box<[u8]>, Blob>;

pub(crate) struct Checkout {
    config: Vec<u8>,
    files: Files,
    since: Instant,
}

#[derive(Clone)]
struct Blob {
    stamp: Stamp,
    attrs: Box<[u8]>,
    /// `<mode> <oid>`, as git prints it and takes it back.
    entry: Box<str>,
}

/// What a file's content cannot change without moving. The change time catches
/// a rewrite that puts the modified time back, where the OS has one.
#[derive(Clone, PartialEq)]
pub(crate) struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    inode: (u64, u64, u32, i64, i64),
    #[cfg(windows)]
    inode: (u32, u64),
}

impl Stamp {
    pub(crate) fn read(path: &Path) -> Option<Self> {
        let meta = std::fs::symlink_metadata(path).ok()?;
        #[cfg(unix)]
        let inode = {
            use std::os::unix::fs::MetadataExt;
            (meta.dev(), meta.ino(), meta.mode(), meta.ctime(), meta.ctime_nsec())
        };
        #[cfg(windows)]
        let inode = {
            use std::os::windows::fs::MetadataExt;
            (meta.file_attributes(), meta.creation_time())
        };
        Some(Self { len: meta.len(), modified: meta.modified().ok(), inode })
    }

    fn older_than(&self, cutoff: SystemTime) -> bool {
        #[cfg(unix)]
        let changed = {
            let (_, _, _, secs, nanos) = self.inode;
            SystemTime::UNIX_EPOCH + Duration::new(secs.max(0) as u64, nanos as u32)
        };
        #[cfg(windows)]
        let changed = SystemTime::UNIX_EPOCH;
        self.modified.is_some_and(|modified| modified < cutoff) && changed < cutoff
    }
}

fn worth(files: usize, bytes: u64) -> bool {
    files >= WORTH_FILES || bytes >= WORTH_BYTES
}

/// The settings that decide what a file's blob holds. Read before the files
/// are, so an edit landing in between is seen by the next read.
pub(crate) async fn config(cwd: &str) -> Option<Vec<u8>> {
    run(Path::new(cwd), None, &["config", "-z", "--get-regexp", r"^(core|filter)\."], None).await.ok()
}

/// What is remembered of the checkout at `root`, unless its settings moved.
pub(crate) fn known(root: &Path, config: &[u8]) -> Option<Arc<Checkout>> {
    let mut checkouts = CHECKOUTS.lock().unwrap();
    let found = checkouts.get(root)?;
    if found.config == config && found.since.elapsed() < LIVE {
        return Some(found.clone());
    }
    checkouts.remove(root);
    None
}

pub(crate) fn forget(root: &Path) {
    CHECKOUTS.lock().unwrap().remove(root);
}

fn remember(root: PathBuf, checkout: Checkout) {
    let mut checkouts = CHECKOUTS.lock().unwrap();
    checkouts.insert(root, Arc::new(checkout));
    if checkouts.len() > MAX_CHECKOUTS {
        let oldest = checkouts.iter().min_by_key(|(_, c)| c.since).map(|(root, _)| root.clone());
        oldest.and_then(|root| checkouts.remove(&root));
    }
}

/// The files a snapshot took from memory.
pub(crate) struct Seeded {
    files: Files,
    since: Instant,
    /// Enough was left for git to hash that the next snapshot gains by it.
    pub(crate) learn: bool,
}

/// Puts every untracked file still as it was remembered into `index`, a fresh
/// copy of the real one, marked for `git add` to leave alone. `None` where too
/// few are left to be worth it.
pub(crate) async fn seed(root: &Path, index: &Path, checkout: Arc<Checkout>) -> Result<Option<Seeded>> {
    let paths = list(root, index).await?;
    let known: Vec<_> = paths.iter().filter(|path| checkout.files.contains_key(*path)).cloned().collect();
    let (attrs, stamps) = tokio::join!(attributes(root, index, &known), stamps(root, paths));
    let (attrs, stamps) = (attrs?, stamps?);

    let mut files = Files::new();
    let mut input = Vec::new();
    let (mut kept, mut left, mut left_files) = (0, 0, 0);
    for (path, stamp) in stamps {
        let Some(stamp) = stamp else { continue };
        let blob = checkout.files.get(&path).filter(|blob| {
            blob.stamp == stamp && attrs.get(&path).map_or(&[][..], Vec::as_slice) == &*blob.attrs
        });
        let Some(blob) = blob else {
            left += stamp.len;
            left_files += 1;
            continue;
        };
        kept += stamp.len;
        input.extend_from_slice(blob.entry.as_bytes());
        input.push(b'\t');
        input.extend_from_slice(&path);
        input.push(0);
        files.insert(path, blob.clone());
    }
    if !worth(files.len(), kept) {
        return Ok(None);
    }

    // `ignoreStat` marks each entry assume-unchanged as it goes in. Without it
    // they hold no stat data and `add` hashes every one.
    let args = ["-c", "core.ignoreStat=true", "update-index", "-z", "--index-info"];
    run(root, Some(index), &args, Some(input)).await?;
    Ok(Some(Seeded { files, since: checkout.since, learn: worth(left_files, left) }))
}

/// One finished snapshot, for [`Lesson::learn`] to read blob ids out of.
pub(crate) struct Lesson {
    pub(crate) root: PathBuf,
    /// The settings read before `git add` ran.
    pub(crate) config: Vec<u8>,
    /// The real index as the snapshot copied it, which is what says which of
    /// its files were untracked. `None` in a repo never staged.
    pub(crate) before: Option<IndexCopy>,
    pub(crate) after: TempIndex,
    pub(crate) started: SystemTime,
    pub(crate) seeded: Option<Seeded>,
}

impl Lesson {
    /// Remembers what the snapshot hashed, bar anything that may have moved
    /// while it did.
    pub(crate) async fn learn(self) -> Result<()> {
        let Self { root, config, before, after, started, seeded } = self;
        let index = TempIndex::holding(before.as_ref()).await?;

        let paths = list(&root, index.path()).await?;
        if paths.len() > MAX_FILES {
            return Ok(());
        }
        let args = ["ls-files", "-s", "-z"];
        let (staged, attrs) =
            tokio::join!(run(&root, Some(after.path()), &args, None), attributes(&root, index.path(), &paths));
        let (staged, attrs) = (staged?, attrs?);
        let (mut files, since) = seeded.map_or_else(|| (Files::new(), Instant::now()), |s| (s.files, s.since));

        let cutoff = started.checked_sub(SETTLED).unwrap_or(SystemTime::UNIX_EPOCH);
        let at = root.clone();
        let stamps = stamps(&root, paths).await?;
        let checkout = tokio::task::spawn_blocking(move || {
            let entries = entries(&staged);
            let mut still = HashMap::new();
            for (path, stamp) in stamps {
                let Some(stamp) = stamp.filter(|stamp| stamp.older_than(cutoff)) else { continue };
                let attrs = attrs.get(&path).cloned().unwrap_or_default();
                // A filter is a program of the reader's, free to answer
                // differently for a file that has not moved.
                if files.contains_key(&path) || has_filter(&attrs) || !folders_still(&at, &path, cutoff, &mut still) {
                    continue;
                }
                if let Some(entry) = entries.get(&*path) {
                    files.insert(path, Blob { stamp, attrs: attrs.into(), entry: (*entry).into() });
                }
            }
            Checkout { config, files, since }
        })
        .await?;

        let bytes = checkout.files.values().map(|blob| blob.stamp.len).sum();
        // Read again last: a setting that moved while `add` ran may have been
        // the one it hashed under.
        if worth(checkout.files.len(), bytes) && self::config(&root.to_string_lossy()).await.as_ref() == Some(&checkout.config) {
            remember(root, checkout);
        }
        Ok(())
    }
}

/// Whether no folder above `path` changed since `cutoff`, nor the attributes
/// each may hold: a file moved into place, or a `.gitattributes` deleted, shows
/// nowhere else.
fn folders_still(root: &Path, path: &[u8], cutoff: SystemTime, seen: &mut HashMap<PathBuf, bool>) -> bool {
    let Some(path) = native(path) else { return false };
    path.ancestors().skip(1).all(|folder| {
        *seen.entry(folder.to_path_buf()).or_insert_with(|| {
            let folder = root.join(folder);
            let still = |path: &Path| Stamp::read(path).map(|stamp| stamp.older_than(cutoff));
            still(&folder) == Some(true) && still(&folder.join(".gitattributes")) != Some(false)
        })
    })
}

/// The untracked files git would add: not ignored, and not a repository nested
/// in this one, which it lists with a trailing slash.
async fn list(root: &Path, index: &Path) -> Result<Vec<Box<[u8]>>> {
    let out = run(root, Some(index), &["ls-files", "-o", "--exclude-standard", "-z"], None).await?;
    Ok(out.split(|b| *b == 0).filter(|path| !path.is_empty() && !path.ends_with(b"/")).map(Into::into).collect())
}

/// Every attribute set on each of `paths`, as one string per file with any.
async fn attributes(root: &Path, index: &Path, paths: &[Box<[u8]>]) -> Result<HashMap<Box<[u8]>, Vec<u8>>> {
    if paths.is_empty() {
        return Ok(HashMap::new());
    }
    let out = run(root, Some(index), &["check-attr", "-a", "-z", "--stdin"], Some(paths.join(&0))).await?;
    let mut attrs: HashMap<Box<[u8]>, Vec<u8>> = HashMap::new();
    let mut fields = out.split(|b| *b == 0);
    while let (Some(path), Some(name), Some(value)) = (fields.next(), fields.next(), fields.next()) {
        let line = attrs.entry(path.into()).or_default();
        for part in [name, b"=", value, b"\n"] {
            line.extend_from_slice(part);
        }
    }
    Ok(attrs)
}

fn has_filter(attrs: &[u8]) -> bool {
    attrs.split(|b| *b == b'\n').any(|line| line.starts_with(b"filter=") && line != b"filter=unset")
}

/// `ls-files -s` as path to `<mode> <oid>`, without nested repositories or a
/// conflict's stages.
fn entries(staged: &[u8]) -> HashMap<&[u8], &str> {
    staged
        .split(|b| *b == 0)
        .filter_map(|line| {
            let tab = line.iter().position(|b| *b == b'\t')?;
            let entry = std::str::from_utf8(&line[..tab]).ok()?.strip_suffix(" 0")?;
            (!entry.starts_with("160000")).then_some((&line[tab + 1..], entry))
        })
        .collect()
}

async fn stamps(root: &Path, paths: Vec<Box<[u8]>>) -> Result<Vec<(Box<[u8]>, Option<Stamp>)>> {
    let root = root.to_path_buf();
    let read = move || {
        let stamp = |path: Box<[u8]>| {
            let stamp = native(&path).and_then(|native| Stamp::read(&root.join(native)));
            (path, stamp)
        };
        paths.into_iter().map(stamp).collect()
    };
    Ok(tokio::task::spawn_blocking(read).await?)
}

/// A path as git spells it, for the OS. Never through a lossy string: a name
/// that is not UTF-8 would be read as a file that is not there.
#[cfg(unix)]
fn native(path: &[u8]) -> Option<&Path> {
    use std::os::unix::ffi::OsStrExt;
    Some(Path::new(std::ffi::OsStr::from_bytes(path)))
}

#[cfg(not(unix))]
fn native(path: &[u8]) -> Option<&Path> {
    std::str::from_utf8(path).ok().map(Path::new)
}

/// One git run over raw bytes, `input` fed to it while its answer is read.
async fn run(root: &Path, index: Option<&Path>, args: &[&str], input: Option<Vec<u8>>) -> Result<Vec<u8>> {
    let mut cmd = Command::new("git");
    cmd.args(args).current_dir(root).kill_on_drop(true).env("GIT_OPTIONAL_LOCKS", "0");
    cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(index) = index {
        cmd.env("GIT_INDEX_FILE", index);
    }
    let mut child = cmd.spawn()?;
    let stdin = child.stdin.take();
    let feed = async move {
        if let (Some(mut stdin), Some(input)) = (stdin, input) {
            // A git that stopped reading says why on its way out.
            let _ = stdin.write_all(&input).await;
        }
    };
    let (_, out) = tokio::join!(feed, child.wait_with_output());
    let out = out?;
    if !out.status.success() {
        bail!(stderr_or(&out, || format!("git {} failed", args[0])));
    }
    Ok(out.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{snapshot, tests::scratch_repo, write_snapshot};
    use std::fs;

    /// One checkout, with every snapshot held to what git answers from scratch.
    struct Repo(PathBuf);

    impl Repo {
        async fn new() -> Self {
            Self(scratch_repo().await)
        }

        fn at(&self) -> &str {
            self.0.to_str().unwrap()
        }

        fn write(&self, path: &str, text: &str) {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        async fn git(&self, args: &[&str]) -> String {
            String::from_utf8(run(&self.0, None, args, None).await.unwrap()).unwrap()
        }

        /// Lets what was just written settle.
        async fn settle(&self) {
            tokio::time::sleep(SETTLED * 2).await;
        }

        /// A snapshot, checked against a plain one, and how many files it took
        /// from memory. `None` where it was a plain one itself.
        async fn snap(&self) -> Option<usize> {
            let before = fs::read(self.0.join(".git/index")).ok();
            let copy = IndexCopy::read(&self.0.join(".git/index")).await.ok();
            let plain = TempIndex::holding(copy.as_ref()).await.unwrap();
            let expected = write_snapshot(self.at(), plain.path()).await.expect("a plain snapshot");
            let (tree, lesson) = snapshot(self.at()).await.expect("a snapshot");
            assert_eq!(tree, expected);
            assert_eq!(fs::read(self.0.join(".git/index")).ok(), before, "the real index was written to");
            let lesson = lesson.expect("a repo teaches");
            let seeded = lesson.seeded.as_ref().map(|seeded| seeded.files.len());
            lesson.learn().await.unwrap();
            seeded
        }

        /// Snapshots until the untracked files now there are known.
        async fn known(&self, files: usize) {
            self.settle().await;
            self.snap().await;
            assert_eq!(self.snap().await, Some(files));
        }
    }

    impl Drop for Repo {
        fn drop(&mut self) {
            forget(&self.0);
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn untracked_files_edited_removed_renamed_and_added() {
        let repo = Repo::new().await;
        for name in ["a.txt", "b.txt", "c.txt", "dir/d.txt", "dir/deep/e \"quoted\"\t.txt"] {
            repo.write(name, name);
        }
        repo.known(5).await;

        repo.write("a.txt", "edited");
        fs::remove_file(repo.0.join("b.txt")).unwrap();
        fs::rename(repo.0.join("c.txt"), repo.0.join("dir/c.txt")).unwrap();
        repo.write("new.txt", "new");
        repo.write("keep.txt", "a tracked edit");
        assert_eq!(repo.snap().await, Some(2));
        repo.known(5).await;
    }

    /// Same length, and its old modified time put back.
    #[tokio::test]
    async fn a_rewrite_hiding_its_time_is_seen() {
        let repo = Repo::new().await;
        repo.write("a.txt", "one");
        repo.write("b.txt", "b");
        repo.known(2).await;

        let file = fs::File::options().write(true).open(repo.0.join("a.txt")).unwrap();
        let modified = file.metadata().unwrap().modified().unwrap();
        std::io::Write::write_all(&mut &file, b"two").unwrap();
        file.set_modified(modified).unwrap();
        drop(file);
        assert_eq!(repo.snap().await, Some(1));
    }

    /// The case a kept index gets wrong: nothing about the file moved, and it
    /// still has to leave the snapshot.
    #[tokio::test]
    async fn a_file_ignored_later_leaves_the_snapshot() {
        let repo = Repo::new().await;
        repo.write("out/a.txt", "a");
        repo.write("b.txt", "b");
        repo.known(2).await;

        repo.write(".gitignore", "out/\n");
        assert_eq!(repo.snap().await, Some(1));
        repo.write(".gitignore", "");
        repo.snap().await;
        fs::write(repo.0.join(".git/info/exclude"), "b.txt\n").unwrap();
        repo.snap().await;
    }

    #[tokio::test]
    async fn ignored_files_git_tracks_stay_in_the_snapshot() {
        let repo = Repo::new().await;
        repo.write(".gitignore", "*.log\n");
        repo.write("kept.log", "v1");
        repo.write("other.log", "never listed");
        repo.write("a.txt", "a");
        repo.git(&["add", "-f", "kept.log"]).await;
        repo.known(2).await;

        repo.write("kept.log", "v2");
        assert_eq!(repo.snap().await, Some(2));
        let (tree, _) = snapshot(repo.at()).await.unwrap();
        let listed = repo.git(&["ls-tree", "-r", "--name-only", &tree]).await;
        assert!(listed.contains("kept.log") && !listed.contains("other.log"), "{listed}");

        repo.git(&["add", "-f", "other.log"]).await;
        repo.snap().await;
        repo.git(&["rm", "-qf", "--cached", "kept.log"]).await;
        repo.snap().await;
        repo.git(&["commit", "-qam", "tracked"]).await;
        repo.snap().await;
    }

    /// Git tells the two apart only by the index being no newer than the file,
    /// so the times are set here: on the clock, it took a second ticking over
    /// between two snapshots to miss the edit.
    #[tokio::test]
    async fn an_edit_in_the_second_it_was_staged_is_seen() {
        let repo = Repo::new().await;
        // The change time can't be set.
        repo.git(&["config", "core.trustctime", "false"]).await;
        let staged = SystemTime::now() - Duration::from_secs(60);
        let stamp = |path: &str| {
            fs::File::options().write(true).open(repo.0.join(path)).unwrap().set_modified(staged).unwrap();
        };
        repo.write("a.txt", "a");
        repo.write("staged.txt", "v1");
        stamp("staged.txt");
        repo.git(&["add", "staged.txt"]).await;
        repo.write("staged.txt", "v2");
        stamp("staged.txt");
        stamp(".git/index");

        repo.settle().await;
        for seeded in [None, Some(1)] {
            assert_eq!(repo.snap().await, seeded);
            let (tree, _) = snapshot(repo.at()).await.unwrap();
            assert_eq!(repo.git(&["show", &format!("{tree}:staged.txt")]).await, "v2");
        }
    }

    #[tokio::test]
    async fn staging_and_committing_what_was_untracked() {
        let repo = Repo::new().await;
        repo.write("a.txt", "a");
        repo.write("b.txt", "b");
        repo.known(2).await;

        repo.git(&["add", "a.txt"]).await;
        assert_eq!(repo.snap().await, Some(1));
        repo.write("a.txt", "a, edited after staging");
        repo.snap().await;
        repo.git(&["commit", "-qm", "a"]).await;
        repo.snap().await;
        repo.git(&["reset", "-q", "HEAD~1"]).await;
        repo.snap().await;
    }

    #[tokio::test]
    async fn a_file_turned_folder_and_back() {
        let repo = Repo::new().await;
        repo.write("thing", "a file");
        repo.write("b.txt", "b");
        repo.known(2).await;

        fs::remove_file(repo.0.join("thing")).unwrap();
        repo.write("thing/inside.txt", "a folder");
        fs::remove_file(repo.0.join("keep.txt")).unwrap();
        repo.write("keep.txt/inside.txt", "where a tracked file was");
        repo.known(3).await;

        fs::remove_dir_all(repo.0.join("thing")).unwrap();
        repo.write("thing", "a file");
        fs::remove_dir_all(repo.0.join("keep.txt")).unwrap();
        repo.write("keep.txt", "back");
        repo.known(2).await;
    }

    #[tokio::test]
    async fn a_line_ending_rule_hashes_again() {
        let repo = Repo::new().await;
        repo.write("a.txt", "one\r\ntwo\r\n");
        repo.write("b.bin", "b");
        repo.known(2).await;

        repo.write(".gitattributes", "*.txt text\n");
        assert_eq!(repo.snap().await, Some(1));
        repo.known(3).await;
        fs::remove_file(repo.0.join(".gitattributes")).unwrap();
        repo.snap().await;
        repo.known(2).await;
        repo.git(&["config", "core.autocrlf", "input"]).await;
        assert_eq!(repo.snap().await, None, "a setting that decides content forgets the checkout");
    }

    /// A filter may answer differently for a file that never moved.
    #[tokio::test]
    async fn a_filtered_file_is_never_remembered() {
        let repo = Repo::new().await;
        repo.write(".gitattributes", "*.up filter=up\n");
        repo.write("a.up", "a");
        repo.git(&["config", "filter.up.clean", "tr a-z A-Z"]).await;
        repo.known(1).await;
    }

    #[tokio::test]
    async fn a_repo_inside_the_repo() {
        let repo = Repo::new().await;
        let inner = scratch_repo().await;
        fs::rename(&inner, repo.0.join("inner")).unwrap();
        repo.write("a.txt", "a");
        repo.known(1).await;

        fs::remove_dir_all(repo.0.join("inner/.git")).unwrap();
        assert_eq!(repo.snap().await, Some(1));
        repo.known(3).await;
    }

    #[tokio::test]
    async fn a_pruned_blob_is_hashed_again() {
        let repo = Repo::new().await;
        repo.write("a.txt", "only ever untracked");
        repo.known(1).await;

        // Asked of `snapshot` alone: the plain one `snap` takes first would
        // write the blob back.
        repo.git(&["prune", "--expire=now"]).await;
        let (tree, lesson) = snapshot(repo.at()).await.unwrap();
        assert!(lesson.unwrap().seeded.is_none());
        assert_eq!(repo.git(&["show", &format!("{tree}:a.txt")]).await, "only ever untracked");
    }

    #[tokio::test]
    async fn a_repo_never_staged_and_a_folder_below_the_root() {
        let repo = Repo::new().await;
        fs::remove_dir_all(repo.0.join(".git")).unwrap();
        repo.git(&["init", "-q"]).await;
        repo.write("sub/a.txt", "a");
        repo.known(3).await;

        let below = repo.0.join("sub");
        let (tree, lesson) = snapshot(below.to_str().unwrap()).await.unwrap();
        assert_eq!(lesson.unwrap().seeded.unwrap().files.len(), 3);
        assert_eq!(tree, snapshot(repo.at()).await.unwrap().0);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn modes_links_and_names_that_are_not_text() {
        use std::os::unix::{ffi::OsStrExt, fs::PermissionsExt};
        let repo = Repo::new().await;
        repo.write("run.sh", "run");
        repo.write("a.txt", "a");
        std::os::unix::fs::symlink("a.txt", repo.0.join("link")).unwrap();
        let odd = cfg!(target_os = "linux") as usize;
        if odd == 1 {
            fs::write(repo.0.join(std::ffi::OsStr::from_bytes(b"odd-\xff.txt")), "odd").unwrap();
        }
        repo.known(3 + odd).await;

        fs::set_permissions(repo.0.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::remove_file(repo.0.join("link")).unwrap();
        std::os::unix::fs::symlink("run.sh", repo.0.join("link")).unwrap();
        assert_eq!(repo.snap().await, Some(1 + odd));
    }

    /// Many at once over known files, some while the files move, and no index
    /// or lock of any of them left behind.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn snapshots_at_once_agree_and_leave_nothing() {
        let repo = Arc::new(Repo::new().await);
        for i in 0..200 {
            repo.write(&format!("d{}/{i}.txt", i % 7), &i.to_string());
        }
        repo.known(200).await;

        let all = |n: usize| {
            let tasks: Vec<_> = (0..n)
                .map(|_| {
                    let repo = repo.clone();
                    tokio::spawn(async move {
                        let (tree, lesson) = snapshot(repo.at()).await.expect("each one succeeds");
                        let lesson = lesson.unwrap();
                        let path = lesson.after.path().to_path_buf();
                        lesson.learn().await.unwrap();
                        (tree, path)
                    })
                })
                .collect();
            futures_util::future::join_all(tasks)
        };
        let done: Vec<_> = all(8).await.into_iter().map(Result::unwrap).collect();
        assert!(done.iter().all(|(tree, _)| *tree == done[0].0));

        let moving = all(8);
        for i in 0..200 {
            repo.write(&format!("d{}/{i}.txt", i % 7), &format!("moved {i}"));
        }
        let moved: Vec<_> = moving.await.into_iter().map(Result::unwrap).collect();
        repo.snap().await;
        repo.known(200).await;
        for (_, path) in done.iter().chain(&moved) {
            assert!(!path.exists() && !path.with_extension("lock").exists(), "{path:?} left behind");
        }
    }
}
