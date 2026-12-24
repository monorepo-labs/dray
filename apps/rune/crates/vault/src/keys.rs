//! `lib/secretKeys.ts`: keeps the keyboard in a passphrase or secret field
//! through a try, and ends typing in one with the field.

use std::time::{Duration, Instant};

use rune::{El, Key, KeyEvent, PointerButton, PointerEvent, Tx};
use ui_base::App;

/// How long after the last key the reader may still be typing: a pause between
/// characters, or, past an Enter, what was typed ahead of the answer.
const PAUSE: Duration = Duration::from_millis(2000);
const PAUSE_AFTER_ENTER: Duration = Duration::from_millis(500);

/// Typing under way in a secret field: when its last key came, and whether
/// that key was Enter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Typing {
    pub at: Instant,
    pub sent: bool,
}

/// Where a key lands: in a secret field, or somewhere else, with the last such
/// field gone or still there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Where {
    Field,
    Gone,
    Elsewhere,
}

enum Kind {
    Text,
    Send,
    Leave,
    /// A modifier on its own.
    None,
}

fn kind_of(e: &KeyEvent) -> Kind {
    let mods = e.mods;
    // How Windows reports a character typed with AltGr.
    let alt_gr = !cfg!(target_os = "macos") && matches!(e.key, Key::Text(_)) && mods.cmd && mods.alt;
    let command = (mods.cmd || mods.ctrl || mods.logo) && !alt_gr;
    match &e.key {
        Key::Modifier { .. } | Key::CapsLock => Kind::None,
        Key::Command('v') if !mods.alt => Kind::Text,
        _ if command => Kind::Leave,
        Key::Enter => Kind::Send,
        Key::Text(_) | Key::Backspace | Key::Delete => Kind::Text,
        _ => Kind::Leave,
    }
}

/// The typing under way after a key at `now`, and whether that key is dropped,
/// as one that goes on with typing whose field has closed is.
pub(crate) fn after_key(typing: Option<Typing>, e: &KeyEvent, at: Where, now: Instant) -> (Option<Typing>, bool) {
    let sent = match kind_of(e) {
        Kind::None => return (typing, false),
        Kind::Leave => return (None, false),
        _ if at == Where::Elsewhere => return (None, false),
        Kind::Send => true,
        Kind::Text => false,
    };
    let next = Some(Typing { at: now, sent });
    if at == Where::Field {
        return (next, false);
    }
    let live = typing.is_some_and(|t| now - t.at < if t.sent { PAUSE_AFTER_ENTER } else { PAUSE });
    if live { (next, true) } else { (None, false) }
}

/// The secret field last focused, which a form's button hands the caret back to.
#[derive(Default)]
struct Recent {
    key: String,
    focused: bool,
    gone: bool,
    /// Its focus went with no press or key to move it, as a field's does when it
    /// closes. Rune says that a little ahead of the unmount, and keys come between.
    lost: bool,
}

#[derive(Default)]
struct Guard {
    typing: Option<Typing>,
    recent: Option<Recent>,
    /// The press now heard is on the focused field's own form.
    kept: bool,
    /// A press came after the last key.
    pressed: bool,
}

impl Guard {
    fn recent(&mut self, key: &str) -> Option<&mut Recent> {
        self.recent.as_mut().filter(|r| r.key == key)
    }

    /// The reader's own press may move the caret, before this or after it.
    fn press(&mut self) {
        self.pressed = true;
        if let Some(recent) = &mut self.recent {
            recent.lost = false;
        }
    }
}

