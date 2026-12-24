//! The session's directory as a tree, one `list_dir` per open folder
//! (`FileTree.tsx`, `lib/fileTree.ts`).

use std::collections::{HashMap, HashSet};

use rune::{Color, El, GrowthSpec, Icon, Key, KeyEvent, ScrollSpec, Tx, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::store::files::DirEntry;
use ui_base::{App, fade, json, type_};

use crate::{View, open_relative, view, view_mut};

/// Every row is indented by its depth, at the width of one chevron.
const INDENT: f32 = 12.0;
/// The root listing's key: a folder's own path is relative to the session's.
pub const ROOT: &str = "";

/// One drawn row: an entry and how deep it sits.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeRow {
    pub entry: DirEntry,
    pub depth: usize,
}

/// The open part of the tree as a flat list, in drawn order. A folder whose
/// listing has not landed draws its own row and nothing under it.
pub fn flatten_tree(listings: &HashMap<String, Vec<DirEntry>>, expanded: &HashSet<String>) -> Vec<TreeRow> {
    fn walk(
        dir: &str,
        depth: usize,
        listings: &HashMap<String, Vec<DirEntry>>,
        expanded: &HashSet<String>,
        rows: &mut Vec<TreeRow>,
    ) {
        for entry in listings.get(dir).into_iter().flatten() {
            rows.push(TreeRow {
                entry: entry.clone(),
                depth,
            });
            if entry.is_dir && expanded.contains(&entry.path) {
                walk(&entry.path, depth + 1, listings, expanded, rows);
            }
        }
    }
    let mut rows = Vec::new();
    walk(ROOT, 0, listings, expanded, &mut rows);
    rows
}

/// Every folder that has to be open for `path` to be on screen, outermost first.
pub fn expand_to(path: &str) -> Vec<String> {
    let mut parts: Vec<&str> = path.split('/').collect();
    parts.pop();
    parts.retain(|p| !p.is_empty());
    (1..=parts.len()).map(|n| parts[..n].join("/")).collect()
}

/// Reads one folder. One that will not read keeps the list it had.
pub fn list(app: &mut App, key: &str, dir: &str) {
    let Some(cwd) = view(app, key).map(|v| v.cwd.clone()) else {
        return;
    };
    let args = json!({ "cwd": cwd, "dir": dir });
    let (key, dir) = (key.to_string(), dir.to_string());
    app.call("list_dir", args, move |app, reply, _| {
        let entries = reply.ok().and_then(|e| serde_json::from_value(e).ok());
        let Some(view) = view_mut(app, &key).filter(|v| v.cwd == cwd) else {
            return;
        };
        if let Some(entries) = entries {
            view.listings.insert(dir, entries);
            view.reflow();
        }
    });
}

/// The root and every open folder, again, while there is a list to draw them.
pub fn relist(app: &mut App, key: &str) {
    if !crate::list::shown(app) {
        return;
    }
    let Some(open) = view(app, key).map(|v| v.expanded.iter().cloned().collect::<Vec<_>>()) else {
        return;
    };
    list(app, key, ROOT);
    open.iter().for_each(|dir| list(app, key, dir));
}

fn toggle(app: &mut App, key: &str, dir: &str) {
    let Some(view) = view_mut(app, key) else { return };
    let shut = !view.expanded.remove(dir);
    if shut {
        view.expanded.insert(dir.into());
    }
    view.reflow();
    // Kept until the next relist, so only a first opening costs a read.
    if shut && !view.listings.contains_key(dir) {
        list(app, key, dir);
    }
}

/// Starts the tree over, as a list brought back does.
pub fn restart(app: &mut App, key: &str, tx: &mut Tx) {
    let Some(view) = view_mut(app, key) else { return };
    view.listings.clear();
    view.expanded.clear();
    (view.cursor, view.revealed) = (None, None);
    view.tree_at = Default::default();
    view.reflow();
    relist(app, key);
    reveal(app, key, tx);
}

