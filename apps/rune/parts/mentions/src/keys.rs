//! The keys an open menu takes from the composer.

use rune::{Key, KeyEvent, Mods, Tx};
use ui_base::{App, Shortcut, pressed};

use crate::menu::{self, Token};
use crate::{Composer, Held, listing};

/// A key typed in the composer. Never offered while an IME is composing.
pub fn typing(app: &mut App, at: &Composer, key: &KeyEvent, tx: &mut Tx) -> bool {
    // A focused editor keeps Escape from the window's own handler.
    if key.key == Key::Escape {
        return escape(app, key, tx);
    }
    let Some(open) = menu::open(app, at) else { return false };
    let (len, active) = (open.rows.len(), open.active);
    let issue = lists_issues(app, at);
    if len == 0 {
        return false;
    }
    let mods = key.mods;
    let command = mods.cmd || mods.ctrl;
    match key.key {
        Key::Down => menu::set_active(app, at, (active + 1) % len, tx),
        Key::Up => menu::set_active(app, at, (active + len - 1) % len, tx),
        Key::Tab => menu::pick(app, at, active, false, tx),
        Key::Enter if !command && !mods.alt => menu::pick(app, at, active, false, tx),
        Key::Enter if issue && command && !mods.alt => menu::pick(app, at, active, true, tx),
        _ => return false,
    }
    true
}

/// Whether the menu at `at` is the `#` one.
fn lists_issues(app: &App, at: &Composer) -> bool {
    let token = app.part::<Held>().and_then(|h| h.at(at)?.token.as_ref());
    matches!(token, Some(Token::Issue(_)))
}

/// The composer last typed in, while its menu is open.
fn open_at(app: &App) -> Option<Composer> {
    let last = app.part::<Held>()?.last.clone()?;
    (listing::on_screen(app, &last) && menu::open(app, &last).is_some()).then_some(last)
}

/// The chord between issues and pull requests in an open `#` menu, with rows or
/// without: an empty list is where the other one is wanted. Heard ahead of the
/// composer, as every shortcut is, and of the pickers, whose model it moves elsewhere.
pub fn kind(app: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    let on = pressed(app, Shortcut::MentionKind, key, tx) && open_at(app).is_some_and(|at| lists_issues(app, &at));
    if on {
        let prs = listing::lists_prs(app);
        listing::set_lists_prs(app, !prs, tx);
    }
    on
}

/// Escape shuts the menu and nothing else: not the text, nor a running turn.
pub fn escape(app: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    if key.key != Key::Escape || key.mods != Mods::NONE {
        return false;
    }
    let Some(at) = open_at(app) else { return false };
    let typed = app.part_mut::<Held>().typed(&at);
    if typed.repo_menu.take().is_some() {
        return true;
    }
    typed.dismissed = true;
    listing::sync(app, &at, tx);
    true
}
