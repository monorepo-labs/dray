//! What a bot's panel holds beside its tasks: its subagents and background
//! tasks under them, and on the More tab the Library and the routines it made,
//! each a section with a page that opens over it.
//!
//! The right panel hides the sections behind [`More::Detail`] while that draws.

mod doc;
mod library;
mod library_view;
mod routines;
mod routines_view;
pub mod runs;
mod runs_view;
pub mod state;
#[cfg(test)]
mod tests;

use rune::{El, TextStyle, Tx, text};
use ui_base::kit::Look;
use ui_base::{Action, App, More, PanelTab, Part, Place, TabFacts, Value, fade, type_};

pub struct BotPanel;

impl Part for BotPanel {
    fn id(&self) -> &'static str {
        "bot-panel"
    }

    fn init(&self, app: &mut App) {
        state::start(app);
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::More(More::Library, session) => library_view::section(app, session),
            Place::More(More::Routines, session) => routines_view::section(app, session),
            Place::More(More::Detail, session) => {
                routines_view::details(app, session).or_else(|| doc::page(app, session))
            }
            Place::BotRuns(session) => runs_view::section(app, session),
            Place::Overlay => {
                library_view::float(app);
                routines_view::float(app);
                None
            }
            _ => None,
        }
    }

    fn panel_tab(&self, tab: PanelTab, session: &str, app: &App) -> Option<TabFacts> {
        let state = state::of(app, session).filter(|_| tab == PanelTab::More)?;
        let holds = !state.library.docs.is_empty() || !state.library.items.is_empty() || !state.routines.is_empty();
        holds.then(TabFacts::default)
    }

    fn connected(&self, app: &mut App) {
        state::read_all(app);
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        match name {
            "library_changed" => state::read_library(app),
            "routines_changed" => state::read_routines(app, |_| {}),
            "session_deleted" => state::forget(app, payload["sessionId"].as_str().unwrap_or_default()),
            _ => {}
        }
    }

    /// Any change may be the one that lists the bot, opens its chat or ends its turn.
    fn frame(&self, _: f64, app: &mut App, _: &mut Tx) -> bool {
        state::look(app)
    }
}

/// `--panel-foot`: the room a bot's pane keeps for the band its views switch on.
const FOOT: f32 = 30.0;

/// A click opens a link in Dray's browser; with ⌘ or Ctrl held, in the system's.
fn follow(app: &mut App, url: &str, tx: &mut Tx) {
    let mods = tx.mods();
    if !(mods.cmd || mods.ctrl) {
        app.act(Action::OpenUrl(url.into()), tx);
    } else if let Err(e) = tx.open_url(url) {
        log::warn!("could not open a link: {e:?}");
    }
}

/// Why the last change to a section failed, under its heading.
fn error(look: &Look, said: &str) -> El {
    text(said).font(type_::UI).color(fade(look.c.destructive, 0.8)).wrap()
}

/// `tabular-nums`.
const COUNT: TextStyle = TextStyle {
    features: "'tnum' 1",
    ..type_::UI
};
