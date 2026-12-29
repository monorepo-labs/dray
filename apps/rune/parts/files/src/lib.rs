//! The Files view: the session's directory as a tree, a filter over it, and
//! the file that is open beside them (`FilesView.tsx`, `useOpenFiles.ts`).
//!
//! The open files are the store's, since the tab row and splits draw them too.
//! They change here alone, asked for with an [`Action`]. The editor behind a
//! markdown file is `docs`', at [`Place::FileDoc`].

mod list;
mod resize;
mod tree;
mod viewer;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use rune::{El, KeyEvent, ScrollPos, TextEdit, Tx, col, row};
use serde_json::Value;
use ui_base::servers::{SERVER_CONNECTED, watch_docs};
use ui_base::store::OpenFiles;
use ui_base::store::files::{DirEntry, FileBody, FileState};
use ui_base::store::{LOCAL, server_of_path};
use ui_base::{Action, App, FileAsk, Page, Part, Place, Shortcut, View as Tab, error_text, json, pressed};

use tree::TreeRow;

const OPEN: &str = "ade.openFiles";

pub struct Files;

#[derive(Default)]
struct State {
    /// What `ade.openFiles` last held.
    saved: Value,
    views: HashMap<String, View>,
    /// The files each scope last asked to be told of.
    watched: HashMap<String, Vec<String>>,
    /// The files in split cards, by their row: each read and watched on its own,
    /// since the Files view may never have been up.
    cards: Vec<(String, String)>,
    shown: viewer::Shown,
}

/// One session's list, or one bot row's pick, by its files key. Kept while
/// another tab is up, so what was unfolded is still unfolded.
#[derive(Default)]
struct View {
    cwd: String,
    on_screen: bool,
    /// Drawn, though maybe in a card whose group is not lit.
    mounted: bool,
    busy: bool,
    listings: HashMap<String, Vec<DirEntry>>,
    expanded: HashSet<String>,
    rows: Vec<TreeRow>,
    /// The keyboard's row, as a path: one that goes costs a step, not a wrong row.
    cursor: Option<String>,
    tree_focused: bool,
    by_keys: bool,
    /// The opening the tree was last unfolded for.
    revealed: Option<(String, u32)>,
    query: TextEdit,
    matches: Vec<list::Match>,
    /// Which search is out, and whether one has landed since the box was empty.
    asked: u64,
    landed: bool,
    hit: usize,
    /// The opening the viewer last centred a line for.
    centred: Option<(String, u32)>,
    drag: Option<resize::Drag>,
    tree_at: Spot,
    pane_at: Spot,
}

/// Where a list is scrolled to. Rune forgets it with the node, and React only
/// hides the view, so coming back has to put it there again.
#[derive(Clone, Default)]
struct Spot(Rc<Cell<[f32; 2]>>);

impl Spot {
    fn follow(&self, list: El) -> El {
        let at = self.0.clone();
        list.on_scroll_offset(move |pos: ScrollPos| at.set(pos.offset))
    }

    fn restore(&self, list: String, tx: &mut Tx) {
        let [x, y] = self.0.get();
        if x > 0.0 || y > 0.0 {
            tx.scroll_to_instant(list, x, y);
        }
    }
}

impl View {
    fn reflow(&mut self) {
        self.rows = tree::flatten_tree(&self.listings, &self.expanded);
    }

    /// Where the cursor is among the rows.
    fn at(&self) -> Option<usize> {
        let cursor = self.cursor.as_deref()?;
        self.rows.iter().position(|r| r.entry.path == cursor)
    }
}

fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

fn view<'a>(app: &'a App, key: &str) -> Option<&'a View> {
    state(app).views.get(key)
}

fn view_mut<'a>(app: &'a mut App, key: &str) -> Option<&'a mut View> {
    app.part_mut::<State>().views.get_mut(key)
}

/// The session a files key is about: itself, or a pick's `pick:<tab>:<session>`.
fn session_of(key: &str) -> &str {
    match key.strip_prefix("pick:") {
        Some(pick) => pick.rsplit(':').next().unwrap_or(pick),
        None => key,
    }
}

/// The card a pick's key is drawn in, where it has one.
fn card(key: &str) -> Option<&str> {
    key.starts_with("pick:")
        .then(|| key.rsplit_once(':').map_or(key, |(card, _)| card))
}

