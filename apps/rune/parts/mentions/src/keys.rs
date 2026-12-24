//! The keys an open menu takes from the composer.

use rune::{Key, KeyEvent, Mods, Tx};
use ui_base::{App, Shortcut, composer_field, pressed};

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
    let mods = key.mods;
    let command = mods.cmd || mods.ctrl;
    if len == 0 {
        // On a bare `#` the reader is still choosing, so Return must not send.
        let plain = key.key == Key::Enter && !command && !mods.alt && !mods.shift;
        return plain && bare_issue(app, at);
    }
    match key.key {
        Key::Down => menu::set_active(app, at, (active + 1) % len, tx),
        Key::Up => menu::set_active(app, at, (active + len - 1) % len, tx),
        Key::Tab => menu::pick(app, at, active, false, tx),
        Key::Enter if !command && !mods.alt => menu::pick(app, at, active, false, tx),
        _ => return false,
    }
    true
}

fn token<'a>(app: &'a App, at: &Composer) -> Option<&'a Token> {
    app.part::<Held>()?.at(at)?.token.as_ref()
}

/// Whether the menu at `at` is the `#` one.
fn lists_issues(app: &App, at: &Composer) -> bool {
    matches!(token(app, at), Some(Token::Issue(_)))
}

fn bare_issue(app: &App, at: &Composer) -> bool {
    matches!(token(app, at), Some(Token::Issue(span)) if span.query.is_empty())
}

/// The composer last typed in, while its menu is open.
fn open_at(app: &App) -> Option<Composer> {
    let last = app.part::<Held>()?.last.clone()?;
    (listing::on_screen(app, &last) && menu::open(app, &last).is_some()).then_some(last)
}

/// A key ahead of the shortcuts, while the prompt has the focus. Elsewhere it is
/// what it always is, the menu left open or not.
pub fn first(app: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    open_at(app)
        .is_some_and(|at| tx.focused() == Some(composer_field(at.as_deref()).as_str()) && in_issues(app, &at, key, tx))
}

/// What an open `#` menu takes from the shortcuts: ⇧Tab is the next model too,
/// and ⌘⏎ sends the queue.
pub fn in_issues(app: &mut App, at: &Composer, key: &KeyEvent, tx: &mut Tx) -> bool {
    if !lists_issues(app, at) {
        return false;
    }
    // With rows or without: an empty list is where the other one is wanted.
    if pressed(app, Shortcut::MentionKind, key, tx) {
        let prs = listing::lists_prs(app);
        listing::set_lists_prs(app, !prs, tx);
        return true;
    }
    let mods = key.mods;
    let open = menu::open(app, at).filter(|open| open.rows.len() > 0);
    match open.map(|open| open.active) {
        Some(active) if key.key == Key::Enter && (mods.cmd || mods.ctrl) && !mods.alt => {
            menu::pick(app, at, active, true, tx);
            true
        }
        _ => false,
    }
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
