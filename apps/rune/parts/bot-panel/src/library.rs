//! A bot's Library as one list (`lib/library.ts`): the files in its `docs/`
//! and whatever it filed itself.

use std::cmp::Reverse;
use std::collections::HashMap;

use serde::Deserialize;
use ui_base::store::time::millis;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Library {
    pub docs: Vec<Doc>,
    pub items: Vec<Item>,
    pub pinned: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Doc {
    pub path: String,
    /// Under `docs/`, `/`-separated.
    pub rel: String,
    #[serde(default)]
    pub title: Option<String>,
    pub modified: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub kind: String,
    pub target: String,
    #[serde(default)]
    pub title: Option<String>,
    pub added: String,
}

/// What a row draws its icon for. `File` is anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Doc,
    Text,
    Image,
    Video,
    Link,
    File,
}

/// What the filter splits by, in its menu's order. Text files go with docs: to
/// a reader both are something to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Docs,
    Links,
    Images,
    Videos,
    Files,
}

impl Group {
    pub const ALL: [Group; 5] = [Self::Docs, Self::Links, Self::Images, Self::Videos, Self::Files];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Docs => "Docs",
            Self::Links => "Links",
            Self::Images => "Images",
            Self::Videos => "Videos",
            Self::Files => "Files",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// `doc:<rel>` or `item:<id>`, which is also what a pin names.
    pub key: String,
    pub kind: Kind,
    pub name: String,
    /// A doc's folder under `docs/`, a link's address, a filed file's folder.
    pub location: Option<String>,
    pub at: String,
    pub pinned: bool,
    /// The address for a link, the absolute path for anything else.
    pub target: String,
    /// Filed by the bot, so it can be taken out again. A file in `docs/` is the bot's to delete.
    pub filed: bool,
}

impl Kind {
    pub fn of_path(path: &str) -> Kind {
        match extension(path).as_str() {
            "md" | "markdown" | "mdx" | "pdf" | "doc" | "docx" | "rtf" | "odt" | "pages" => Kind::Doc,
            "txt" | "log" | "csv" | "tsv" => Kind::Text,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "avif" | "heic" | "bmp" | "ico" => Kind::Image,
            "mp4" | "mov" | "webm" | "mkv" | "m4v" | "avi" | "m4a" => Kind::Video,
            _ => Kind::File,
        }
    }

    pub const fn group(self) -> Group {
        match self {
            Kind::Doc | Kind::Text => Group::Docs,
            Kind::Link => Group::Links,
            Kind::Image => Group::Images,
            Kind::Video => Group::Videos,
            Kind::File => Group::Files,
        }
    }
}

fn extension(path: &str) -> String {
    path.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

pub fn is_markdown(path: &str) -> bool {
    matches!(extension(path).as_str(), "md" | "markdown" | "mdx")
}

/// A link's host and path, without the scheme or a lone trailing slash.
pub fn link_label(url: &str) -> &str {
    let bare = ["https://", "http://"]
        .iter()
        .find_map(|s| {
            url.get(..s.len())
                .filter(|u| u.eq_ignore_ascii_case(s))
                .map(|_| &url[s.len()..])
        })
        .unwrap_or(url);
    match bare.strip_suffix('/') {
        Some(cut) if !cut.is_empty() && !cut.ends_with('/') => cut,
        _ => bare,
    }
}

fn split(path: &str) -> (&str, &str) {
    match path.rfind(['/', '\\']) {
        Some(at) => (&path[..at], &path[at + 1..]),
        None => ("", path),
    }
}

/// The extension goes, as Attachments drops it: the icon already says it.
fn bare(file: &str) -> &str {
    match file.rsplit_once('.') {
        Some((name, end)) if !name.is_empty() && !end.is_empty() => name,
        _ => file,
    }
}

/// Every doc and filed item as one list: pinned first in the order they were
/// pinned, then the rest newest first.
pub fn entries(library: &Library) -> Vec<Entry> {
    let order: HashMap<&str, usize> = library
        .pinned
        .iter()
        .enumerate()
        .map(|(i, k)| (k.as_str(), i))
        .collect();
    let title = |t: &Option<String>| t.clone().filter(|t| !t.is_empty());
    let docs = library.docs.iter().map(|doc| {
        let key = format!("doc:{}", doc.rel);
        let (dir, file) = doc
            .rel
            .rsplit_once('/')
            .map_or((None, &*doc.rel), |(d, f)| (Some(d), f));
        Entry {
            kind: Kind::of_path(&doc.rel),
            name: title(&doc.title).unwrap_or_else(|| bare(file).into()),
            location: dir.map(Into::into),
            at: doc.modified.clone(),
            pinned: order.contains_key(&*key),
            target: doc.path.clone(),
            filed: false,
            key,
        }
    });
    let items = library.items.iter().map(|item| {
        let key = format!("item:{}", item.id);
        let link = item.kind == "link";
        let (dir, file) = split(&item.target);
        let label = link_label(&item.target);
        Entry {
            kind: if link { Kind::Link } else { Kind::of_path(&item.target) },
            name: title(&item.title).unwrap_or_else(|| if link { label } else { bare(file) }.into()),
            location: if link {
                Some(label.into())
            } else {
                Some(dir.into()).filter(|d: &String| !d.is_empty())
            },
            at: item.added.clone(),
            pinned: order.contains_key(&*key),
            target: item.target.clone(),
            filed: true,
            key,
        }
    });
    let mut all: Vec<Entry> = docs.chain(items).collect();
    all.sort_by_cached_key(|e| match order.get(&*e.key) {
        Some(at) => (0, *at, Reverse(0)),
        None => (1, 0, Reverse(millis(&e.at))),
    });
    all
}

/// The groups `entries` holds, in the filter's order.
pub fn groups_in(entries: &[Entry]) -> Vec<Group> {
    let held = |g: &Group| entries.iter().any(|e| e.kind.group() == *g);
    Group::ALL.into_iter().filter(held).collect()
}

/// `entries` under a filter (`None` for all) and a search, every word of which
/// must appear in the name or the location.
pub fn narrow(entries: Vec<Entry>, filter: Option<Group>, query: &str) -> Vec<Entry> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let keeps = |e: &Entry| {
        let hay = format!("{} {}", e.name, e.location.as_deref().unwrap_or_default()).to_lowercase();
        filter.is_none_or(|f| e.kind.group() == f) && words.iter().all(|w| hay.contains(w))
    };
    entries.into_iter().filter(keeps).collect()
}

