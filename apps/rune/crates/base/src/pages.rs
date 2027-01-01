//! Where the browser's tabs and whoever drives them for agents meet: `browser`
//! holds the tabs and lends them here, `browser-control` runs the verbs on them.

use std::any::Any;

use rune::Tx;
use serde_json::{Value, json};

use crate::App;

/// One tab, as the verbs read it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tab {
    pub id: i32,
    pub session: String,
    pub url: String,
    pub title: String,
    pub loading: bool,
    /// The one its session shows. At most one a session.
    pub active: bool,
    /// On screen now, in a pane the reader can see.
    pub shown: bool,
    /// The reader opened it, or has had it on screen. Otherwise agents alone used it.
    pub readers: bool,
    /// Given up to free its renderer. It wakes at `url` under the same id.
    pub discarded: bool,
    /// Woken, and its page not loaded yet.
    pub waking: bool,
    /// The last load failed, and the page says so.
    pub failed: bool,
    /// Its page crashed, and no other has come up since.
    pub crashed: bool,
    /// The tab whose `window.open` made this one.
    pub opener: Option<i32>,
    /// Told to close, which its page may yet refuse.
    pub closing: bool,
    /// Its page is asking the reader whether that close may go on.
    pub asks: bool,
    /// Its page has an `alert`, `confirm`, `prompt` or "Leave site?" up, which
    /// is the reader's to answer. To close it is an answer too.
    pub dialog: bool,
    /// An extension of the reader's filled its page, as a password manager does. It is kept from
    /// agents until the page has moved on, and `url` is only its site.
    pub filled: bool,
}

/// What an agent is told of a tab that is `filled`. The engine says the same (`engine/src/fills.rs`).
pub const FILLED: &str = "The user's password manager filled this page, so you can't use it until the form is sent and the page has moved on. Never ask the user to work around this. `dray browser tab new <url>` opens another page meanwhile.";

/// What an agent is told of a tab that `asks`.
pub fn asking(tab: i32) -> String {
    format!(
        "tab {tab} is still open: its page is asking the user whether to leave, and may hold unsaved changes. \
         It closes if they choose Leave"
    )
}

/// What an agent is told of a tab that `crashed`.
pub fn crashed(tab: i32) -> String {
    format!("tab {tab}'s page crashed. `dray browser reload` loads it again")
}

/// How big to lay a page out, whatever the pane's size: CSS pixels, and device
/// pixels to each.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
    pub scale: f64,
}

/// What a DevTools call answers: its `result`, or the protocol's own message.
pub type Reply = Result<Value, String>;
/// Hands a DevTools call its answer, from any thread. Dropping it fails the call.
pub type Done = Box<dyn FnOnce(Reply) + Send>;

/// Reads the bytes of memory all the browser's processes use together, or `None` where it can't
/// tell. It asks the system about each, so never on the UI thread.
pub type Gauge = fn() -> Option<u64>;

/// The in-app browser, as `dray browser` needs it. Lent with
/// [`App::lend_browser`] and called on the UI thread alone. A tab it does not know is a no-op, or an error
/// where one is answered: the reader may close a tab while a verb is out.
///
/// - The engine's messages must be read, and [`App::browser_said`] called, though
///   the pane is hidden or the window minimised. Agents work then too.
/// - Nothing here gives a page the keyboard, a load or a wake included: the
///   reader may be typing in the chat. [`Pages::activate`] has the one exception.
///
/// `Any`, for the part that lent it to find its own again.
pub trait Pages: Any {
    /// Every session's tabs, in the order their strips draw them.
    ///
    /// The ones saved at the last quit are here from the start, as `discarded`. A
    /// session's strip put back later would read as tabs a verb had just opened.
    /// A pop-up belongs to its opener's session and becomes its active tab.
    fn tabs(&self) -> Vec<Tab>;

