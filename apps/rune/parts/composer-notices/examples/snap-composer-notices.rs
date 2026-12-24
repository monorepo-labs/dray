//! `./snap composer-notices`

use part_composer_notices::{Away, Boat, Failure, Notices, Phase, Server, Status, Step};
use rune::{El, col, text};
use ui_base::store::fixture::event_json;
use ui_base::{App, Page, Place, Value, fixture, json, snapshot, type_};

/// Puts the app in a state, and answers whose composer it is: a session's, or
/// the new task's.
type Setup = fn(&mut App) -> Option<&'static str>;

const IDLE: Option<&str> = Some("idle");
const REFUSED: &str = "fatal: could not read from remote repository, please make sure you have the correct access rights and the repository exists.";

/// As git says it: several lines, and a word longer than the row.
const LINES: &str = "Couldn't clone ada/site onto its cloud machine: Cloning into '/home/ada/projects/clients/2026/a-very-long-folder-name-that-goes-on/and-another-one-inside-it/and-a-third/site'...\nfatal: unable to access the repository\nfatal: early EOF";

const SCENES: &[(&str, Setup)] = &[
    ("offline", |app| {
        remote(app, |s| s.error = Some("could not reach ws://vps: IO error".into()))
    }),
    ("offline-connecting", |app| {
        remote(app, |s| s.status = Status::Connecting)
    }),
    ("offline-off", |app| remote(app, |s| s.on = false)),
    ("offline-silent", |app| remote(app, |_| {})),
    ("offline-network", |app| {
        away(app).offline = true;
        remote(app, |_| {})
    }),
    ("asleep", |app| remote(app, |s| s.boat = boat(Phase::Stopped, None))),
    ("asleep-note", |app| {
        remote(app, |s| s.boat = boat(Phase::Stopped, Some(REFUSED)))
    }),
    ("asleep-waking", |app| {
        remote(app, |s| s.boat = boat(Phase::Resuming, None))
    }),
    ("missing", |app| new_task(app, "codex")),
    ("missing-guide", |app| new_task(app, "fx")),
    ("missing-gone", |app| new_task(app, "acp:gone")),
    ("login", |app| logged_out(app, "claude_code")),
    ("login-hint", |app| logged_out(app, "pi")),
    ("login-failed", |app| {
        app.part_mut::<Notices>().shown.login_error = Some(
            "Couldn't open a terminal: none was found on this machine, so run the command in one of your own.".into(),
        );
        logged_out(app, "claude_code")
    }),
    ("acp-terminal", |app| new_task(app, "acp:cursor")),
    ("acp-agent", |app| new_task(app, "acp:gemini")),
    ("acp-none", |app| new_task(app, "acp:mute")),
    ("cloud-starting", |app| {
        away(app).placing = Some(Step::Starting);
        None
    }),
    ("cloud-cloning", |app| {
        away(app).placing = Some(Step::Cloning);
        away(app).provider = Some("Boat".into());
        None
    }),
    ("cloud-failed", |app| {
        failed(app, "Couldn't start the cloud machine: no machine is free")
    }),
    ("cloud-failed-long", |app| {
        failed(
            app,
            &format!("Couldn't clone ada/site onto its cloud machine: {REFUSED}"),
        )
    }),
    ("cloud-failed-lines", |app| failed(app, LINES)),
    ("cloud-setup", |app| {
        away(app).cloud_task = true;
        away(app).unbuilt = Some("ada/site".into());
        None
    }),
    ("moving", |app| {
        let to = serde_json::from_value(json!("claude_code")).expect("a harness");
        app.store.picked.insert("idle".into(), to);
        patch(app, json!({ "harness": "pi" }))
    }),
    ("continue", |app| {
        patch(app, json!({ "continueAt": "2026-01-01T15:01:00Z" }))
    }),
    ("continue-tomorrow", |app| {
        patch(app, json!({ "continueAt": "2026-01-02T15:01:00Z" }))
    }),
    ("continue-off", |app| {
        patch(
            app,
            json!({ "continueAt": "2026-01-01T15:01:00Z", "continueOff": true }),
        )
    }),
];

fn away(app: &mut App) -> &mut Away {
    &mut app.part_mut::<Notices>().away
}

