//! Open files, per session, in the order they were opened (`useOpenFiles.ts`).
//!
//! Shared because the tab row draws them, a split shows one and the Files view
//! reads them. Only the `files` part writes: ask it with an `Action`, or the
//! read, the watcher and the saved list are missed.

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};

/// What `read_file` answers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum FileBody {
    Text {
        #[serde(deserialize_with = "shared")]
        text: Arc<str>,
    },
    Image {
        #[serde(deserialize_with = "shared")]
        data_url: Arc<str>,
    },
    Video {
        path: String,
    },
    /// Paths are relative to the folder itself.
    Dir {
        entries: Vec<DirEntry>,
    },
}

fn shared<'de, D: Deserializer<'de>>(from: D) -> Result<Arc<str>, D::Error> {
    String::deserialize(from).map(Into::into)
}

/// One row of a listing. `path` is relative to the folder that was listed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub ignored: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum FileState {
    #[default]
    Loading,
    Error(String),
    Ready(FileBody),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenFile {
    /// Absolute, and qualified by its server where that is not this machine.
    pub path: String,
    /// The line a link named, from 1.
    pub line: Option<u32>,
    /// Moves every time the path is opened afresh, so the same link clicked
    /// twice goes back to its line.
    pub reveal: u32,
    pub state: FileState,
}

impl OpenFile {
    /// Whether its tab holds a folder's listing. Unknown until read.
    pub fn is_folder(&self) -> bool {
        matches!(self.state, FileState::Ready(FileBody::Dir { .. }))
    }

    pub fn text(&self) -> Option<&Arc<str>> {
        match &self.state {
            FileState::Ready(FileBody::Text { text }) => Some(text),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionFiles {
    pub open: Vec<OpenFile>,
    pub active: Option<String>,
}

impl SessionFiles {
    pub fn get(&self, path: &str) -> Option<&OpenFile> {
        self.open.iter().find(|f| f.path == path)
    }

    /// The file on screen.
    pub fn current(&self) -> Option<&OpenFile> {
        self.get(self.active.as_deref()?)
    }
}

static NONE: SessionFiles = SessionFiles {
    open: Vec::new(),
    active: None,
};

#[derive(Default)]
pub struct OpenFiles {
    by_session: HashMap<String, SessionFiles>,
    /// The newest read issued for a file in a session. A reply carrying an
    /// older number is dropped, so a slow read never lands over a newer one
    /// nor puts back a tab that was closed.
    issued: HashMap<(String, String), u64>,
}

impl OpenFiles {
    /// The tabs saved under `ade.openFiles`, none of them read yet.
    pub fn restore(saved: &Value) -> OpenFiles {
        let mut files = OpenFiles::default();
        for (sid, saved) in saved.as_object().into_iter().flatten() {
            let paths = saved["paths"].as_array().into_iter().flatten();
            let paths: Vec<&str> = paths.filter_map(Value::as_str).collect();
            let Some(first) = paths.first() else { continue };
            let active = saved["active"].as_str().filter(|a| paths.contains(a)).unwrap_or(first);
            let held = SessionFiles {
                active: Some(active.to_string()),
                open: paths.iter().map(|p| fresh(p, None)).collect(),
            };
            files.by_session.insert(sid.clone(), held);
        }
        files
    }

    /// What to save. A bot row's pick tab lives in memory, so its files do too.
    pub fn saved(&self) -> Value {
        let kept = self.by_session.iter();
        let kept = kept.filter(|(sid, held)| !sid.starts_with("pick:") && !held.open.is_empty());
        let rows = kept.map(|(sid, held)| {
            let paths: Vec<&str> = held.open.iter().map(|f| f.path.as_str()).collect();
            (sid.clone(), json!({ "paths": paths, "active": held.active }))
        });
        Value::Object(rows.collect::<Map<_, _>>())
    }

    /// One session's open files, and which one its viewer shows.
    pub fn of(&self, sid: &str) -> &SessionFiles {
        self.by_session.get(sid).unwrap_or(&NONE)
    }

    /// Opens `path`, or goes back to it at `line`. True where it still has to be read.
    pub fn open(&mut self, sid: &str, path: &str, line: Option<u32>) -> bool {
        let held = self.by_session.entry(sid.into()).or_default();
        held.active = Some(path.into());
        if let Some(file) = held.open.iter_mut().find(|f| f.path == path) {
            file.line = line;
            file.reveal += 1;
            return false;
        }
        held.open.push(fresh(path, line));
        true
    }

    /// Puts a closed file back without switching to it. True where it has to be read.
    pub fn reopen(&mut self, sid: &str, path: &str) -> bool {
        let held = self.by_session.entry(sid.into()).or_default();
        if held.get(path).is_some() {
            return false;
        }
        held.open.push(fresh(path, None));
        held.active.get_or_insert_with(|| path.into());
        true
    }

    /// Brings an open file forward.
    pub fn activate(&mut self, sid: &str, path: &str) {
        if let Some(held) = self.by_session.get_mut(sid) {
            held.active = Some(path.into());
        }
    }

    /// Closes a tab. The active one hands over to its left-hand neighbour, or
    /// the right-hand one at the start. False where it was not open.
    pub fn close(&mut self, sid: &str, path: &str) -> bool {
        let Some(held) = self.by_session.get_mut(sid) else {
            return false;
        };
        let Some(at) = held.open.iter().position(|f| f.path == path) else {
            return false;
        };
        held.open.remove(at);
        if held.active.as_deref() == Some(path) {
            held.active = held.open.get(at.saturating_sub(1)).map(|f| f.path.clone());
        }
        self.issue(sid, path);
        true
    }

    /// Drops what a deleted session held, text and all.
    pub fn forget(&mut self, sid: &str) -> bool {
        self.issued.retain(|(held, _), _| held != sid);
        self.by_session.remove(sid).is_some()
    }

    /// [`OpenFiles::forget`] for every key under `prefix`: a closed pick tab's.
    pub fn forget_under(&mut self, prefix: &str) {
        self.issued.retain(|(held, _), _| !held.starts_with(prefix));
        self.by_session.retain(|held, _| !held.starts_with(prefix));
    }

    /// Numbers a read about to go out. Its reply lands only under this number.
    pub fn issue(&mut self, sid: &str, path: &str) -> u64 {
        let seq = self.issued.entry((sid.into(), path.into())).or_default();
        *seq += 1;
        *seq
    }

    /// Whether `path` has been read, or is being read, since launch.
    pub fn issued(&self, sid: &str, path: &str) -> bool {
        self.issued.contains_key(&(sid.into(), path.into()))
    }

    /// Lands a read. False where it is stale or its tab has gone.
    pub fn land(&mut self, sid: &str, path: &str, seq: u64, state: FileState) -> bool {
        if self.issued.get(&(sid.into(), path.into())) != Some(&seq) {
            return false;
        }
        let held = self.by_session.get_mut(sid);
        let Some(file) = held.and_then(|h| h.open.iter_mut().find(|f| f.path == path)) else {
            return false;
        };
        // The same text keeps its allocation, which is what the viewer keys its colours on.
        if file.state != state {
            file.state = state;
        }
        true
    }
}

fn fresh(path: &str, line: Option<u32>) -> OpenFile {
    OpenFile {
        path: path.into(),
        line,
        ..OpenFile::default()
    }
}

/// A path's last segment, whatever slashes it ends in.
pub fn basename(path: &str) -> &str {
    match path.trim_end_matches('/').rsplit('/').next() {
        Some(name) if !name.is_empty() => name,
        _ => path,
    }
}

/// What each open tab is called: its name, and its folder's where two share one.
pub fn tab_labels<'a>(paths: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let paths: Vec<&str> = paths.into_iter().collect();
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for path in &paths {
        *counts.entry(basename(path)).or_default() += 1;
    }
    let label = |path: &&str| {
        let name = basename(path);
        let parent = path.rsplit_once('/').map_or("", |(dir, _)| basename(dir));
        if counts[name] < 2 || parent.is_empty() {
            name.to_string()
        } else {
            format!("{name} — {parent}")
        }
    };
    paths.iter().map(label).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths<'a>(files: &'a OpenFiles, sid: &str) -> Vec<&'a str> {
        files.of(sid).open.iter().map(|f| f.path.as_str()).collect()
    }