/// The views `key` takes turns with, and whose files are watched as one. A pick
/// in a split card has a scope of its own, since two can be up at once.
fn scope(app: &App, key: &str) -> String {
    match card(key) {
        None => "files".into(),
        Some(card) if in_card(app, card) => card.into(),
        Some(_) => "pick".into(),
    }
}

/// The row whose tabs the titlebar draws.
fn row_on(app: &App) -> Option<&String> {
    app.nav.row.as_ref().or(app.nav.session.as_ref())
}

/// Whether a card's group is the one on screen.
fn lit(app: &App, key: &str) -> bool {
    let held = row_on(app).zip(ui_splits::of(app));
    held.is_some_and(|(row, s)| s.panes.split_panes(row).iter().any(|k| k == key))
}

fn in_card(app: &App, key: &str) -> bool {
    let held = row_on(app).zip(ui_splits::of(app));
    held.is_some_and(|(row, s)| s.panes.is_split(row, key))
}

fn cwd(app: &App, key: &str) -> String {
    let session = app.store.session(session_of(key));
    session.map(|s| s.cwd.clone()).unwrap_or_default()
}

fn busy(app: &App, key: &str) -> bool {
    app.store.status_of(session_of(key)) == ui_base::dray_core::store::SessionStatus::InProgress
}

impl Part for Files {
    fn id(&self) -> &'static str {
        "files"
    }

    fn init(&self, app: &mut App) {
        let saved = app.prefs.get(OPEN).cloned().unwrap_or_default();
        app.store.files = OpenFiles::restore(&saved);
        app.part_mut::<State>().saved = saved;
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::View(Tab::Files, key) => Some(files(app, key)),
            Place::TabBody(row, key) => viewer::split(app, row, key.strip_prefix("file:")?),
            _ => None,
        }
    }

    fn files_shown(&self, app: &App) -> Option<(String, String)> {
        let key = match app.nav.view {
            _ if app.nav.page != Page::Task => None,
            Tab::Files => app.nav.session.clone(),
            Tab::Pick => {
                let on = |k: &&String| card(k).is_some_and(|c| !in_card(app, c)) && state(app).views[*k].on_screen;
                state(app).views.keys().find(on).cloned()
            }
            _ => None,
        }?;
        let cwd = cwd(app, &key);
        Some((key, cwd))
    }

    fn connected(&self, app: &mut App) {
        back(app, LOCAL);
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        match name {
            // This machine's own is `connected`.
            SERVER_CONNECTED if app.machines.from() != LOCAL => {
                let server = app.machines.from().to_string();
                back(app, &server);
            }
            "doc_changed" => {
                let Some(path) = payload.as_str() else { return };
                let mut keys: Vec<String> = state(app).views.keys().cloned().collect();
                keys.extend(state(app).cards.iter().map(|(row, _)| row.clone()));
                keys.sort();
                keys.dedup();
                for key in keys {
                    if app.store.files.of(&key).get(path).is_some() {
                        read(app, &key, path);
                    }
                }
            }
            "session_deleted" => {
                let gone = payload.as_str().or_else(|| payload["sessionId"].as_str());
                let Some(id) = gone else { return };
                drop_views(app, |key| session_of(key) != id);
                if app.store.files.forget(id) {
                    save(app);
                }
            }
            _ => {}
        }
        for key in on_screen(app) {
            follow(app, &key);
        }
    }

    fn frame(&self, _: f64, app: &mut App, tx: &mut Tx) -> bool {
        let turned = turn(app, tx);
        let now = cards(app);
        if state(app).cards == now {
            return turned;
        }
        let was = std::mem::replace(&mut app.part_mut::<State>().cards, now.clone());
        for (row, path) in was.iter().filter(|c| !now.contains(c)) {
            viewer::let_go(app, row, path);
            want(app, format!("filepane:{path}"), Vec::new());
        }
        for (row, path) in now.iter().filter(|c| !was.contains(c)) {
            viewer::prepare(app, row, path);
            read(app, row, path);
            want(app, format!("filepane:{path}"), vec![path.clone()]);
        }
        true
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        let is = |s| pressed(app, s, key, tx);
        let step = is(Shortcut::SubtabNext) as isize - is(Shortcut::SubtabPrev) as isize;
        let on = app.nav.page == Page::Task && app.nav.view == Tab::Files;
        let Some(files) = app.nav.session.clone().filter(|_| on && step != 0) else {
            return false;
        };
        // Clamped, as the Diff view's own tabs are.
        let held = app.store.files.of(&files);
        // A split file is a card's, not the row's, so the chord steps past it.
        let split = |path: &str| ui_splits::of(app).is_some_and(|s| s.panes.is_split(&files, &format!("file:{path}")));
        let open: Vec<_> = held.open.iter().filter(|f| !split(&f.path)).collect();
        let at = open.iter().position(|f| Some(&f.path) == held.active.as_ref());
        let next = at.map_or(-1, |at| at as isize) + step;
        if let Some(path) = usize::try_from(next).ok().and_then(|i| open.get(i)) {
            let path = path.path.clone();
            app.store.files.activate(&files, &path);
            changed(app, &files, tx);
        }
        true
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            // React's view is keyed on its session, so another one ends it.
            Action::Open(id) => {
                drop_views(app, |key| key.starts_with("pick:") || key == id);
                return false;
            }
            Action::OpenFile { session, path, line } => open(app, session, path, *line, tx),
            Action::File { files, path, ask } => match ask {
                FileAsk::Activate => {
                    app.store.files.activate(files, path);
                    changed(app, files, tx);
                }
                FileAsk::Reopen => {
                    if app.store.files.reopen(files, path) {
                        read(app, files, path);
                    }
                    changed(app, files, tx);
                }
                FileAsk::Close => {
                    if app.store.files.close(files, path) {
                        let (session, key) = (files.clone(), format!("file:{path}"));
                        app.act(Action::TabClosed { session, key }, tx);
                        changed(app, files, tx);
                    }
                }
            },
            _ => return false,
        }
        true
    }
}

