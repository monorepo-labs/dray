//! Terminal tabs over the server's PTYs (`TerminalPane.tsx`, `lib/terminal.ts`).
//!
//! The shell runs on a server, so a hidden tab or a dropped link leaves it
//! running. [`core`] holds what a terminal does, [`engine`] what it asks of the
//! emulator, and this carries one out on the other and draws the pane. The tabs
//! are the titlebar's to draw: it reads `store.terminals` and asks with
//! `Action::Terminal`.

mod core;
mod engine;

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use rune::{El, Key, KeyEvent, Tx, col, el};
use serde_json::Value;
use ui_base::store::terminals::{NEW_TASK_ROW, TermTab};
use ui_base::store::{LOCAL, Store};
use ui_base::{Action, App, Page, Part, Place, Shortcut, TermAct, View, error_text, pressed, radius};

use crate::core::{Core, Id, Out, Shell, Then};
pub use crate::engine::{Colours, Engine, Make, Said, Say};

pub struct Terminal;

/// What the part remembers. The tabs themselves are the store's.
#[derive(Default)]
struct State {
    core: Core,
    make: Option<Make>,
    panes: HashMap<String, Pane>,
}

/// One terminal with an emulator, on screen or lately so.
struct Pane {
    engine: Box<dyn Engine>,
    id: Option<Id>,
    row: String,
    /// Links leave for the system browser: no session's browser sits beside it.
    outside: bool,
    focused: bool,
}

/// Gives the part its emulator. The app does this once, before the first frame.
pub fn use_engine(app: &mut App, make: Make) {
    app.part_mut::<State>().make = Some(make);
}

impl Part for Terminal {
    fn id(&self) -> &'static str {
        "terminal"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let lit = |row| app.store.terminals.lit(row);
        match place {
            Place::View(View::Terminal, row) => Some(match lit(row) {
                Some(tab) => pane(app, row, tab, false),
                // Closed from elsewhere while on screen, or none was ever lit.
                None => el().key("terminal/none").on_mount(|app: &mut App, tx| {
                    if app.nav.view == View::Terminal {
                        app.act(Action::Show(View::Chat), tx);
                    }
                }),
            }),
            // One lit there puts the composer away.
            Place::Page(Page::NewTask) => lit(NEW_TASK_ROW).map(|tab| pane(app, NEW_TASK_ROW, tab, false)),
            Place::Terminal(row, tab) => Some(pane(app, row, tab, true)),
            Place::Overlay => app.part::<State>().filter(|s| s.core.claiming()).map(|_| claim_layer()),
            _ => None,
        }
    }

    fn connected(&self, app: &mut App) {
        with(app, &mut Tx::default(), |core, _| core.connected(LOCAL));
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {
        // Settled or deleted from anywhere, the CLI included.
        let gone = name == "session_deleted" || name == "session_changed" && payload["archived"] == true;
        if gone && let Some(id) = payload["sessionId"].as_str() {
            with(app, tx, |core, store| {
                let own = store.server_of(id).to_string();
                core.close_elsewhere(&mut store.terminals, id, &own);
            });
        } else if name.starts_with("terminal_") {
            with(app, tx, |core, store| {
                core.event(&mut store.terminals, LOCAL, name, payload)
            });
        }
    }

    /// A shortcut goes to the parts ahead of what has the keyboard, and the
    /// shell's own Ctrl keys are shortcuts off a Mac. The emulator has them first.
    fn key_first(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        let pane = tx
            .focused()
            .and_then(|f| f.strip_prefix("terminal/"))
            .map(str::to_string);
        let Some(pane) = pane else { return false };
        with(app, tx, |core, _| {
            core.claimed(None, true);
        });
        typed(app, &pane, key, tx)
    }

    /// Off a Mac, Ctrl+W inside the terminal is the shell's delete-word: the
    /// emulator takes it, and this sees the chord only from outside.
    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        if !pressed(app, Shortcut::TabClose, key, tx) {
            return false;
        }
        let Some(row) = row_on_screen(app) else { return false };
        let Some(lit) = app.store.terminals.lit(&row).map(|t| t.key.clone()) else {
            return false;
        };
        app.act(Action::Terminal(TermAct::Close(row, lit)), tx);
        true
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        let Action::Terminal(act) = action.clone() else {
            return false;
        };
        with(app, tx, |core, store| {
            let tabs = &mut store.terminals;
            match act {
                TermAct::Open(row, tab) => core.open(tabs, &row, tab, false),
                TermAct::Restore(row, tab) => core.open(tabs, &row, tab, true),
                TermAct::Light(row, key) => core.light(tabs, &row, &key),
                TermAct::Unlight(row) => tabs.unlight(&row),
                TermAct::Close(row, key) => core.close(tabs, &row, &key),
                TermAct::Focus(row) => core.focus(tabs, &row),
            }
        });
        true
    }
}