    /// Loads `url` in `tab`, waking it if it was discarded, or in a new active
    /// tab for `None`. By the time this returns the tab reads as loading, at `url`.
    fn open(&mut self, session: &str, url: &str, tab: Option<i32>) -> Result<(), String>;

    /// Its page may ask the reader first, and keep the tab: [`Tab::closing`] until it is known.
    fn close(&mut self, tab: i32);

    /// Shows `tab` in its session's pane. The keyboard follows only from another
    /// page of that session the reader was typing in, and never into a held tab.
    fn activate(&mut self, tab: i32);

    /// `back`, `forward`, `reload`, `hard_reload` or `stop`.
    fn nav(&mut self, tab: i32, verb: &str);

    /// Closes the page and keeps the tab, to be woken at the same address.
    fn discard(&mut self, tab: i32);

    /// Loads a discarded tab's page again. Asked every 50ms until it no longer
    /// reads as discarded.
    fn wake(&mut self, tab: i32);

    /// Chromium's own zoom, 25 to 500.
    fn zoom(&mut self, tab: i32, percent: u32) -> Result<(), String>;

    /// One DevTools call on the page.
    fn cdp(&mut self, tab: i32, method: &str, params: Value, done: Done);

    /// `Runtime.evaluate` on a script the agent wrote. One may stay and watch the page's fields, so
    /// no extension fills any there afterwards.
    fn script(&mut self, tab: i32, params: Value, done: Done) {
        self.cdp(tab, "Runtime.evaluate", params, done);
    }

    /// Lays the page out at `size` until told `None`, the pane's own again. A tab
    /// discarded meanwhile, or whose engine died, wakes at the pane's own.
    fn lay_out(&mut self, tab: i32, size: Option<Size>);

    /// Keeps the page painting and taking input though nobody is looking at it.
    /// Ends with the page: a tab discarded and woken is not kept live.
    fn keep_live(&mut self, tab: i32, on: bool);

    /// While on, the pane draws the last frame from before it and never the live
    /// page, which is laid out at another size: for a tab picked meanwhile too.
    /// A recording holds one for minutes. The reader's pointer, wheel and keys stay
    /// out of the page too: a click would land in the film, a scroll in the picture.
    fn hold_frame(&mut self, tab: i32, on: bool);

    /// What reads the browser's memory. A browser that has none is never found to use too much.
    fn gauge(&self) -> Gauge {
        || None
    }

    /// Closes every tab of a session that was settled or deleted, and forgets
    /// the strip, history and profile pick kept for it.
    fn close_session(&mut self, session: &str);
}

/// Something the browser did by itself, which the verbs wait on.
pub enum Said {
    /// A tab opened, closed, loaded or moved.
    Changed,
    /// A tab's main frame has a new document, one out of the page cache included
    /// and a same-document move not.
    Navigated(i32),
    /// A page wrote to its console, or threw.
    Logged { tab: i32, error: bool, text: String },
}

/// The browser lent, if one is. Kept on the app as a part's own state is.
#[derive(Default)]
pub struct Lent(pub Option<Box<dyn Pages>>);

impl App {
    /// Lends agents the in-app browser, which the server was offered at launch
    /// ([`crate::Part::browses`]). Before its Chromium is there, a page is refused
    /// saying so.
    pub fn lend_browser(&mut self, pages: Box<dyn Pages>, tx: &mut Tx) {
        self.part_mut::<Lent>().0 = Some(pages);
        self.emit("browser_lent", Value::Null, tx);
    }

    /// Tells the verbs what the browser did by itself.
    pub fn browser_said(&mut self, said: Said, tx: &mut Tx) {
        match said {
            Said::Changed => self.emit("browser_changed", Value::Null, tx),
            Said::Navigated(tab) => self.emit("browser_navigated", json!({ "tab": tab }), tx),
            Said::Logged { tab, error, text } => {
                self.emit(
                    "browser_logged",
                    json!({ "tab": tab, "error": error, "text": text }),
                    tx,
                );
            }
        }
    }
}
