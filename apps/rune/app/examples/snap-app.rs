//! `./snap app`: the whole window, every part in it, on a made-up world.

use ui_base::rune::Tx;
use ui_base::{Action, App, Page, Value, json, snapshot};
use ui_dictation::recorder::{self, Phase, Recorder};

#[path = "../src/emulator.rs"]
mod emulator;
#[path = "../src/parts.rs"]
mod parts;
#[path = "../src/world.rs"]
mod world;

/// Past setup and the sign-in gate, which stand over the window from the start.
fn chat(app: &mut App) {
    app.prefs.set("dray.onboarded", "1");
    app.prefs.set("dray.signInSkipped", "1");
    world::fill(app);
}

/// Settings' MCP tab as `user` sees it, with the first `count` of the fixture's assistants.
fn mcp(app: &mut App, user: Value, count: usize) {
    chat(app);
    let held = include_str!("../../parts/assistants/fixtures/assistants.json");
    let mut held: Value = serde_json::from_str(held).expect("the fixture is JSON");
    held["assistants"].as_array_mut().expect("a list").truncate(count);
    app.answers(&[
        ("account_state", json!({ "user": user })),
        ("org_link_state", json!({ "linked": null })),
        ("mcp_assistants", held),
    ]);
    app.act(Action::OpenSettings("mcp"), &mut Tx::default());
}

fn ada() -> Value {
    json!({ "id": "u1", "name": "Ada Lovelace", "email": "ada@example.com", "providers": ["github"] })
}

/// Dictating a new task with a voice this loud coming in, the holiday scene at rest
/// or turned off.
fn voice(app: &mut App, scene: bool, peak: f32) {
    chat(app);
    if let Ok(mode) = std::env::var("DRAY_UI_MODE") {
        app.prefs.set("ade.mode", mode);
    }
    app.prefs.set("dray.pretendHoliday", true);
    app.prefs.set("dray.holidayMoves", true);
    ui_base::holiday::set_mode(app, scene);
    let (seconds, cursor) = (22.0, |_| None);
    part_holiday::pose(app, part_holiday::Moment { seconds, cursor });
    app.answers(&[("start_transcription", Value::Null)]);
    let tx = &mut Tx::default();
    app.act(Action::Go(Page::NewTask), tx);
    recorder::toggle(app, tx);
    app.part_mut::<Recorder>().hold_beam(peak);
}

/// The words landed `DRAY_LANDED` seconds ago.
fn landed(app: &mut App, scene: bool) {
    const WORDS: &str = "Add a wave of light after dictation on the new task page. It starts at the bottom edge \
        and sweeps up the whole page once, and the words come in behind it, line by line, in the \
        colours of the glow before they settle.";
    voice(app, scene, 0.0);
    let recorder = app.part_mut::<Recorder>();
    recorder.beam_out();
    recorder.phase = Phase::Idle;
    ui_base::landing::land(app, None, WORDS);
    let tx = &mut Tx::default();
    let (composer, text) = (None, WORDS.into());
    app.act(Action::AppendDraft { composer, text }, tx);
    let at = std::env::var("DRAY_LANDED").ok().and_then(|at| at.parse().ok());
    if let Some(landing) = ui_base::landing::landing(app) {
        landing.now.set(at.unwrap_or(0.4));
    }
}

fn main() {
    // SAFETY: nothing else runs yet.
    unsafe { std::env::set_var("VITE_DRAY_SIGN_IN", "1") };
    snapshot::run(&[
        ("chat", chat),
        ("mcp", |app| mcp(app, ada(), 2)),
        ("mcp-none", |app| mcp(app, ada(), 0)),
        ("mcp-signed-out", |app| mcp(app, Value::Null, 0)),
        ("voice-new-task-quiet", |app| voice(app, false, 0.0)),
        ("voice-new-task", |app| voice(app, false, 0.08)),
        ("voice-new-task-loud", |app| voice(app, false, 1.0)),
        ("voice-landed", |app| landed(app, false)),
        ("voice-holiday-landed", |app| landed(app, true)),
        ("voice-holiday-quiet", |app| voice(app, true, 0.0)),
        ("voice-holiday", |app| voice(app, true, 0.08)),
        ("voice-holiday-loud", |app| voice(app, true, 1.0)),
    ]);
}
