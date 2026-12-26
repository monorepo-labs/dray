//! The screenshot key's row. A global chord, since a screenshot is taken from
//! whatever app is in front. Recorded like the Shortcuts tab's: click, press,
//! Escape backs out and Backspace leaves no chord at all.

use rune::{Cursor, El, Key, KeyEvent, Side, Tx, row, text};
use ui_base::kit::{Button, Size, Variant, focus_ring, kbd};
use ui_base::{App, icons::dray, icons::lucide, radius, type_};
use ui_settings_rows::SettingRow;

use super::capture::{DEFAULT, Mods, caps, decode, encode, from_press};
use super::{Island, pref, save};
use crate::rows::quiet;
use crate::{Os, os};

const PREF: &str = "island.captureKey";
const FIELD: &str = "island/capture";

fn record(app: &mut App, tx: &mut Tx) {
    let my = app.part_mut::<Island>();
    my.recording = true;
    my.refused = None;
    tx.focus(FIELD, false);
}

/// Takes one key while recording. Always claims it, or Escape would leave Settings.
pub fn take(app: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    if !app.part_mut::<Island>().recording {
        return false;
    }
    match key.key {
        Key::Escape => {}
        Key::Backspace => save(app, PREF, "none"),
        Key::Modifier { .. } => return true,
        _ => {
            let held = tx.mods();
            let mods = Mods {
                meta: held.logo,
                ctrl: held.ctrl,
                alt: held.alt,
                shift: held.shift,
            };
            let code = tx.physical_key().map(|code| format!("{code:?}")).unwrap_or_default();
            match from_press(&code, mods) {
                Ok(chord) => save(app, PREF, &encode(Some(chord))),
                Err(why) => {
                    app.part_mut::<Island>().refused = Some(why);
                    return true;
                }
            }
            app.part_mut::<Island>().refused = None;
        }
    }
    app.part_mut::<Island>().recording = false;
    true
}

/// The row. `taken`: the island could not register the chord, so pressing it does nothing.
pub fn draw(app: &App, taken: bool) -> El {
    let look = app.look();
    let c = &look.c;
    let (recording, refused) = app
        .part::<Island>()
        .map_or((false, None), |my| (my.recording, my.refused));
    let chord = decode(pref(app, PREF));
    let words = |words: String| text(words).font(type_::UI).color(c.muted_foreground);
    let shown = match chord {
        _ if recording => {
            let back = if os(app) == Os::Mac { "⌫" } else { "Backspace" };
            words(format!("Press a shortcut, {back} for none…"))
        }
        Some(chord) => row()
            .gap(4.0)
            .items_center()
            .children(caps(chord, os(app)).into_iter().map(|cap| kbd(look, cap))),
        None => words("Not set".into()),
    };
    let mut field = row()
        .key(FIELD)
        .role("button")
        .label("Screenshot key")
        .h(24.0)
        .px(4.0)
        .items_center()
        .radius(radius::MD)
        .cursor(Cursor::Pointer)
        .child(shown)
        .on_key(take)
        .on_focus_change(|app: &mut App, on: bool, _: &mut Tx| {
            if !on {
                app.part_mut::<Island>().recording = false;
            }
        })
        .on_press(record);
    if recording {
        field = field.fill(c.muted);
    }
    let reset = (encode(chord) != encode(Some(DEFAULT))).then(|| {
        Button::new("island/capture/reset")
            .name("Reset to default")
            .icon(&lucide::ROTATE_CCW)
            .variant(Variant::Ghost)
            .size(Size::IconXs)
            .build(look)
            .help("Reset to default")
            .help_side(Side::Left)
            .on_press(|app: &mut App, _: &mut Tx| save(app, PREF, &encode(Some(DEFAULT))))
    });
    let why = refused.or(taken.then_some("Another app already uses this shortcut. Pick another."));
    let mut line = SettingRow::new("island/capture/label", "Screenshot key")
        .icon(&dray::CAMERA)
        .on_label(record)
        .child(
            row()
                .gap(2.0)
                .items_center()
                .children(reset)
                .child(focus_ring(look, field)),
        );
    if let Some(why) = why {
        line = line.description(quiet(look, why).color(c.destructive));
    }
    line.build(look)
}