/// The row whose terminal is what the main column shows.
fn row_on_screen(app: &App) -> Option<String> {
    match app.nav.page {
        Page::NewTask => Some(NEW_TASK_ROW.into()),
        Page::Task if app.nav.view == View::Terminal => app.nav.session.clone(),
        _ => None,
    }
}

/// Now, off a clock that only goes forward.
fn now() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Changes the core, then does what it asked. The core is put back first: a
/// snapshot's calls are answered on the spot, and come back in here.
fn with(app: &mut App, tx: &mut Tx, change: impl FnOnce(&mut Core, &mut Store)) {
    let mut core = std::mem::take(&mut app.part_mut::<State>().core);
    core.now = now();
    change(&mut core, &mut app.store);
    let asked = std::mem::take(&mut core.out);
    app.part_mut::<State>().core = core;
    for out in asked {
        carry_out(app, tx, out);
    }
}

fn carry_out(app: &mut App, tx: &mut Tx, out: Out) {
    match out {
        Out::Call {
            server,
            cmd,
            args,
            then,
        } => {
            if server != LOCAL {
                let why = Value::from(format!("{server} isn't connected"));
                return answered(app, tx, then, Err(why));
            }
            app.call(cmd, args, move |app, reply, tx| answered(app, tx, then, reply));
        }
        Out::After(ms, timer) => {
            let Some(handle) = app.handle() else { return };
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(ms));
                handle.update(move |app, tx| with(app, tx, |core, store| core.fired(&store.terminals, timer)));
            });
        }
        Out::Wake(key) => wake(app, key),
        Out::Write { id, data, end } => {
            let handle = app.handle();
            let Some(pane) = app.part_mut::<State>().panes.get_mut(&id.key) else {
                return;
            };
            let parsed = move || {
                if let (Some(handle), Some(end)) = (handle, end) {
                    handle.update(move |app, tx| with(app, tx, |core, _| core.parsed(&id, end)));
                }
            };
            pane.engine.feed(&data, Box::new(parsed));
        }
        Out::Reset(key) => {
            if let Some(pane) = app.part_mut::<State>().panes.get_mut(&key) {
                pane.engine.reset();
            }
        }
        Out::Dispose(key) => drop(app.part_mut::<State>().panes.remove(&key)),
        Out::Focus(key) => tx.focus_when_shown(pane_key(&key), false),
    }
}

fn answered(app: &mut App, tx: &mut Tx, then: Then, reply: Result<Value, Value>) {
    with(app, tx, |core, _| match then {
        Then::Nothing => {}
        Then::Opened(id, attempt) => core.opened(&id, attempt, reply.map_err(|e| error_text(&e))),
        Then::Written(id) => core.written(&id),
        Then::Closed { key, token, row, tab } => core.closed(&key, token, row, tab, reply.is_ok()),
    });
}

fn wake(app: &mut App, key: String) {
    let handle = app.handle();
    let of = key.clone();
    let say: Say = Arc::new(move |said| {
        let key = of.clone();
        if let Some(handle) = &handle {
            handle.update(move |app, tx| heard(app, tx, &key, said));
        }
    });
    let state = app.part_mut::<State>();
    let Some(make) = state.make else {
        return log::error!("no terminal emulator was given to the terminal part");
    };
    let pane = Pane {
        engine: make(say),
        id: None,
        row: String::new(),
        outside: false,
        focused: false,
    };
    state.panes.insert(key, pane);
}

/// What the emulator of the terminal at `key` said.
fn heard(app: &mut App, tx: &mut Tx, key: &str, said: Said) {
    let Some(pane) = app.part_mut::<State>().panes.get(key) else {
        return;
    };
    match said {
        Said::Changed => {}
        Said::Data(data) => {
            if let Some(id) = pane.id.clone() {
                with(app, tx, |core, _| core.sent(&id, &data));
            }
        }
        // A link opens in the task's browser, ⌘-click (Ctrl elsewhere) in the
        // system one, as a transcript's does. The New task page has no task.
        Said::Link { url, outside } => {
            if outside || pane.outside || pane.row == NEW_TASK_ROW {
                if let Err(e) = tx.open_url(&url) {
                    log::warn!("could not open a link: {e:?}");
                }
            } else {
                app.act(Action::OpenUrl(url), tx);
            }
        }
    }
}