    fn text(s: &str) -> FileState {
        FileState::Ready(FileBody::Text { text: s.into() })
    }

    fn three() -> OpenFiles {
        let mut files = OpenFiles::default();
        for path in ["/a", "/b", "/c"] {
            assert!(files.open("s", path, None));
        }
        files
    }

    #[test]
    fn a_session_has_its_own_files() {
        let mut files = OpenFiles::default();
        files.open("a", "/x", None);
        files.open("b", "/x", None);
        files.open("b", "/y", None);
        files.close("b", "/x");
        assert_eq!(paths(&files, "a"), ["/x"]);
        assert_eq!(paths(&files, "b"), ["/y"]);
        assert!(paths(&files, "nobody").is_empty());
    }

    #[test]
    fn opening_an_open_file_reveals_it_again_and_reads_nothing() {
        let mut files = three();
        assert!(!files.open("s", "/a", Some(4)));
        let it = files.of("s").current().unwrap();
        assert_eq!((it.path.as_str(), it.line, it.reveal), ("/a", Some(4), 1));
        assert_eq!(paths(&files, "s"), ["/a", "/b", "/c"]);
        // Asked again with no line, the mark goes.
        files.open("s", "/a", None);
        assert_eq!(files.of("s").current().unwrap().line, None);
    }

    #[test]
    fn closing_the_active_file_picks_the_left_one_else_the_right() {
        let mut files = three();
        files.activate("s", "/b");
        files.close("s", "/b");
        assert_eq!(files.of("s").active.as_deref(), Some("/a"));
        files.close("s", "/a");
        assert_eq!(files.of("s").active.as_deref(), Some("/c"));
        files.close("s", "/c");
        assert_eq!(files.of("s").active, None);
        assert!(!files.close("s", "/c"));
    }

