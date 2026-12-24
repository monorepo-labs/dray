//! The composer's `/`, `@`, `#` and `&` menus.
//!
//! The composer tells this part what it holds (`Action::Typed`), offers it each
//! key first (`App::typing_key`) and draws [`Place::ComposerMenu`] over its
//! card. A pick goes back as `Action::Compose`. The list never takes focus.
//!
//! [`listing`] keeps the reads in step with the token under the caret, [`menu`]
//! works out what there is to show, and [`rows`] draws it.

#[cfg(test)]
mod fixture;
mod keys;
mod listing;
mod menu;
mod owed;
mod recent;
mod repo_menu;
mod rows;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use rune::{El, KeyEvent, Live, Tx};
use ui_base::{Action, App, Part, Place, Typing, Value};

use owed::issues::{Cache, Search};
use owed::tags::Tag;
use owed::trackers::{self, Integrations};

/// Which composer: a session's, or the new task's.
pub(crate) type Composer = Option<String>;

/// Everything this part remembers.
#[derive(Default)]
pub(crate) struct Held {
    /// The composer last typed in, alone: another coming on starts afresh, as
    /// React's one composer does when it changes task.
    composers: HashMap<Composer, Typed>,
    last: Option<Composer>,
    pub issues: Cache,
    pub trackers: Integrations,
    /// Each folder's GitHub repository, `None` where it has none.
    pub repos: HashMap<String, Option<String>>,
    pub asking_repos: HashSet<String>,
    /// The repositories of every attached project, for a bot's `#`.
    pub bot_repos: Option<Vec<String>>,
}

/// One composer, as its menu needs it.
#[derive(Default)]
pub(crate) struct Typed {
    pub typing: Typing,
    pub token: Option<menu::Token>,
    /// Escape shuts the menu and leaves the text.
    pub dismissed: bool,
    pub active: usize,
    /// Issues and pull requests tagged in the text already.
    pub tags: Vec<Tag>,
    /// Where the pointer last really was.
    pub pointer: Option<(f32, f32)>,
    pub files: listing::Files,
    pub issues: Search,
    /// The repository whose pull requests `ui_prs` keeps read for this menu.
    pub watching: Option<String>,
    /// The bot's folder its repositories were last asked for.
    pub asked_repos: Option<String>,
    pub asked_commands: Option<listing::CommandsKey>,
    pub warmed: Option<String>,
    /// Where the repository chip is drawn, and where it was when its menu opened.
    pub chip: Chip,
    pub repo_menu: Option<[f32; 4]>,
}

pub(crate) struct Chip(pub Live<[f32; 4]>);

impl Default for Chip {
    fn default() -> Self {
        Chip(Live::new([0.0; 4]))
    }
}

impl Held {
    pub fn typed(&mut self, at: &Composer) -> &mut Typed {
        self.composers.entry(at.clone()).or_default()
    }

    pub fn at(&self, at: &Composer) -> Option<&Typed> {
        self.composers.get(at)
    }
}

/// A number for one read, so an answer to an older one is known for it.
pub(crate) fn round() -> u64 {
    static ROUND: AtomicU64 = AtomicU64::new(1);
    ROUND.fetch_add(1, Ordering::Relaxed)
}

/// Runs `f` after `wait`, or now where nothing keeps time, as in a snapshot.
pub(crate) fn later(app: &mut App, wait: Duration, f: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    match app.handle() {
        Some(_) => app.after(wait, f),
        None => f(app, &mut Tx::default()),
    }
}

pub struct Mentions;

impl Part for Mentions {
    fn id(&self) -> &'static str {
        "mentions"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let Place::ComposerMenu(session) = place else {
            return None;
        };
        rows::draw(app, &session.map(String::from))
    }

    fn connected(&self, app: &mut App) {
        trackers::read(app);
    }

    fn event(&self, name: &str, _: &Value, app: &mut App, _: &mut Tx) {
        if name == "plugins_changed" {
            trackers::read(app);
        }
    }

    fn pulls_read(&self, app: &mut App, _: &mut Tx) {
        listing::rest(app);
    }

    fn typing_key(&self, session: Option<&str>, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        keys::typing(app, &session.map(String::from), key, tx)
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        keys::escape(app, key, tx)
    }

    fn key_first(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        keys::first(app, key, tx)
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            Action::TrackersRead => trackers::read(app),
            Action::Typed(typing) => listing::typed(app, typing.clone(), tx),
            Action::Sent { text, session } => recent::sent(app, session, text),
            _ => {}
        }
        // Whoever else is listening hears these too.
        false
    }
}