/// Marks `field`, keyed `key`, as one a passphrase or a secret value is typed
/// into. Typing under way in it ends with it.
pub fn secret_field(key: &str, field: El) -> El {
    let (own, gone) = (key.to_string(), key.to_string());
    field
        .chain_on_focus_change(move |app: &mut App, focused, _: &mut Tx| {
            let guard = app.part_mut::<Guard>();
            if focused {
                guard.recent = Some(Recent {
                    key: own.clone(),
                    focused: true,
                    gone: false,
                    lost: false,
                });
                return;
            }
            let lost = guard.typing.is_some() && !guard.pressed;
            if let Some(recent) = guard.recent(&own) {
                (recent.focused, recent.lost) = (false, lost);
            }
        })
        .on_input_press(|app: &mut App, _, _: &mut Tx| {
            app.part_mut::<Guard>().typing = None;
            false
        })
        .on_unmount(move |app: &mut App, _: &mut Tx| {
            let guard = app.part_mut::<Guard>();
            // An open dialog keeps the window from hearing the press that set this.
            guard.kept = false;
            if let Some(recent) = guard.recent(&gone) {
                (recent.focused, recent.gone) = (false, true);
            }
        })
}

/// A form around the secret fields keyed `fields`: while one of them has focus,
/// a press anywhere on the form but another text field leaves it there. A
/// button still gets its press.
pub fn secret_form(app: &App, form: El, fields: &[String]) -> El {
    let recent = app.part::<Guard>().and_then(|g| g.recent.as_ref());
    if !recent.is_some_and(|r| r.focused && fields.contains(&r.key)) {
        return form;
    }
    let on_form = |p: &PointerEvent| (0.0..=p.w).contains(&p.x) && (0.0..=p.h).contains(&p.y);
    form.keeps_text_selection()
        // Rune blurs on a press that lands on nothing, as a card's blank fill is
        // until it hears one. This hears it and takes no Tab stop, as `on_press` would.
        .on_double_press(|_: &mut App, _: &mut Tx| ())
        .on_any_press(move |app: &mut App, _: PointerButton, p: PointerEvent, tx: &mut Tx| {
            let guard = app.part_mut::<Guard>();
            guard.press();
            guard.kept = on_form(&p);
            if !guard.kept {
                guard.typing = None;
            }
            tx.live_only();
        })
}

/// Puts the caret back in one of a form's `fields`, given in their order on
/// screen, where a press on its button took it: that button is disabled for the
/// try, and focus would go nowhere.
pub fn keep_caret(app: &App, fields: &[String], tx: &mut Tx) {
    if tx.text_focused() {
        return;
    }
    let recent = app.part::<Guard>().and_then(|g| g.recent.as_ref());
    let recent = recent.filter(|r| !r.gone && fields.contains(&r.key)).map(|r| &r.key);
    if let Some(key) = recent.or(fields.last()) {
        tx.focus(key.clone(), true);
    }
}

/// Whether `key` is dropped, as the rest of what was typed in a field that has
/// closed: a card can go mid-word, answered from another device or by the try
/// before. So is one for a field held while its value is sent: it is the field's
/// own. Ask it of every key, ahead of everything else that hears one.
pub fn ends_with_field(app: &mut App, key: &KeyEvent, tx: &Tx) -> bool {
    let guard = app.part_mut::<Guard>();
    let at = match &guard.recent {
        Some(r) if !r.gone && tx.focused() == Some(r.key.as_str()) => Where::Field,
        Some(r) if !r.gone && !r.lost => Where::Elsewhere,
        _ => Where::Gone,
    };
    guard.pressed = false;
    let (typing, drop) = after_key(guard.typing, key, at, Instant::now());
    guard.typing = typing;
    let held = at == Where::Field && !tx.text_focused();
    drop || held && matches!(kind_of(key), Kind::Text)
}

/// A press anywhere but on the focused field's own form is the reader moving
/// on. The form hears it first, being inside `window`.
pub(crate) fn hears(window: El) -> El {
    window.on_any_press(|app: &mut App, _: PointerButton, _: PointerEvent, tx: &mut Tx| {
        let guard = app.part_mut::<Guard>();
        guard.press();
        if !std::mem::take(&mut guard.kept) {
            guard.typing = None;
        }
        tx.live_only();
    })
}

#[cfg(test)]
mod tests {
    use rune::{Mods, Runtime, TextEdit, TextStyle, col, el, text_input};

    use super::*;

