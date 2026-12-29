//! The titlebar as a browser's tab strip (`ViewTabs.tsx`): a session's chat,
//! diff, pages, files, terminals, subagents and, for a bot, its tasks and picks,
//! all tabs of one row the reader arranges however they like.
//!
//! The browser keeps its own tabs and answers for them through [`Part::tabs`]
//! and [`Part::tab`]; files and terminals are the store's, and this part answers
//! for those. The row keeps the order. Dragging a tab out of it, and the group
//! tabs that makes, are the `splits` part's.

mod acts;
mod drag;
mod files;
mod keys;
mod marks;
mod new_task;
mod order;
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
use ui_base::{Action, App, DigitRow, Part, Place, Tab, TabAct, TermAct, Turn, Value, View, json};

pub use row::{Rename, Rows};
pub use tasks::{Pick, PickKind};

pub struct Tabs;

impl Part for Tabs {
    fn id(&self) -> &'static str {
        "tabs"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<Rows>();
        app.call("machine_name", json!({}), |app, reply, _| {
            let host = reply.ok().and_then(|name| name.as_str().map(String::from));
            app.part_mut::<Rows>().host = host;
        });
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Titlebar => strip::titlebar(app),
            Place::View(View::Pick, _) => pick::body(app),
            Place::PickHead(key) => pick::head(app, key),
            Place::TabBody(_, key) => pick::split(app, key.strip_prefix("pick:")?),
            _ => None,
        }
    }

    fn frame(&self, _: f64, app: &mut App, tx: &mut Tx) -> bool {
        new_task::tick(app) | acts::tick(app, tx)
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {
        let page = || Some((payload["sessionId"].as_str()?, payload["tab"].as_i64()?));
        match name {
            "browser_asks" => {
                if let Some((browser, id)) = page() {
                    acts::page_asks(app, browser, id, tx);
                }
            }
            "browser_kept" => {
                if let Some((browser, id)) = page() {
                    acts::page_kept(app, browser, id);
                }
            }
            "browser_tabs" => {
                let tabs = payload["tabs"].as_array().into_iter().flatten();
                let left: Vec<i64> = tabs.filter_map(|t| t["id"].as_i64()).collect();
                acts::pages_left(app, payload["sessionId"].as_str().unwrap_or_default(), &left, tx);
            }
            "session_changed" => acts::session_changed(app, payload),
            "session_deleted" => acts::session_deleted(app, payload),
            _ => {}
        }
    }

    fn key_first(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        rename::kept_from_app(app, key, tx)
    }

    fn keeps_key(&self, key: &KeyEvent, tx: &Tx) -> bool {
        rename::typed_in(key, tx)
    }

    fn digit(&self, row: DigitRow, slot: usize, app: &mut App, tx: &mut Tx) -> bool {
        row == DigitRow::TabPick && keys::pick(slot, app, tx)
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        keys::key(key, app, tx)
    }

    fn tabs(&self, view: View, row: &str, app: &App) -> Option<Vec<Tab>> {
        match view {
            View::Files => Some(files::tabs(app, row)),
            View::Terminal => Some(terminals::tabs(app, row)),
            _ => None,
        }
    }

    fn tab(&self, row: &str, act: TabAct, app: &mut App, tx: &mut Tx) -> Option<Value> {
        files::act(app, row, act, tx).or_else(|| terminals::act(app, row, act, tx))
    }

    fn turns(&self, app: &App) -> Option<Vec<Turn>> {
        row::turns(app)
    }

    fn row_owner(&self, app: &App) -> Option<String> {
        row::row_of(app).map(|r| r.id)
    }

    fn sheet_corner(&self, app: &App) -> Option<f32> {
        strip::sheet_corner(app)
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            Action::OpenTask { id, alone } => acts::open_task(app, id, *alone, tx),
            Action::Turn(turn) => acts::turn(app, turn, tx),
            // Noted, for ⌘⇧T, and left to whoever it is asked of.
            Action::TabClosed { session, key } => {
                acts::gone(app, session, key, tx);
                return false;
            }
            Action::Terminal(TermAct::Close(row, key)) => {
                acts::gone(app, row, key, tx);
                return false;
            }
            _ => return false,
        }
        true
    }
}