/// Opens the tree down to the file on screen, once per opening of it.
pub fn reveal(app: &mut App, key: &str, tx: &mut Tx) {
    if !crate::list::shown(app) {
        return;
    }
    let Some(file) = app.store.files.of(key).current() else {
        return;
    };
    let (path, count) = (file.path.clone(), file.reveal);
    let Some(view) = view_mut(app, key) else { return };
    let Some(selected) = relative(&view.cwd, &path).map(String::from) else {
        return;
    };
    let asked = Some((selected.clone(), count));
    if view.revealed == asked {
        return;
    }
    view.revealed = asked;
    let dirs = expand_to(&selected);
    let missing: Vec<String> = dirs
        .iter()
        .filter(|d| !view.listings.contains_key(*d))
        .cloned()
        .collect();
    view.expanded.extend(dirs);
    view.cursor = Some(selected);
    view.reflow();
    missing.iter().for_each(|dir| list(app, key, dir));
    // Only under the reader's own hands: a link must not move the list.
    if view_mut(app, key).is_some_and(|v| v.tree_focused) {
        show_cursor(app, key, tx);
    }
}

/// Scrolls the least that has the cursor's row on screen.
fn show_cursor(app: &App, key: &str, tx: &mut Tx) {
    if let Some(at) = view(app, key).and_then(View::at) {
        tx.scroll_into_view_in(tree_key(key), row_key(at));
    }
}

/// `path` as the tree names it, or `None` for a file from outside it.
pub fn relative<'a>(cwd: &str, path: &'a str) -> Option<&'a str> {
    path.strip_prefix(cwd)?.strip_prefix('/')
}

fn activate(app: &mut App, key: &str, entry: &DirEntry, tx: &mut Tx) {
    if let Some(view) = view_mut(app, key) {
        view.cursor = Some(entry.path.clone());
    }
    if entry.is_dir {
        toggle(app, key, &entry.path);
    } else {
        open_relative(app, key, &entry.path, tx);
    }
}

/// Moves the cursor to row `to`, and the list with it.
fn put(app: &mut App, key: &str, to: usize, tx: &mut Tx) {
    let Some(view) = view_mut(app, key) else { return };
    let Some(row) = view.rows.get(to) else { return };
    view.cursor = Some(row.entry.path.clone());
    view.by_keys = true;
    show_cursor(app, key, tx);
}

pub fn pressed(app: &mut App, key: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    // React reads the arrows whatever is held with them, so ⌘⇧→ both steps the
    // files and moves in here: done, and left for the part's own keys.
    let chord = event.mods.cmd || event.mods.alt;
    if chord && !matches!(event.key, Key::Up | Key::Down | Key::Left | Key::Right) {
        return false;
    }
    let Some(view) = view(app, key) else { return false };
    let at = view.at();
    let row = at.and_then(|i| view.rows.get(i));
    let open = row.is_some_and(|r| r.entry.is_dir && view.expanded.contains(&r.entry.path));
    let last = view.rows.len().saturating_sub(1);
    let down = at.map_or(0, |i| (i + 1).min(last));
    match (&event.key, row) {
        (Key::Down, _) => put(app, key, down, tx),
        (Key::Up, _) => put(app, key, at.unwrap_or(0).saturating_sub(1), tx),
        (Key::Right, Some(row)) if row.entry.is_dir && !open => {
            let dir = row.entry.path.clone();
            toggle(app, key, &dir);
        }
        // Into the folder already open. A file has nothing to open, so it
        // goes where → would lead from one: the row below.
        (Key::Right, Some(_)) => put(app, key, down, tx),
        (Key::Left, Some(row)) if open => {
            let dir = row.entry.path.clone();
            toggle(app, key, &dir);
        }
        (Key::Left, Some(row)) => {
            let above = &view.rows[..at.unwrap_or(0)];
            if let Some(parent) = above.iter().rposition(|r| r.depth < row.depth) {
                put(app, key, parent, tx);
            }
        }
        (Key::Enter, Some(row)) => {
            let entry = row.entry.clone();
            activate(app, key, &entry, tx);
        }
        (Key::Text(t), Some(row)) if t == " " => {
            let entry = row.entry.clone();
            activate(app, key, &entry, tx);
        }
        _ => return false,
    }
    !chord
}

#[cfg(test)]
pub fn press(app: &mut App, key: &str, pressed_key: Key, tx: &mut Tx) -> bool {
    pressed(
        app,
        key,
        &KeyEvent {
            key: pressed_key,
            mods: Default::default(),
        },
        tx,
    )
}