    const NONE: Mods = Mods::NONE;
    const PRIMARY: Mods = Mods { cmd: true, ..NONE };

    fn key(key: Key, mods: Mods) -> KeyEvent {
        KeyEvent { key, mods }
    }

    fn text(s: &str) -> KeyEvent {
        key(Key::Text(s.into()), NONE)
    }

    /// A clock whose `at` counts milliseconds, as React's cases do.
    struct Clock(Instant);

    impl Clock {
        fn at(&self, ms: u64) -> Instant {
            self.0 + Duration::from_millis(ms)
        }

        fn typing(&self, ms: u64, sent: bool) -> Option<Typing> {
            Some(Typing { at: self.at(ms), sent })
        }

        fn dropped(&self, typing: Option<Typing>, e: &KeyEvent, ms: u64) -> bool {
            after_key(typing, e, Where::Gone, self.at(ms)).1
        }
    }

    fn clock() -> (Clock, Option<Typing>, Option<Typing>) {
        let c = Clock(Instant::now());
        let (typed, sent) = (c.typing(1000, false), c.typing(1000, true));
        (c, typed, sent)
    }

    #[test]
    fn leaves_every_key_in_a_secret_field_alone() {
        let (c, typed, sent) = clock();
        assert_eq!(after_key(None, &text("a"), Where::Field, c.at(1000)), (typed, false));
        let enter = key(Key::Enter, NONE);
        assert_eq!(after_key(typed, &enter, Where::Field, c.at(1000)), (sent, false));
    }

    #[test]
    fn drops_what_is_typed_on_after_the_field_closed_until_a_pause() {
        let (c, typed, _) = clock();
        let first = after_key(typed, &text("b"), Where::Gone, c.at(2500));
        assert_eq!(first, (c.typing(2500, false), true));
        let enter = after_key(first.0, &key(Key::Enter, NONE), Where::Gone, c.at(4000));
        assert_eq!(enter, (c.typing(4000, true), true));
        assert_eq!(after_key(typed, &text("b"), Where::Gone, c.at(3000)), (None, false));
    }

    #[test]
    fn drops_a_space_a_shifted_key_and_a_paste_as_well() {
        let (c, typed, _) = clock();
        let alt_gr = Mods {
            ctrl: true,
            alt: true,
            ..PRIMARY
        };
        for e in [
            text(" "),
            key(Key::Text("A".into()), Mods::SHIFT),
            key(Key::Text("@".into()), alt_gr),
            key(Key::Command('v'), PRIMARY),
            key(Key::Command('v'), Mods { ctrl: true, ..PRIMARY }),
        ] {
            assert!(c.dropped(typed, &e, 1100), "{e:?}");
        }
    }

    #[test]
    fn lets_a_message_start_soon_after_the_enter_that_answered_the_card() {
        let (c, _, sent) = clock();
        assert!(c.dropped(sent, &text("h"), 1400));
        assert!(!c.dropped(sent, &text("h"), 1500));
    }

    #[test]
    fn steps_aside_once_the_reader_moves_on() {
        let (c, typed, _) = clock();
        let now = c.at(1100);
        let palette = key(Key::Command('k'), PRIMARY);
        assert_eq!(after_key(typed, &key(Key::Tab, NONE), Where::Field, now).0, None);
        assert_eq!(after_key(typed, &palette, Where::Field, now).0, None);
        assert_eq!(after_key(typed, &palette, Where::Gone, now), (None, false));
        assert_eq!(after_key(typed, &text("b"), Where::Elsewhere, now), (None, false));
        assert!(!after_key(None, &text("b"), Where::Gone, now).1);
    }

    #[derive(Default)]
    struct Page {
        open: bool,
        secret: TextEdit,
        message: TextEdit,
        name: TextEdit,
    }

