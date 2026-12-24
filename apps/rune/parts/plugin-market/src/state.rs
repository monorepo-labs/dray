use std::collections::HashMap;
use std::time::Duration;

use dray_core::byo_boat::market::PluginListing;
use rune::Tx;
use ui_base::App;
use ui_plugins::{LOCAL, after, load};

/// The server menu's id, and its trigger's key.
pub const PICK: &str = "plugin-market/server";
const RETRY: Duration = Duration::from_secs(5);
const COPIED: Duration = Duration::from_millis(1600);

/// What the section remembers while it is on screen. All but the servers goes
/// when it leaves, as a React component's state does.
#[derive(Default)]
pub struct State {
    pub shown: bool,
    /// Counts the times it came on screen, so an answer to an earlier one is dropped.
    visit: u64,
    /// The server picked, `None` until one is.
    pub server: Option<String>,
    pub rows: HashMap<String, Row>,
    pub asking: Option<Asking>,
    /// How wide the server menu's trigger was as it opened.
    pub trigger: f32,
    pub copied: bool,
    copies: u64,
    retries: u64,
    servers: Vec<(String, String)>,
}

#[derive(Clone, Default)]
pub struct Row {
    pub removing: bool,
    pub busy: bool,
    pub error: Option<String>,
}

/// The install being asked about.
#[derive(Clone)]
pub struct Asking {
    pub listing: PluginListing,
    pub busy: bool,
    pub error: Option<String>,
}

/// The servers beside this one that are on, connected and no task's own
/// machine, by id and name. `machines` holds the list once it is done; until
/// then it is empty in the app, and snapshots fill it.
pub fn hold_servers(app: &mut App, servers: &[(&str, &str)]) {
    let was = server(app);
    app.part_mut::<State>().servers = servers
        .iter()
        .map(|(id, name)| (id.to_string(), name.to_string()))
        .collect();
    if servers.is_empty() {
        shut_menu(app);
    }
    if shown(app) && server(app) != was {
        read(app);
    }
}

/// The menu goes with its trigger, or it would be up again when that is back.
fn shut_menu(app: &mut App) {
    if app.menu(PICK).is_some() {
        app.menu = None;
    }
}

/// Every server the section can be about, this one first.
pub fn options(app: &App) -> Vec<String> {
    let more = app.part::<State>().into_iter().flat_map(|s| &s.servers);
    std::iter::once(LOCAL.to_string())
        .chain(more.map(|(id, _)| id.clone()))
        .collect()
}

/// `serverName`.
pub fn server_name(app: &App, id: &str) -> String {
    if id == LOCAL {
        return format!("This {}", if cfg!(target_os = "macos") { "Mac" } else { "machine" });
    }
    let named = app
        .part::<State>()
        .and_then(|s| s.servers.iter().find(|(known, _)| known == id));
    named.map_or_else(|| id.to_string(), |(_, name)| name.clone())
}

/// The server the section is about: the pick, or this one where it has gone.
pub fn server(app: &App) -> String {
    let picked = app.part::<State>().and_then(|s| s.server.clone());
    picked
        .filter(|id| options(app).contains(id))
        .unwrap_or_else(|| LOCAL.into())
}

pub fn shown(app: &App) -> bool {
    app.part::<State>().is_some_and(|s| s.shown)
}

pub fn row(app: &App, name: &str) -> Row {
    let row = app.part::<State>().and_then(|s| s.rows.get(name));
    row.cloned().unwrap_or_default()
}

pub fn appear(app: &mut App) {
    let state = app.part_mut::<State>();
    state.shown = true;
    state.visit += 1;
    ui_plugins::show_faces(app, true);
    ui_plugins::refresh(app, |_, _| {});
    read(app);
}

pub fn leave(app: &mut App) {
    shut_menu(app);
    ui_plugins::show_faces(app, false);
    let state = app.part_mut::<State>();
    *state = State {
        visit: state.visit,
        copies: state.copies,
        retries: state.retries,
        servers: std::mem::take(&mut state.servers),
        ..State::default()
    };
}