#[cfg(test)]
pub fn press_row(app: &mut App, key: &str, i: usize, tx: &mut Tx) {
    let entry = view(app, key).unwrap().rows[i].entry.clone();
    activate(app, key, &entry, tx);
}

/// Arriving in the tree puts the cursor on a row, or Enter would do nothing.
fn focused(app: &mut App, key: &str, on: bool, tx: &mut Tx) {
    let Some(view) = view_mut(app, key) else { return };
    view.tree_focused = on;
    if !on {
        return;
    }
    view.by_keys = tx.focus_visible();
    if view.cursor.is_none() {
        view.cursor = view.rows.first().map(|r| r.entry.path.clone());
    }
    show_cursor(app, key, tx);
}

pub fn tree_key(key: &str) -> String {
    format!("tree:{key}")
}

fn row_key(i: usize) -> String {
    format!("row-{i}")
}

/// The tree, kept but hidden while the filter's own list is up.
pub fn tree(app: &App, key: &str, view: &View, hidden: bool) -> El {
    let look = app.look();
    if view.rows.is_empty() {
        let note = if view.listings.contains_key(ROOT) {
            "This directory is empty."
        } else {
            "Reading the directory…"
        };
        return note_line(app, note).hidden(hidden);
    }
    let (owner, build) = (key.to_string(), key.to_string());
    let rows = col()
        .key("rows")
        .w_full()
        .py(4.0)
        .growth(GrowthSpec::default())
        .virtual_rows(
            view.rows.len(),
            type_::UI.line_height + 8.0,
            |_: &App, i| row_key(i).into(),
            move |app: &App, i| tree_row(app, &build, i),
        );
    let list = col()
        .key(tree_key(key))
        .role("tree")
        .label("Files")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .hidden(hidden)
        .scroll(ScrollSpec::default())
        .focusable(true)
        .no_focus_ring()
        .on_key({
            let key = owner.clone();
            move |app: &mut App, event, tx| pressed(app, &key, event, tx)
        })
        .on_focus_within_change(move |app: &mut App, on, tx| focused(app, &owner, on, tx))
        .child(rows);
    let list = view.tree_at.follow(list);
    let list = match view.at() {
        Some(at) => list.active_descendant(row_key(at)),
        None => list,
    };
    list.color(look.var("--sidebar-foreground"))
}

/// The one quiet line a list draws in place of rows.
pub fn note_line(app: &App, note: &str) -> El {
    text(note)
        .font(type_::UI)
        .color(app.look().c.muted_foreground)
        .wrap()
        .px(12.0)
        .py(24.0)
}

fn tree_row(app: &App, key: &str, i: usize) -> El {
    let look = app.look();
    let Some((view, TreeRow { entry, depth })) = view(app, key).and_then(|v| Some((v, v.rows.get(i)?))) else {
        return row();
    };
    let current = app.store.files.of(key).active.as_deref();
    let selected = current.and_then(|p| relative(&view.cwd, p)) == Some(entry.path.as_str());
    let cursor = view.cursor.as_deref() == Some(entry.path.as_str());
    let open = view.expanded.contains(&entry.path);
    let accent = look.var("--sidebar-accent");
    let ink = if entry.ignored {
        look.c.muted_foreground
    } else {
        look.var("--sidebar-foreground")
    };
    let glyph = if entry.is_dir {
        let chevron = if open {
            &lucide::CHEVRON_DOWN
        } else {
            &lucide::CHEVRON_RIGHT
        };
        thin(chevron, look.c.muted_foreground)
    } else {
        file_icon(app, &entry.path, false)
    };
    let e = row()
        .role("treeitem")
        .label(entry.name.clone())
        .level(*depth as u32 + 1)
        .a11y_selected(selected)
        .w_full()
        .items_center()
        .gap(6.0)
        .py(4.0)
        .pr(8.0)
        .pl(8.0 + *depth as f32 * INDENT)
        .help(entry.path.clone())
        .help_delay(NATIVE_TITLE)
        .child(glyph)
        .child(
            text(entry.name.clone())
                .font(type_::UI)
                .color(ink)
                .truncate()
                .min_w(0.0),
        );
    let e = if selected {
        e.fill(accent)
    } else {
        e.hover_fill(fade(accent, 0.5))
    };
    let e = if cursor && !selected {
        e.border(1.0, look.c.border)
    } else {
        e
    };
    // React moves real focus onto the row, and the browser rings it.
    let e = if cursor && view.tree_focused && view.by_keys {
        e.outline(2.0, -1.0, fade(look.c.ring, 0.5))
    } else {
        e
    };
    let e = if entry.is_dir { e.expanded(open) } else { e };
    let (key, entry) = (key.to_string(), entry.clone());
    e.tab_index(-1).on_press(move |app: &mut App, tx: &mut Tx| {
        if let Some(view) = view_mut(app, &key) {
            view.by_keys = false;
        }
        tx.focus(tree_key(&key), false);
        activate(app, &key, &entry, tx);
    })
}