fn on_screen(app: &App) -> Vec<String> {
    let views = state(app).views.iter();
    views.filter(|(_, v)| v.on_screen).map(|(k, _)| k.clone()).collect()
}

/// Ends the views `keep` turns down, and what was made of their files: a video
/// nobody draws would play on.
fn drop_views(app: &mut App, keep: impl Fn(&str) -> bool) {
    app.part_mut::<State>().views.retain(|key, _| keep(key));
    let cards = state(app).cards.clone();
    viewer::drop_bodies(app, |key, path| {
        keep(key) || cards.iter().any(|(k, p)| k == key && p == path)
    });
}

/// The bot's chat whose row holds the chat of task `key`, lit there or in a
/// card, or is `key` itself: a file's card there names the row. Not a task on a Files view of its own, whose tree opens files in it.
fn bots_row(app: &App, key: &str) -> Option<String> {
    let lit = app.nav.row.is_some() && app.nav.session.as_deref() == Some(key) && app.nav.view != Tab::Files;
    let held = lit || in_card(app, &format!("task:{key}"));
    row_on(app)
        .filter(|row| (held || *row == key) && app.nav.page == Page::Task)
        .cloned()
}

/// Opens `path` among `key`'s files, or goes back to it at `line`. A task in a
/// bot's row has no file tabs of its own, so its links open in the bot's.
fn open(app: &mut App, key: &str, path: &str, line: Option<u32>, tx: &mut Tx) {
    let row = bots_row(app, key);
    if let Some(row) = row.as_ref().filter(|row| app.nav.session.as_ref() != Some(*row)) {
        app.act(Action::Open(row.clone()), tx);
    }
    let key = row.as_deref().unwrap_or(key);
    // A pick's tab is on screen already, and is not its session's own view.
    if !key.starts_with("pick:") && app.nav.page == Page::Task {
        app.nav.view = Tab::Files;
    }
    // A link to a folder often ends in a slash, which is no other file.
    let path = Some(path.trim_end_matches('/'))
        .filter(|p| !p.is_empty())
        .unwrap_or(path);
    if app.store.files.open(key, path, line) {
        read(app, key, path);
    }
    changed(app, key, tx);
}