    /// A composer under a dialog that asks for a secret.
    fn page(app: &App) -> El {
        let blank = Page::default();
        let mine = app.part::<Page>().unwrap_or(&blank);
        let style = TextStyle::new(14.0, 400.0);
        let composer = text_input(&mine.message, style)
            .key("composer")
            .size(200.0, 30.0)
            .on_edit(|app: &mut App| &mut app.part_mut::<Page>().message);
        let dialog = mine.open.then(|| {
            let field = text_input(&mine.secret, style)
                .key("secret")
                .size(200.0, 30.0)
                .on_edit(|app: &mut App| &mut app.part_mut::<Page>().secret);
            let save = el().key("save").size(60.0, 20.0).on_press(|_: &mut App, _: &mut Tx| ());
            let name = text_input(&mine.name, style)
                .key("name")
                .size(200.0, 30.0)
                .on_edit(|app: &mut App| &mut app.part_mut::<Page>().name);
            let form = col().child(name).child(secret_field("secret", field)).child(save);
            col()
                .absolute(0.0, 100.0)
                .size(300.0, 150.0)
                .modal(true, |_: &mut App| ())
                .child(secret_form(app, form, &["secret".into()]))
                .child(
                    el().key("cross")
                        .size(20.0, 20.0)
                        .on_press(|_: &mut App, _: &mut Tx| ()),
                )
        });
        hears(col().size(400.0, 300.0).child(composer).children(dialog))
    }

    fn click(rt: &mut Runtime<App>, key: &str) {
        rt.click(key);
        rt.frame(0.1);
        rt.frame(0.1);
    }

    fn typed_in_dialog() -> Runtime<App> {
        let mut app = App::with_parts(&[]);
        app.part_mut::<Page>().open = true;
        app.stage((400.0, 300.0), page);
        let mut rt = ui_base::offscreen(app);
        rt.frame(0.1);
        click(&mut rt, "secret");
        assert!(!dropped(&mut rt));
        rt
    }

    fn dropped(rt: &mut Runtime<App>) -> bool {
        let mut dropped = false;
        rt.update(|app, tx| dropped = ends_with_field(app, &text("a"), tx));
        dropped
    }

    fn close(rt: &mut Runtime<App>) {
        rt.update(|app, _| app.part_mut::<Page>().open = false);
        rt.frame(0.1);
        rt.frame(0.1);
    }

    #[test]
    fn a_message_starts_at_once_after_a_dialogs_own_button_closed_it() {
        let mut rt = typed_in_dialog();
        click(&mut rt, "save");
        close(&mut rt);
        assert!(dropped(&mut rt), "still typing the secret");
        click(&mut rt, "composer");
        assert!(!dropped(&mut rt), "a press on the composer ends it");
    }

    #[test]
    fn a_field_that_loses_focus_mid_word_has_closed_before_it_says_so() {
        let mut rt = typed_in_dialog();
        rt.update(|_, tx| tx.blur());
        rt.frame(0.1);
        assert!(rt.find("secret").is_some(), "no unmount yet");
        assert!(dropped(&mut rt) && dropped(&mut rt));
        rt.update(|_, tx| tx.focus("composer", false));
        rt.frame(0.1);
        assert!(dropped(&mut rt), "wherever the caret went");
        click(&mut rt, "secret");
        assert!(!dropped(&mut rt), "back in it, it is typed in");
    }

    #[test]
    fn a_press_that_moves_the_caret_ends_typing() {
        let mut rt = typed_in_dialog();
        click(&mut rt, "name");
        assert!(!dropped(&mut rt));
    }

    #[test]
    fn a_press_off_the_form_inside_a_dialog_ends_typing() {
        let mut rt = typed_in_dialog();
        click(&mut rt, "cross");
        close(&mut rt);
        assert!(!dropped(&mut rt));
    }

    #[test]
    fn reads_a_modifier_on_its_own_as_no_key_at_all() {
        let (c, typed, _) = clock();
        let shift = Key::Modifier {
            modifier: rune::Modifier::ShiftLeft,
            pressed: true,
        };
        let shift = key(shift, Mods::SHIFT);
        assert_eq!(after_key(typed, &shift, Where::Gone, c.at(1100)), (typed, false));
    }
}