#[cfg(test)]
mod tests {
    use ui_base::json;

    use super::*;

    fn library(pinned: &[&str]) -> Library {
        serde_json::from_value(json!({
            "docs": [
                { "path": "/b/docs/marketing/weekly-review.md", "rel": "marketing/weekly-review.md", "modified": "2026-11-30T10:00:00Z" },
                { "path": "/b/docs/plan.md", "rel": "plan.md", "title": "December plan", "modified": "2026-11-28T10:00:00Z" },
            ],
            "items": [
                { "id": "l1", "kind": "link", "target": "http://100.66.247.24:4401/", "added": "2026-11-29T10:00:00Z" },
                { "id": "l2", "kind": "link", "target": "https://example.com/dash", "title": "Dashboard", "added": "2026-11-27T10:00:00Z" },
                { "id": "f1", "kind": "file", "target": "/home/u/shots/chart.png", "added": "2026-11-26T10:00:00Z" },
            ],
            "pinned": pinned,
        }))
        .expect("a library")
    }

    fn listed() -> Vec<Entry> {
        entries(&library(&["item:l2", "doc:plan.md"]))
    }

    fn keys(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| &*e.key).collect()
    }

    #[test]
    fn puts_pins_first_in_pin_order_then_the_rest_newest_first() {
        assert_eq!(
            keys(&listed()),
            [
                "item:l2",
                "doc:plan.md",
                "doc:marketing/weekly-review.md",
                "item:l1",
                "item:f1"
            ]
        );
    }

    #[test]
    fn names_each_by_title_else_its_file_or_address_with_where_it_lives_below() {
        let all = listed();
        let read = |key| {
            let e = all.iter().find(|e| e.key == key).expect(key);
            (&*e.name, e.location.as_deref())
        };
        assert_eq!(
            read("doc:marketing/weekly-review.md"),
            ("weekly-review", Some("marketing"))
        );
        assert_eq!(read("doc:plan.md"), ("December plan", None));
        assert_eq!(read("item:l1"), ("100.66.247.24:4401", Some("100.66.247.24:4401")));
        assert_eq!(read("item:l2"), ("Dashboard", Some("example.com/dash")));
        assert_eq!(read("item:f1"), ("chart", Some("/home/u/shots")));
    }

    #[test]
    fn marks_only_filed_items_as_removable() {
        let filed: Vec<_> = listed().into_iter().filter(|e| e.filed).collect();
        assert_eq!(keys(&filed), ["item:l2", "item:l1", "item:f1"]);
    }

    #[test]
    fn ignores_a_pin_whose_item_is_gone() {
        assert_eq!(entries(&library(&["doc:gone.md"])).len(), 5);
    }

    #[test]
    fn filters_by_group_keeping_pins_on_top() {
        let of = |g| narrow(listed(), Some(g), "");
        assert_eq!(
            keys(&of(Group::Docs)),
            ["doc:plan.md", "doc:marketing/weekly-review.md"]
        );
        assert_eq!(keys(&of(Group::Images)), ["item:f1"]);
    }

    #[test]
    fn searches_the_name_and_the_second_line_every_word() {
        assert_eq!(
            keys(&narrow(listed(), None, "marketing")),
            ["doc:marketing/weekly-review.md"]
        );
        assert_eq!(keys(&narrow(listed(), None, "example dash")), ["item:l2"]);
        assert!(narrow(listed(), Some(Group::Links), "plan").is_empty());
    }

    #[test]
    fn names_the_groups_present_in_filter_order() {
        assert_eq!(groups_in(&listed()), [Group::Docs, Group::Links, Group::Images]);
    }

    #[test]
    fn reads_a_kind_off_the_extension() {
        let kinds = ["a.md", "a.PDF", "a.txt", "a.jpeg", "a.webm", "a.zip"].map(Kind::of_path);
        assert_eq!(
            kinds,
            [Kind::Doc, Kind::Doc, Kind::Text, Kind::Image, Kind::Video, Kind::File]
        );
    }

    #[test]
    fn drops_the_scheme_and_a_lone_trailing_slash() {
        assert_eq!(link_label("https://a.dev/x/"), "a.dev/x");
        assert_eq!(link_label("http://h:1/"), "h:1");
    }
}
