//! The titlebar as a browser's tab strip (`ViewTabs.tsx`): a session's chat,
//! diff, pages, files, terminals, subagents and, for a bot, its tasks and picks,
//! all tabs of one row the reader arranges however they like.
//!
//! The browser and Files keep their own tabs and answer for them through
//! [`Part::tabs`] and [`Part::tab`], and terminals are the store's; the row keeps the order. Dragging
//! a tab out of it, and the group tabs that makes, are the `splits` part's.

mod acts;
mod drag;
mod keys;
mod marks;
mod new_task;
mod order;
mod panel;
mod pick;
mod rename;
mod row;
mod strip;
mod tab;
mod tasks;
mod terminals;
#[cfg(test)]
mod tests;

// The fixtures name this crate as the snapshots do.
#[cfg(test)]
extern crate self as part_tabs;

use rune::{El, KeyEvent, Tx};
use ui_base::{Action, App, Part, Place, Tab, TabAct, Turn, Value, View};

pub use row::{Machine, Rename, Rows};
pub use tasks::{Pick, PickKind};

pub struct Tabs;

impl Part for Tabs {
    fn id(&self) -> &'static str {
        "tabs"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<Rows>();
        let Some(handle) = app.handle() else { return };
        std::thread::spawn(move || {
            let host = dray_proto::machine_name();
            handle.update(move |app, _| app.part_mut::<Rows>().host = Some(host));
        });
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Titlebar => strip::titlebar(app),
            Place::View(View::Pick, _) => pick::body(app),
            Place::PickTarget(tab) => pick::target(app, tab),
            _ => None,
        }
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        match name {
            "session_changed" => acts::session_changed(app, payload),
            "session_deleted" => acts::session_deleted(app, payload),
            _ => {}
        }
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        keys::key(key, app, tx)
    }

    fn tabs(&self, view: View, row: &str, app: &App) -> Option<Vec<Tab>> {
        (view == View::Terminal).then(|| terminals::tabs(app, row))
    }

    fn tab(&self, row: &str, act: TabAct, app: &mut App, tx: &mut Tx) -> Option<Value> {
        terminals::act(app, row, act, tx)
    }

    fn turns(&self, app: &App) -> Option<Vec<Turn>> {
        row::turns(app)
    }

    fn sheet_corner(&self, app: &App) -> Option<f32> {
        strip::sheet_corner(app)
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            Action::OpenTask { id, alone } => acts::open_task(app, id, *alone, tx),
            Action::OpenRun { session, run, title } => acts::open_run(app, session, run, title, tx),
            Action::Turn(turn) => acts::turn(app, turn, tx),
            Action::Panel(_) => {
                // A pane moved by hand is the reader's: leaving the view gives none back.
                if let Some(row) = row::row(app) {
                    app.part_mut::<Rows>().claims.remove(&row.id);
                }
                return false;
            }
            _ => return false,
        }
        true
    }
}