/// [`open`] for a path the tree or the filter names, under the session's own directory.
fn open_relative(app: &mut App, key: &str, path: &str, tx: &mut Tx) {
    let Some(cwd) = view(app, key).map(|v| v.cwd.clone()) else {
        return;
    };
    let (session, path) = (key.to_string(), format!("{cwd}/{path}"));
    let line = None;
    app.act(Action::OpenFile { session, path, line }, tx);
}

/// What follows any change to which files are open, or which one is in front.
fn changed(app: &mut App, key: &str, tx: &mut Tx) {
    save(app);
    viewer::prune(app, key);
    if view(app, key).is_some() {
        watch(app, key);
        tree::reveal(app, key, tx);
        viewer::centre(app, key, tx);
    }
}

/// Written only where the set, the order or the file in front moved.
fn save(app: &mut App) {
    let now = app.store.files.saved();
    let state = app.part_mut::<State>();
    if state.saved != now {
        state.saved = now.clone();
        app.prefs.set(OPEN, now);
    }
}

/// Reads one open file, which stays as it was on screen until the new text lands.
fn read(app: &mut App, key: &str, path: &str) {
    let seq = app.store.files.issue(key, path);
    let (files, at) = (key.to_string(), path.to_string());
    app.call("read_file", json!({ "path": path }), move |app, reply, tx| {
        let state = match reply {
            Ok(body) => match serde_json::from_value::<FileBody>(body) {
                Ok(body) => FileState::Ready(body),
                Err(e) => FileState::Error(e.to_string()),
            },
            Err(e) => FileState::Error(error_text(&e)),
        };
        if !app.store.files.land(&files, &at, seq, state) {
            return;
        }
        viewer::prepare(app, &files, &at);
        viewer::centre(app, &files, tx);
        let (files, path) = (files.clone(), at.clone());
        app.act(Action::FileRead { files, path }, tx);
    });
}

/// Reads every open file again: the agent's own writes are why one goes stale.
fn refresh(app: &mut App, key: &str) {
    let open = app.store.files.of(key).open.iter();
    let paths: Vec<String> = open.map(|f| f.path.clone()).collect();
    paths.iter().for_each(|path| read(app, key, path));
}

/// Has the server say when an open file changes on disk.
fn watch(app: &mut App, key: &str) {
    let open = app.store.files.of(key).open.iter();
    let paths = open.map(|f| f.path.clone()).collect();
    let scope = scope(app, key);
    want(app, scope, paths);
}

fn want(app: &mut App, scope: String, paths: Vec<String>) {
    let was = app.part_mut::<State>().watched.insert(scope.clone(), paths.clone());
    if was.unwrap_or_default() != paths {
        watch_docs(app, &scope, paths);
    }
}

/// `server` answers again, and may have missed a change meanwhile. Its watches
/// are armed again by `app.machines`.
fn back(app: &mut App, server: &str) {
    for key in on_screen(app) {
        if server_of_path(&cwd(app, &key)) == server {
            tree::relist(app, &key);
            refresh(app, &key);
            continue;
        }
        // A bot's row holds files from its tasks' machines too.
        let open = app.store.files.of(&key).open.iter().map(|f| f.path.clone());
        let theirs: Vec<_> = open.filter(|path| server_of_path(path) == server).collect();
        theirs.iter().for_each(|path| read(app, &key, path));
    }
    for (row, path) in state(app).cards.clone() {
        if server_of_path(&path) == server {
            read(app, &row, &path);
        }
    }
}

/// The files in cards beside the row on screen, whether or not their group is lit.
fn cards(app: &App) -> Vec<(String, String)> {
    let row = row_on(app).filter(|_| app.nav.main() == Page::Task);
    let Some((row, splits)) = row.zip(ui_splits::of(app)) else {
        return Vec::new();
    };
    let members = splits.panes.groups(row).iter().flat_map(|g| g.members());
    let files = members.filter_map(|k| k.strip_prefix("file:"));
    files.map(|path| (row.clone(), path.to_string())).collect()
}