    #[test]
    fn closing_another_file_leaves_the_active_one() {
        let mut files = three();
        files.close("s", "/a");
        assert_eq!(files.of("s").active.as_deref(), Some("/c"));
    }

    #[test]
    fn reopening_does_not_switch() {
        let mut files = three();
        files.close("s", "/a");
        assert!(files.reopen("s", "/a"));
        assert!(!files.reopen("s", "/a"));
        assert_eq!(files.of("s").active.as_deref(), Some("/c"));
        // With nothing open there is nothing to leave alone.
        assert!(files.reopen("t", "/a"));
        assert_eq!(files.of("t").active.as_deref(), Some("/a"));
    }

    #[test]
    fn only_the_newest_read_lands_and_never_on_a_closed_tab() {
        let mut files = three();
        let old = files.issue("s", "/a");
        let new = files.issue("s", "/a");
        assert!(files.land("s", "/a", new, text("new")));
        assert!(!files.land("s", "/a", old, text("old")));
        assert_eq!(&**files.of("s").get("/a").unwrap().text().unwrap(), "new");

        let out = files.issue("s", "/b");
        files.close("s", "/b");
        files.reopen("s", "/b");
        assert!(!files.land("s", "/b", out, text("late")));
    }

    #[test]
    fn a_read_that_says_the_same_keeps_the_text_it_had() {
        let mut files = three();
        let seq = files.issue("s", "/a");
        files.land("s", "/a", seq, text("same"));
        let was = files.of("s").get("/a").unwrap().text().unwrap().clone();
        let seq = files.issue("s", "/a");
        files.land("s", "/a", seq, text("same"));
        assert!(Arc::ptr_eq(&was, files.of("s").get("/a").unwrap().text().unwrap()));
    }

    #[test]
    fn tabs_come_back_unread_and_picks_do_not() {
        let mut files = three();
        files.activate("s", "/b");
        files.open("pick:1:s", "/z", None);
        let back = OpenFiles::restore(&files.saved());
        assert_eq!(paths(&back, "s"), ["/a", "/b", "/c"]);
        assert_eq!(back.of("s").active.as_deref(), Some("/b"));
        assert_eq!(back.of("s").open[0].state, FileState::Loading);
        assert!(!back.issued("s", "/a"));
        assert!(paths(&back, "pick:1:s").is_empty());
    }

    #[test]
    fn a_saved_list_that_makes_no_sense_costs_itself_alone() {
        let saved = json!({
            "a": { "paths": ["/x", "/y"], "active": "/gone" },
            "b": { "paths": [], "active": null },
            "c": { "paths": "no" },
            "d": 3,
        });
        let back = OpenFiles::restore(&saved);
        assert_eq!(back.of("a").active.as_deref(), Some("/x"));
        assert_eq!(back.by_session.len(), 1);
    }

    #[test]
    fn forgetting_drops_reads_in_flight() {
        let mut files = three();
        let seq = files.issue("s", "/a");
        assert!(files.forget("s"));
        assert!(!files.forget("s"));
        files.open("s", "/a", None);
        assert!(!files.land("s", "/a", seq, text("late")));
        files.open("pick:1:s", "/z", None);
        files.forget_under("pick:1:");
        assert!(paths(&files, "pick:1:s").is_empty());
    }

    #[test]
    fn every_body_reads_off_the_wire() {
        let read = |v: Value| serde_json::from_value::<FileBody>(v).unwrap();
        assert_eq!(
            read(json!({ "kind": "text", "text": "hi" })),
            FileBody::Text { text: "hi".into() }
        );
        assert!(matches!(
            read(json!({ "kind": "image", "dataUrl": "data:image/png;base64," })),
            FileBody::Image { .. }
        ));
        assert!(matches!(
            read(json!({ "kind": "video", "path": "/v.mp4" })),
            FileBody::Video { .. }
        ));
        let FileBody::Dir { entries } = read(json!({
            "kind": "dir",
            "entries": [{ "name": "src", "path": "src", "isDir": true, "ignored": false }],
        })) else {
            panic!("a folder")
        };
        assert!(entries[0].is_dir);
    }

    // `tabLabels` in fileTree.test.ts.

    #[test]
    fn labels_use_the_basename_where_nothing_collides() {
        assert_eq!(tab_labels(["/a/one.ts", "/b/two.ts"]), ["one.ts", "two.ts"]);
    }

    #[test]
    fn labels_append_the_parent_to_every_side_of_a_collision() {
        assert_eq!(
            tab_labels(["/repo/changes/index.ts", "/repo/files/index.ts"]),
            ["index.ts — changes", "index.ts — files"]
        );
    }

    #[test]
    fn labels_leave_a_collided_name_alone_with_no_parent_to_name() {
        assert_eq!(
            tab_labels(["/index.ts", "/repo/index.ts"]),
            ["index.ts", "index.ts — repo"]
        );
    }
}