fn boat(phase: Phase, note: Option<&str>) -> Option<Boat> {
    let note = note.map(str::to_string);
    Some(Boat { phase, note })
}

fn remote(app: &mut App, change: fn(&mut Server)) -> Option<&'static str> {
    let mut server = Server {
        id: "local".into(),
        name: "vps".into(),
        on: true,
        status: Status::Disconnected,
        error: None,
        boat: None,
        cloud: false,
        cloud_bot: false,
    };
    change(&mut server);
    away(app).servers = vec![server];
    IDLE
}

fn failed(app: &mut App, message: &str) -> Option<&'static str> {
    away(app).failure = Some(Failure {
        session: None,
        message: message.into(),
    });
    None
}

fn new_task(app: &mut App, harness: &str) -> Option<&'static str> {
    app.store.controls.harness = serde_json::from_value(json!(harness)).expect("an agent");
    None
}

fn patch(app: &mut App, more: Value) -> Option<&'static str> {
    let mut item = serde_json::to_value(app.store.session("idle")).expect("an entry");
    let fields = more.as_object().expect("an object").clone();
    item.as_object_mut().expect("an object").extend(fields);
    app.store.event("session_changed", &item);
    IDLE
}

fn logged_out(app: &mut App, harness: &str) -> Option<&'static str> {
    app.store.open("idle");
    let turn = json!({ "type": "turn_completed", "status": "error", "authFailed": true });
    app.store.event("agent_event", &event_json("idle", "t1", 1, turn));
    patch(app, json!({ "harness": harness }))
}

fn setup(name: &str, app: &mut App) {
    app.use_parts(&[&part_composer_notices::ComposerNotices]);
    fixture::world(app);
    let agents = serde_json::from_str(include_str!("../fixtures/agents.json")).expect("the fixture");
    app.store.land_agents(agents);
    let (_, put) = SCENES.iter().find(|(n, _)| *n == name).expect("a scene");
    let session = put(app);
    app.nav.session = session.map(str::to_string);
    app.nav.page = session.map_or(Page::NewTask, |_| Page::Task);
}

/// One notice alone, on the stage's own app, so a script's presses reach it.
fn one(name: &str, app: &mut App) {
    setup(name, app);
    app.stage((800.0, 120.0), |app| {
        page(app).children(app.draw_all(Place::AboveComposer(app.nav.session.as_deref())))
    });
}

fn page(app: &App) -> El {
    col().w_full().h_full().pt(8.0).fill(app.look().sheet())
}

/// Leaves out the one whose tooltip would lie over its neighbour, and the one
/// React can't draw beside a machine that is offline alone.
fn together() -> impl Iterator<Item = &'static (&'static str, Setup)> {
    let alone = ["login-failed", "offline-network"];
    SCENES.iter().filter(move |(name, _)| !alone.contains(name))
}

/// Every notice on one page, each drawn by an app of its own.
fn all(app: &App) -> El {
    let look = app.look();
    page(app).children(together().map(|(name, _)| {
        let mut own = App::bare();
        if let Some(mode) = app.prefs.str("ade.mode") {
            own.prefs.set("ade.mode", mode);
        }
        own.set_palette(look.palette);
        setup(name, &mut own);
        let note = text(*name).font(type_::TINY).color(look.c.muted_foreground);
        col()
            .key(*name)
            .w_full()
            .child(col().pl(20.0).child(note))
            .children(own.draw_all(Place::AboveComposer(own.nav.session.as_deref())))
    }))
}

macro_rules! scenes {
    ($($name:literal)*) => {
        &[
            ("all", |app| {
                app.use_parts(&[&part_composer_notices::ComposerNotices]);
                app.stage((800.0, 1500.0), all);
            }),
            $(($name, |app| one($name, app))),*
        ]
    };
}

fn main() {
    snapshot::run(scenes![
        "offline" "offline-connecting" "offline-network" "asleep-note" "missing" "missing-guide" "login" "login-hint" "login-failed"
        "acp-terminal" "acp-none" "cloud-failed" "cloud-failed-long" "cloud-failed-lines" "cloud-setup" "continue" "continue-off"
    ]);
}