/// How long a browser waits before it shows a `title`.
pub const NATIVE_TITLE: f64 = 0.8;

/// A 14px glyph at the 1.5 stroke this view draws every one of its own at.
pub fn thin(glyph: &'static Icon, ink: Color) -> El {
    icon(glyph, 14.0).icon_stroke_scale(0.75).color(ink)
}

/// `FileIcon.tsx`'s 16px. The file-type set is the `icons` part's, so one
/// glyph stands for every file until it lands.
pub fn file_icon(app: &App, _path: &str, dir: bool) -> El {
    let glyph = if dir { &lucide::FOLDER } else { &lucide::FILE };
    icon(glyph, 16.0)
        .icon_stroke_scale(0.75)
        .color(app.look().c.muted_foreground)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(path: &str) -> DirEntry {
        DirEntry {
            name: path.rsplit('/').next().unwrap().into(),
            path: path.into(),
            is_dir: true,
            ignored: false,
        }
    }

    fn file(path: &str) -> DirEntry {
        DirEntry {
            is_dir: false,
            ..dir(path)
        }
    }

    fn rows(expanded: &[&str]) -> Vec<TreeRow> {
        let listings = HashMap::from([
            ("".into(), vec![dir("src"), dir("src-tauri"), file("README.md")]),
            ("src".into(), vec![dir("src/lib"), file("src/App.tsx")]),
            ("src/lib".into(), vec![file("src/lib/diff.ts")]),
        ]);
        flatten_tree(&listings, &expanded.iter().map(|d| d.to_string()).collect())
    }

    #[test]
    fn draws_only_what_is_expanded_in_order_with_the_depth_of_each_row() {
        let rows = rows(&["src"]);
        let rows: Vec<_> = rows.iter().map(|r| (r.entry.path.as_str(), r.depth)).collect();
        assert_eq!(
            rows,
            [
                ("src", 0),
                ("src/lib", 1),
                ("src/App.tsx", 1),
                ("src-tauri", 0),
                ("README.md", 0)
            ]
        );
    }

    #[test]
    fn nests_as_deep_as_the_expanded_set_goes() {
        let rows = rows(&["src", "src/lib"]);
        let deep = rows.iter().find(|r| r.entry.path == "src/lib/diff.ts");
        assert_eq!(deep.map(|r| r.depth), Some(2));
    }

    #[test]
    fn draws_an_expanded_directory_whose_listing_has_not_arrived() {
        let rows = rows(&["src-tauri"]);
        let rows: Vec<_> = rows.iter().map(|r| r.entry.path.as_str()).collect();
        assert_eq!(rows, ["src", "src-tauri", "README.md"]);
    }

    #[test]
    fn expand_to_names_every_directory_above_a_file_outermost_first() {
        assert_eq!(expand_to("src/lib/diff.ts"), ["src", "src/lib"]);
    }

    #[test]
    fn expand_to_wants_nothing_open_for_a_file_at_the_root() {
        assert!(expand_to("README.md").is_empty());
    }

    #[test]
    fn a_file_outside_the_directory_is_not_in_the_tree() {
        assert_eq!(relative("/repo", "/repo/src/a.ts"), Some("src/a.ts"));
        assert_eq!(relative("/repo", "/repository/a.ts"), None);
        assert_eq!(relative("/repo", "/tmp/a.ts"), None);
    }
}