/// A pick in a card whose group is no longer lit reads nothing, and is read
/// again as it is lit: it stays mounted, so nothing else says so.
fn turn(app: &mut App, tx: &mut Tx) -> bool {
    if !state(app).views.keys().any(|k| k.starts_with("pick:")) {
        return false;
    }
    let views = state(app).views.iter().filter(|(_, v)| v.mounted);
    let turned = views.filter_map(|(key, v)| {
        let card = card(key)?;
        let up = lit(app, card);
        (in_card(app, card) && v.on_screen != up).then(|| (key.clone(), up))
    });
    let turned: Vec<(String, bool)> = turned.collect();
    for (key, up) in &turned {
        match up {
            false => rest(app, key),
            true => {
                let (cwd, busy) = (cwd(app, key), busy(app, key));
                if let Some(view) = view_mut(app, key) {
                    (view.cwd, view.busy, view.on_screen) = (cwd, busy, true);
                }
                tree::relist(app, key);
                refresh(app, key);
                list::focus(app, key, tx);
            }
        }
    }
    !turned.is_empty()
}

/// The view came on screen, for the first time or again.
fn arrive(app: &mut App, key: &str, tx: &mut Tx) {
    let (cwd, busy) = (cwd(app, key), busy(app, key));
    // Each view is its session's alone, and the one before it has gone.
    let gone: Vec<String> = state(app).views.keys().cloned().collect();
    let gone = gone
        .into_iter()
        .filter(|k| k != key && scope(app, k) == scope(app, key));
    let gone: Vec<String> = gone.collect();
    drop_views(app, |k| !gone.iter().any(|g| g == k));
    let state = app.part_mut::<State>();
    let new = !state.views.contains_key(key);
    let view = state.views.entry(key.into()).or_default();
    let moved = view.cwd != cwd;
    (view.cwd, view.busy, view.on_screen, view.mounted) = (cwd, busy, true, true);
    view.tree_at.restore(tree::tree_key(key), tx);

    if new || moved {
        list::warm(app, key);
    }
    // What is held draws at once, ahead of the read behind it.
    let held: Vec<String> = app.store.files.of(key).open.iter().map(|f| f.path.clone()).collect();
    held.iter().for_each(|path| viewer::prepare(app, key, path));
    viewer::restore(app, key, tx);
    tree::relist(app, key);
    changed(app, key, tx);
    // Drawn in a card at rest, it takes no keys and reads once it is lit.
    if card(key).is_some_and(|c| in_card(app, c) && !lit(app, c)) {
        return rest(app, key);
    }
    refresh(app, key);
    list::focus(app, key, tx);
}

/// Puts a session's view up with `query` in its filter, for a snapshot.
pub fn filter(app: &mut App, key: &str, query: &str) {
    arrive(app, key, &mut Tx::default());
    list::type_in(app, key, query);
}

fn leave(app: &mut App, key: &str) {
    rest(app, key);
    if let Some(view) = view_mut(app, key) {
        view.mounted = false;
    }
    // By its card, which it may be out of already.
    if let Some(card) = card(key).filter(|c| state(app).watched.contains_key(*c)) {
        want(app, card.into(), Vec::new());
    }
}

fn rest(app: &mut App, key: &str) {
    if let Some(view) = view_mut(app, key) {
        view.on_screen = false;
        view.tree_focused = false;
        view.drag = None;
    }
}

/// Lists and reads again when the turn ends, or the session moves to another folder.
fn follow(app: &mut App, key: &str) {
    let (cwd, busy) = (cwd(app, key), busy(app, key));
    let Some(view) = view_mut(app, key) else { return };
    let ended = std::mem::replace(&mut view.busy, busy) && !busy;
    let moved = view.cwd != cwd;
    if moved {
        view.cwd = cwd;
        list::warm(app, key);
    }
    if moved || ended {
        tree::relist(app, key);
    }
    if ended {
        refresh(app, key);
    }
}

fn files(app: &App, key: &str) -> El {
    let left = list::on_left(app);
    let list = list::list(app, key);
    let viewer = col()
        .key("viewer")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(viewer::viewer(app, key));
    let (mounted, gone) = (key.to_string(), key.to_string());
    let sides = if left { [list, viewer] } else { [viewer, list] };
    row()
        .key(format!("files:{key}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_stretch()
        // Rune fades and glides what a press changes, and React does neither here.
        .instant_changes()
        .on_mount(move |app: &mut App, tx| arrive(app, &mounted, tx))
        .on_unmount(move |app: &mut App, _| leave(app, &gone))
        .children(sides)
        .children(list::handle(app, key))
}

#[cfg(test)]
mod tests;
