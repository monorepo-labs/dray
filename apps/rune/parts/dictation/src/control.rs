//! `DictateControl.tsx`, in whichever of its shapes applies. Every one is 28px
//! high, or the composer would jump as the model starts and again as it ends.

use rune::{Beat, Easing, El, Icon, LoopSpec, Sequence, TextStyle, Tx, el, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Tip, Variant, shadows, spinner};
use ui_base::{App, Page, Shortcut, fade, hint, radius, type_};
use ui_dictation::recorder::{self, Phase, Recorder};

const H: f32 = 28.0;

/// `animate-rec-pulse`: 1.4s, down to 0.3 and back.
const PULSE: &[Beat] = &[
    Beat::new(0.0).opacity(1.0).easing(Easing::EASE_IN_OUT),
    Beat::new(0.7).opacity(0.3).easing(Easing::EASE_IN_OUT),
    Beat::new(1.4).opacity(1.0).easing(Easing::EASE_IN_OUT),
];

/// Round in a composer, and squarer in the Feed's box, whose corners are its own.
fn corner(app: &App) -> f32 {
    match app.nav.page {
        Page::Feed => radius::SM,
        _ => H / 2.0,
    }
}

pub fn draw(app: &App, composer: Option<&str>) -> El {
    let target = composer.map(str::to_string);
    let Some(state) = app.part::<Recorder>() else {
        return mic(app, target);
    };
    match state.phase {
        Phase::Transcribing => transcribing(app),
        Phase::Recording => recording(app, state),
        Phase::Idle if state.saved_audio.is_some() => controls()
            .child(show_recording(app))
            .child(retry(app))
            .child(mic(app, target)),
        // Words landed and their recording is kept: quiet, since the words in
        // the draft are the answer the reader most likely keeps.
        Phase::Idle if state.can_again(&target) => controls().child(again(app, target.clone())).child(mic(app, target)),
        Phase::Idle => mic(app, target),
    }
}

fn controls() -> El {
    row().key("dictation").h(H).items_center().gap(4.0)
}

fn ghost(app: &App, key: &str, name: &str, glyph: &'static Icon, tip: Tip) -> El {
    let button = Button::new(key)
        .name(name)
        .icon(glyph)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .muted()
        .build(app.look())
        .radius(corner(app));
    app.tip(key, button, tip)
}

/// The one of a row that carries the press the reader came for. Its glyph is
/// drawn at 2.5, over Lucide's 2.
fn filled(app: &App, key: &str, name: &str, glyph: &'static Icon, tip: Tip) -> El {
    let look = app.look();
    let glyph = icon(glyph, 16.0)
        .icon_stroke_scale(1.25)
        .color(look.c.button_primary_foreground);
    let button = Button::new(key)
        .name(name)
        .trailing(glyph)
        .size(Size::IconSm)
        .build(look)
        .radius(corner(app));
    app.tip(key, button, tip)
}

fn mic(app: &App, target: recorder::Target) -> El {
    let tip = Tip::new("Dictate").keys(hint(app, &[Shortcut::Dictate]));
    ghost(app, "dictation/mic", "Dictate", &lucide::MIC, tip)
        .on_press(move |app: &mut App, tx: &mut Tx| recorder::start(app, target.clone(), tx))
}

fn recording(app: &App, state: &Recorder) -> El {
    let look = app.look();
    let dot = el()
        .key("dictation/light")
        .size(8.0, 8.0)
        .radius(4.0)
        .fill(look.c.destructive)
        .looping(LoopSpec::sequence(Sequence::new(PULSE).repeating()));
    let timer = text(clock(state.secs))
        .font(TextStyle {
            features: "'tnum' 1",
            ..type_::UI
        })
        .color(look.c.muted_foreground);
    let light = row()
        .key("dictation/timer")
        .items_center()
        .gap(6.0)
        .px(4.0)
        .child(dot)
        .child(timer);
    let discard = if state.discard_armed {
        armed(app)
    } else {
        // Twice: the first press only arms it.
        let tip = Tip::new("Discard").keys(vec![vec!["esc".into(), "esc".into()]]);
        ghost(app, "dictation/discard", "Discard recording", &lucide::X, tip)
    };
    let name = "Stop and transcribe";
    let tip = Tip::new(name).keys(hint(app, &[Shortcut::Dictate]));
    let stop = filled(app, "dictation/stop", name, &lucide::CHECK, tip).on_press(|app: &mut App| recorder::stop(app));
    controls()
        .child(light)
        .child(discard.on_press(|app: &mut App, tx: &mut Tx| recorder::cancel(app, tx)))
        .child(stop)
}

/// A first Esc landed. Recording carries on, and it settles back after 3s.
fn armed(app: &App) -> El {
    let look = app.look();
    let red = look.c.destructive;
    let cap = row()
        .h(20.0)
        .min_w(20.0)
        .px(6.0)
        .center()
        .radius(10.0)
        .fill(fade(red, 0.15))
        .child(text("Esc").font(type_::medium(type_::XS)).color(red));
    let label = row()
        .items_center()
        .gap(6.0)
        .child(text("Discard").font(type_::medium(type_::UI)).color(red))
        .child(cap);
    Button::new("dictation/discard-armed")
        .name("Discard recording")
        .trailing(label)
        .variant(Variant::Destructive)
        .size(Size::Sm)
        .build(look)
        // Its padding and the button's own clear border.
        .pl(11.0)
        .pr(4.0)
        .radius(corner(app))
}

/// The stop button again, its tick a spinner: the app is working on what was
/// asked. Not a disabled button, which would dim for under a second.
fn transcribing(app: &App) -> El {
    let look = app.look();
    shadows(row(), look.shadow("--shadow-button"))
        .key("dictation/working")
        .role("status")
        .label("Transcribing")
        .size(H, H)
        .center()
        .radius(corner(app))
        .fill(look.c.button_primary)
        .child(spinner(16.0, look.c.button_primary_foreground).a11y_hidden())
}

fn again(app: &App, target: recorder::Target) -> El {
    let name = "Transcribe the last recording again";
    ghost(
        app,
        "dictation/again",
        name,
        &lucide::ROTATE_CCW,
        Tip::new("Transcribe again"),
    )
    .on_press(move |app: &mut App, tx: &mut Tx| recorder::again(app, target.clone(), tx))
}

fn retry(app: &App) -> El {
    let name = "Transcribe the recording again";
    filled(
        app,
        "dictation/retry",
        name,
        &lucide::ROTATE_CCW,
        Tip::new("Transcribe again"),
    )
    .on_press(|app: &mut App, tx: &mut Tx| recorder::retry(app, tx))
}

/// Shows it in its folder: whoever asks for the file wants to keep it or send it on.
fn show_recording(app: &App) -> El {
    let name = "Show the recording";
    ghost(app, "dictation/show", name, &lucide::FOLDER_OPEN, Tip::new(name)).on_press(|app: &mut App, tx: &mut Tx| {
        let path = app.part::<Recorder>().and_then(|r| r.saved_audio.clone());
        if let Some(Err(e)) = path.map(|path| tx.reveal_path(path)) {
            log::warn!("could not show the recording: {e:?}");
        }
    })
}

fn clock(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::clock;

    #[test]
    fn the_timer_counts_minutes_past_the_hour() {
        assert_eq!(
            [0, 9, 60, 754, 3600].map(clock),
            ["0:00", "0:09", "1:00", "12:34", "60:00"]
        );
    }
}