pub fn pick(app: &mut App, id: &str) {
    let was = server(app);
    // Kept even where it is the one shown: the pick before may be away, and
    // would take the section back on its return.
    app.part_mut::<State>().server = Some(id.into());
    if was != id {
        read(app);
    }
}

/// Reads the marketplace, and until a read lands keeps asking: a first one can
/// fail or stall while the server is starting or reconnecting, and the section
/// should show up once the index is in, not on the next visit.
fn read(app: &mut App) {
    let on = server(app);
    load(app, &on, false);
    let state = app.part_mut::<State>();
    state.retries += 1;
    retry(app, app.part::<State>().map_or(0, |s| s.retries));
}

fn retry(app: &App, turn: u64) {
    after(app, RETRY, move |app| {
        if !still_missing(app, turn) {
            return;
        }
        let on = server(app);
        load(app, &on, false);
        retry(app, turn);
    });
}

/// Whether the reads started at `turn` are still the ones to go on with.
fn still_missing(app: &App, turn: u64) -> bool {
    let read = ui_plugins::market(app).is_some_and(|m| m.listings.is_some());
    !read && app.part::<State>().is_some_and(|s| s.shown && s.retries == turn)
}

/// Copies `text` and holds the button's mark for a moment. One that fails is
/// logged and changes nothing.
pub fn copy(tx: &mut Tx, text: &str) {
    tx.copy_then(text, |app: &mut App, done, _| {
        if let Err(e) = done {
            return log::error!("failed to copy: {e:?}");
        }
        let state = app.part_mut::<State>();
        state.copied = true;
        state.copies += 1;
        let turn = state.copies;
        after(app, COPIED, move |app| {
            let state = app.part_mut::<State>();
            if state.copies == turn {
                state.copied = false;
            }
        });
    });
}

/// Runs an update or a remove from its row: a spinner until it answers, then
/// its failure under the row.
pub(crate) fn run(app: &mut App, name: &str) -> impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static {
    let state = app.part_mut::<State>();
    let row = state.rows.entry(name.into()).or_default();
    row.busy = true;
    row.error = None;
    let (visit, name) = (state.visit, name.to_string());
    move |app, done, _| {
        let state = app.part_mut::<State>();
        if state.shown && state.visit == visit {
            let error = done.err();
            state.rows.insert(
                name,
                Row {
                    error,
                    ..Row::default()
                },
            );
        }
    }
}

pub fn update(app: &mut App, listing: &PluginListing) {
    let on = server(app);
    let done = run(app, &listing.name);
    ui_plugins::install(app, listing, &on, done);
}

pub fn remove(app: &mut App, name: &str) {
    let on = server(app);
    let done = run(app, name);
    ui_plugins::remove(app, name, &on, done);
}

pub fn set_removing(app: &mut App, name: &str, removing: bool) {
    app.part_mut::<State>().rows.entry(name.into()).or_default().removing = removing;
}

pub fn ask(app: &mut App, listing: PluginListing) {
    app.part_mut::<State>().asking = Some(Asking {
        listing,
        busy: false,
        error: None,
    });
}

/// Shuts the dialog, unless its install is under way.
pub fn close(app: &mut App) {
    let asking = &mut app.part_mut::<State>().asking;
    if asking.as_ref().is_some_and(|a| !a.busy) {
        *asking = None;
    }
}

/// The dialog's Install: it shuts once installed, and says why where it failed.
pub fn install(app: &mut App) {
    let on = server(app);
    let state = app.part_mut::<State>();
    let visit = state.visit;
    let Some(asking) = state.asking.as_mut().filter(|a| !a.busy) else {
        return;
    };
    asking.busy = true;
    asking.error = None;
    let listing = asking.listing.clone();
    ui_plugins::install(app, &listing, &on, move |app, done, _| {
        let state = app.part_mut::<State>();
        if !state.shown || state.visit != visit {
            return;
        }
        match (done, &mut state.asking) {
            (Err(e), Some(asking)) => {
                asking.busy = false;
                asking.error = Some(e);
            }
            _ => state.asking = None,
        }
    });
}
