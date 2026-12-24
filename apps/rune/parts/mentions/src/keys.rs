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
    let token = app.part::<Held>().and_then(|h| h.at(at)?.token.as_ref());
    let issue = matches!(token, Some(Token::Issue(_)));

    // With rows or without: an empty list is where the other one is wanted.
    // Claimed, since the same chord moves the model elsewhere.
    if issue && pressed(app, Shortcut::MentionKind, key, tx) {
        let prs = listing::lists_prs(app);
        listing::set_lists_prs(app, !prs, tx);
        return true;
    }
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

/// Escape shuts the menu and nothing else: not the text, nor a running turn.
pub fn escape(app: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    if key.key != Key::Escape || key.mods != Mods::NONE {
        return false;
    }
    let last = app.part::<Held>().and_then(|h| h.last.clone());
    let Some(at) = last.filter(|at| listing::on_screen(app, at) && menu::open(app, at).is_some()) else {
        return false;
    };
    let typed = app.part_mut::<Held>().typed(&at);
    if typed.repo_menu.take().is_some() {
        return true;
    }
    typed.dismissed = true;
    listing::sync(app, &at, tx);
    true
}
