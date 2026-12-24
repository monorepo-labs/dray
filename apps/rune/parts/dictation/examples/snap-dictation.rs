//! `./snap dictation`

use rune::{El, Tx, col, el, row, text};
use serde_json::{Value, json};
use ui_base::kit::{agent_beam, grow, shadows};
use ui_base::{App, Page, Place, fixture, radius, snapshot, type_};
use ui_dictation::recorder::{self, Recorder};

const KEY: &str = "idle";

/// The composer's card as ChatInput.tsx draws it, until that job's own is in.
fn card(app: &App) -> El {
    let look = app.look();
    let recording = app.part::<Recorder>().is_some_and(|r| r.beam().is_some());
    let prompt = if recording {
        ""
    } else {
        "Follow-up. @files. /skills. &tasks."
    };
    let field = row()
        .grow(1.0)
        .min_h(28.0)
        .items_center()
        .px(4.0)
        .child(text(prompt).font(type_::PROMPT).color(look.c.muted_foreground));
    let line = row()
        .items_center()
        .gap(4.0)
        .px(12.0)
        .py(12.0)
        .child(field)
        .child(grow())
        .children(app.draw(Place::ComposerSend(Some(KEY))));
    let shadow = match look.shadow("--shadow-composer") {
        own if !own.is_empty() => own,
        _ => look.shadow("--shadow-surface"),
    };
    let card = shadows(col(), shadow)
        .w_full()
        .radius(radius::XXL)
        .border(1.0, look.var("--edge-surface"))
        .fill(look.c.composer)
        // The web lays a card out inside its border.
        .padding(1.0)
        .child(
            col()
                .w_full()
                .children(app.draw(Place::ComposerGlow(Some(KEY))))
                .child(line),
        );
    row()
        .size(800.0, 200.0)
        .px(16.0)
        .items_center()
        .fill(look.c.background)
        .child(card)
}

fn scene(app: &mut App, answers: &[(&str, Value)], act: impl FnOnce(&mut App, &mut Tx)) {
    app.use_parts(&[&part_dictation::Dictation]);
    fixture::world(app);
    app.nav.page = Page::Task;
    app.nav.session = Some(KEY.into());
    app.answers(answers);
    act(app, &mut Tx::default());
    app.stage((800.0, 200.0), card);
}

/// Recording for 7 seconds, a voice this loud coming in.
fn record(app: &mut App, tx: &mut Tx, secs: u64, peak: f32) {
    recorder::toggle(app, tx);
    let state = app.part_mut::<Recorder>();
    state.secs = secs;
    state.hold_beam(peak);
}

const MIC: (&str, Value) = ("start_transcription", Value::Null);

fn stopped(app: &mut App, outcome: Value) {
    let answers = [MIC, ("stop_transcription", outcome), ("discard_recording", Value::Null)];
    scene(app, &answers, |app, tx| {
        recorder::toggle(app, tx);
        recorder::toggle(app, tx);
        // Its light has gone out by the time anyone looks.
        app.part_mut::<Recorder>().beam_out();
    });
}

fn main() {
    snapshot::run(&[
        ("idle", |app| scene(app, &[], |_, _| {})),
        ("recording", |app| {
            scene(app, &[MIC], |app, tx| record(app, tx, 7, 0.08))
        }),
        ("recording-quiet", |app| {
            scene(app, &[MIC], |app, tx| record(app, tx, 0, 0.0))
        }),
        ("recording-loud", |app| {
            scene(app, &[MIC], |app, tx| record(app, tx, 754, 1.0))
        }),
        ("armed", |app| {
            scene(app, &[MIC], |app, tx| {
                record(app, tx, 7, 0.02);
                recorder::escape(app, tx);
            });
        }),
        ("transcribing", |app| {
            scene(app, &[], |app, _| {
                app.part_mut::<Recorder>().phase = recorder::Phase::Transcribing;
            });
        }),
        ("failed", |app| {
            stopped(
                app,
                json!({ "kind": "failed", "value": { "message": "no", "audioPath": "/r/1.wav" } }),
            );
        }),
        ("again", |app| {
            stopped(
                app,
                json!({ "kind": "textKept", "value": { "text": "hi", "audioPath": "/r/1.wav" } }),
            );
        }),
        ("tab-beam", |app| {
            scene(app, &[], |_, _| {});
            app.stage((800.0, 200.0), |app| {
                let look = app.look();
                let tab = |key: &str, active, top| {
                    el().size(200.0, 28.0)
                        .radius(8.0)
                        .fill(look.c.card)
                        .child(agent_beam(look, key, active, top))
                };
                row()
                    .size(800.0, 200.0)
                    .center()
                    .gap(24.0)
                    .fill(look.c.background)
                    .child(tab("foot", true, false))
                    .child(tab("top", true, true))
                    .child(tab("off", false, false))
            });
        }),
    ]);
}
