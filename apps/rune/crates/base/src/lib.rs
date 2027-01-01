//! What every part stands on: the app's state, the interface a part implements,
//! calls to the server, shortcuts, and the snapshot runner.
//!
//! A part depends on this crate and the shared ones under `crates/`, never on
//! another part. Two parts talk through the [`Store`], through [`Action`]s, and
//! by drawing each other's [`Place`]s without knowing who fills them.

pub mod agents;
mod app;
mod appearance;
mod backdrop;
mod batch;
mod chats;
mod chromium;
mod commands;
mod crash;
mod digits;
mod feed;
mod field_menu;
pub mod fixture;
pub mod format;
mod held;
pub mod holiday;
mod host;
mod hover;
mod keys;
pub mod landing;
mod listener;
mod machines;
pub mod new_task;
mod new_task_browser;
mod notice;
pub mod onboarding;
mod opens;
pub mod pages;
mod part;
mod pieces;
pub mod platform;
mod prefs;
mod presence;
mod reach;
mod reply;
mod report;
pub mod resize;
mod runs;
mod scrolls;
mod settle_merged;
pub mod shortlist;
pub mod sign_in;
pub mod snapshot;
mod start;
mod tab;
mod taggable;
pub mod to_task;
mod updater;
mod window;
mod window_controls;

pub use app::{App, CardIssue, Nav, OpenMenu, SIDEBAR_WIDTH, WindowFacts};
pub use backdrop::over_backdrop;
pub use chromium::{Chromium, Engine};
pub use digits::{DigitRow, Mods, digit_slot};
pub use host::HostCall;
pub use hover::{is_mod, prefetches};
pub use keys::{Chord, Press, SHARED_CHORDS, Shortcut, ShortcutGroup, chord, hint, keycaps, label, pressed};
pub use listener::{Heard, Listener};
pub use new_task_browser::NewTaskBrowser;
pub use notice::{Notice, NoticeKind, Sound};
pub use opens::{follows, is_opening, opens};
pub use part::{
    Action, CHANGELOG_PLAYER, Cover, FailedCall, FileAsk, Landmark, ModelPick, More, Page, PanelTab, Part, Picture,
    Place, PullBody, QUESTION_FORM, ServerAsk, Shown, TabFacts, Tailscale, TermAct, Tray, Typing, View, Work,
    composer_field,
};
pub use prefs::Prefs;
pub use reply::{chat_scroller, reply, scroll_chat, set_reply, take_reply};
pub use report::{BrowserTarget, Detail, Outcome, Report, onboarding_failure};
pub use resize::{CHAT_MIN, Panes};
pub use runs::{OpenRuns, RunTab};
pub use start::{DraftRow, FeedFacts, Start, draft_key};
pub use tab::{NEW_TASK_ROW, Tab, TabAct, TerminalPlace, Turn};
pub use taggable::taggable;
pub use updater::{ManualCheck, UpdateStatus, Updater, VERSION};
pub use window::{home, laid_width, offscreen, run, run_with};
pub use window_controls::window_controls;

/// What a part not written yet draws: its name, quietly, in the middle of its place.
pub fn stand_in(look: &ui_theme::Theme, name: &str) -> rune::El {
    let note = rune::text(format!("{name} is not ported yet"))
        .font(type_::UI)
        .color(look.c.muted_foreground);
    rune::col().w_full().h_full().min_h(0.0).center().child(note)
}

pub use commands::{ask_slash_commands, known_slash_commands, slash_commands};
pub use dray_core;
pub use rune;
pub use serde_json::{Value, json};
pub use ui_cloud as cloud;
pub use ui_faces as faces;
pub use ui_icons as icons;
pub use ui_kit as kit;
pub use ui_machines as servers;
pub use ui_store as store;
pub use ui_theme as theme;
pub use ui_theme::{fade, mix, over, radius, shell, type_};
pub use ui_turns as turns;
pub use ui_wire::{Answer, CANCELLED, Cancel, Reply, Wire, error_text, unreached};

/// A fresh id. The app names the sessions and forks it starts.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}