fn pane_key(key: &str) -> String {
    format!("terminal/{key}")
}

/// One terminal, filling its place. Its emulator outlives it, so switching tabs
/// or sessions keeps the screen, scrollback and selection, until it has been off
/// screen a while.
fn pane(app: &App, row: &str, tab: &TermTab, outside: bool) -> El {
    let look = app.look();
    let colours = Colours::of(look);
    let shell = Shell::of(row, tab);
    let key = shell.key();
    let held = app.part::<State>().and_then(|s| s.panes.get(&key));
    let screen = held.map(|p| p.engine.draw(&colours, p.focused));

    let own = || key.clone();
    let (mounted, gone, sized, here, focused) = (own(), own(), own(), own(), own());
    let row = row.to_string();
    let show = move |app: &mut App, tx: &mut Tx| {
        let mut id = None;
        with(app, tx, |core, _| id = Some(core.show(&row, &shell)));
        if let Some(pane) = app.part_mut::<State>().panes.get_mut(&mounted) {
            pane.id = id;
            pane.row = row.clone();
            pane.outside = outside;
        }
    };
    let rest = move |app: &mut App, tx: &mut Tx| {
        if let Some(id) = held_id(app, &gone) {
            with(app, tx, |core, _| core.rest(&id));
        }
    };
    let fit = move |app: &mut App, [_, _, w, h]: [f32; 4], tx: &mut Tx| {
        let Some(pane) = app.part_mut::<State>().panes.get_mut(&sized) else {
            return;
        };
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let (rows, cols) = pane.engine.fit(w, h);
        if let Some(id) = pane.id.clone() {
            with(app, tx, |core, _| core.sized(&id, rows, cols));
        }
    };
    let grid = el()
        .key("grid")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .on_layout_tx(fit)
        .children(screen);
    // The box wears the grid's colour, so its padding and the part-cell left
    // over at the edges draw no seam against it.
    col()
        .key(pane_key(&key))
        .role("group")
        .label(tab.label())
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(12.0)
        .py(8.0)
        .corners([0.0, 0.0, radius::SHEET, radius::SHEET])
        .fill(colours.background)
        .color(colours.foreground)
        .clip_corners([0.0, 0.0, radius::SHEET, radius::SHEET])
        .focusable(true)
        .focus_on_press()
        .no_focus_ring()
        .on_mount(show)
        .on_unmount(rest)
        .on_focus_change(move |app: &mut App, on, _| {
            if let Some(pane) = app.part_mut::<State>().panes.get_mut(&focused) {
                pane.focused = on;
            }
        })
        .on_key(move |app: &mut App, key, tx| typed(app, &here, key, tx))
        .child(grid)
}

/// Hands a key to `pane`'s emulator. False for one it has no use for.
fn typed(app: &mut App, pane: &str, key: &KeyEvent, tx: &mut Tx) -> bool {
    let pane = app.part_mut::<State>().panes.get_mut(pane);
    pane.is_some_and(|p| p.engine.key(key, tx))
}

fn held_id(app: &mut App, key: &str) -> Option<Id> {
    app.part_mut::<State>().panes.get(key)?.id.clone()
}

/// Ahead of every other key handler while a terminal is on its way up: the chat
/// composer's type-to-focus took these, so the first word of a command landed in
/// the chat instead.
fn claim_layer() -> El {
    el().key("terminal/claim")
        .key_layer(|app: &mut App, key, tx| {
            let at_terminal = tx.focused().is_some_and(|f| f.starts_with("terminal/"));
            let text = held_text(key);
            let mut taken = false;
            with(app, tx, |core, _| taken = core.claimed(text.as_deref(), at_terminal));
            taken
        })
        .on_any_press(|app: &mut App, _, _, tx| with(app, tx, |core, _| core.clicked()))
}

/// What a held key types; `None` for one left to whoever has the keyboard.
fn held_text(key: &KeyEvent) -> Option<String> {
    let m = key.mods;
    if m.cmd || m.ctrl || m.alt || m.logo {
        return None;
    }
    match &key.key {
        Key::Enter => Some("\r".into()),
        Key::Backspace => Some("\x7f".into()),
        Key::Text(t) if t.encode_utf16().count() == 1 => Some(t.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
