//! `./snap settings-extras`: each tab as the settings page frames it, its title
//! row above and its column 576px wide.

use std::pin::Pin;
use std::sync::Arc;

use part_settings_extras::changelog::{self, Changelog};
use part_settings_extras::import;
use part_settings_extras::island::Island;
use part_settings_extras::labs::{self, Labs};
use part_settings_extras::{Os, SettingsExtras};
use rune::{El, TextStyle, col, el, row, text};
use ui_base::cloud::{Host, Server, ServerStatus};
use ui_base::kit::At;
use ui_base::{App, Place, Reply, Value, WindowFacts, fixture, json, snapshot};
use ui_settings_rows::{Heading, with_heading};

const IMPORT: &str = include_str!("../fixtures/import.json");
const CHANGELOG: &str = include_str!("../fixtures/changelog.json");
const PICTURE: &[u8] = include_bytes!("../fixtures/picture.png");

fn main() {
    snapshot::run(&[
        ("import", |app| importing(app, &[])),
        ("import-loading", |app| {
            app.use_parts(&[&Held]);
            app.stage((640.0, 480.0), |app| page(app, "import", "Import"));
        }),
        ("import-empty", |app| {
            start(app, &[("import_scan", json!([]))]);
            app.stage((640.0, 440.0), |app| page(app, "import", "Import"));
        }),
        ("import-failed", |app| {
            importing(app, &[]);
            hold(app);
            import::run(app);
        }),
        ("import-done", |app| {
            let done = json!({ "imported": 3, "projects": [], "missing": ["notes", "old-site"] });
            importing(app, &[("import_sessions", done)]);
            hold(app);
            import::toggle(app, "/home/ada/site");
            import::run(app);
        }),
        ("changelog", |app| {
            changelog(app);
            changelog::add_picture(app, "https://example.com/picture.png", PICTURE.to_vec());
        }),
        ("changelog-beta", |app| {
            changelog(app);
            app.prefs.set("ade.updateChannel", "beta");
            changelog::add_picture(app, "https://example.com/picture.png", PICTURE.to_vec());
        }),
        ("changelog-lost", |app| {
            changelog(app);
            changelog::add_picture(app, "https://example.com/picture.png", b"no picture".to_vec());
        }),
        ("changelog-loading", |app| {
            start(app, &[]);
            app.stage((640.0, 160.0), |app| page(app, "changelog", "Changelog"));
        }),
        ("changelog-failed", |app| {
            start(app, &[]);
            app.part_mut::<Changelog>().failed = true;
            app.stage((640.0, 160.0), |app| page(app, "changelog", "Changelog"));
        }),
        ("island", |app| {
            island(app, json!({}));
            app.stage((640.0, 700.0), |app| page(app, "island", "Island"));
        }),
        ("island-menu", |app| {
            island(app, json!({}));
            app.stage((640.0, 700.0), |app| page(app, "island", "Island"));
            app.open_menu("island/key", At::Key("island/key".into(), rune::Side::Bottom));
        }),
        ("island-mac", |app| {
            island(
                app,
                json!({
                    "island.captureTaken": "1", "island.captureKey": "1 6144", "island.placement": "bottom",
                    "island.mode": "compact", "island.hold": "on", "island.tap": "double", "island.transcript": "hidden",
                }),
            );
            mac(app);
        }),
        ("island-recording", |app| {
            island(app, json!({}));
            mac(app);
            app.part_mut::<Island>().recording = true;
            app.part_mut::<Island>().refused = Some("Hold ⌘, ⌃ or ⌥.");
        }),
        ("labs", |app| labs(app, "missing", "off")),
        ("labs-downloading", |app| labs(app, "downloading", "on")),
        ("labs-failed", |app| labs(app, "failed", "on")),
        ("labs-ready", |app| {
            labs(app, "ready", "on");
            *app.part_mut::<Os>() = Os::Mac;
        }),
        ("labs-voices", |app| {
            labs(app, "ready", "on");
            app.part_mut::<Labs>().shown = Some((labs::Accent::Uk, labs::Gender::Female));
            app.stage((640.0, 640.0), |app| page(app, "labs", "Labs"));
            app.open_menu("labs/voices", At::Key("labs/voices".into(), rune::Side::Bottom));
        }),
        ("labs-delete", |app| {
            labs(app, "ready", "on");
            app.part_mut::<Labs>().asking = true;
            app.stage((1200.0, 800.0), |app| page(app, "labs", "Labs"));
        }),
        ("breaks", |app| {
            start(app, &[]);
            app.stage((640.0, 560.0), |app| page(app, "breaks", "Breaks"));
        }),
        ("breaks-last", |app| {
            start(app, &[]);
            let off = ["Twist", "Pull-ups", "Side bend", "Walk", "Squats"];
            app.prefs
                .set("ade.breakReminder", json!({ "on": false, "minutes": 30, "off": off }));
            app.stage((640.0, 560.0), |app| page(app, "breaks", "Breaks"));
        }),
    ]);
}

/// Import with nobody telling it that it arrived: as a first frame draws it, or
/// as a scene left it.
struct Held;

impl ui_base::Part for Held {
    fn id(&self) -> &'static str {
        "held"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::SettingsTab("import") => Some(import::draw(app)),
            _ => None,
        }
    }
}

/// Arrives now, and keeps the page from arriving again once drawn.
fn hold(app: &mut App) {
    import::arrive(app);
    app.stage((640.0, 760.0), |app| {
        let (body, heading) = with_heading(|| ui_base::Part::draw(&Held, Place::SettingsTab("import"), app));
        frame(app, "Import", heading, body)
    });
}

fn start(app: &mut App, answers: &[(&str, Value)]) {
    app.use_parts(&[&SettingsExtras, &part_cards::Cards, &part_feed::Feed]);
    fixture::world(app);
    app.answers(answers);
}

/// The other two machines: one with nothing to import, one needing an update.
struct Others;

impl Host for Others {
    fn call(&self, server: &str, cmd: &str, _: Value, done: Box<dyn FnOnce(Reply) + Send>) {
        done(match (server, cmd) {
            ("studio", "import_scan") => Ok(json!([])),
            _ => Err(json!(format!("unknown command {cmd}"))),
        });
    }

    fn changed(&self) {}

    fn save(&self, _: &str, _: Value) {}

    fn open_url(&self, _: &str) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send>> {
        Box::pin(std::future::ready(Ok(())))
    }
}

fn importing(app: &mut App, more: &[(&str, Value)]) {
    app.store
        .land_agents(serde_json::from_str(include_str!("../fixtures/agents.json")).expect("agents.json"));
    let here: Value = serde_json::from_str(IMPORT).expect("the import fixture");
    let mut answers = vec![("import_scan", here), ("import_known", json!({}))];
    answers.extend(more.iter().cloned());
    start(app, &answers);
    let server = |id: &str, name: &str, kind: &str| Server {
        id: id.into(),
        name: name.into(),
        kind: kind.into(),
        status: ServerStatus::Connected,
        ..Server::default()
    };
    app.cloud.set_host(Arc::new(Others));
    app.cloud.set_servers(vec![
        server("studio", "Studio", "mac"),
        server("vps", "build-box", "linux"),
    ]);
    app.stage((640.0, 760.0), |app| page(app, "import", "Import"));
}

fn changelog(app: &mut App) {
    start(app, &[]);
    app.part_mut::<Changelog>().releases = serde_json::from_str(CHANGELOG).expect("the changelog fixture");
    app.stage((640.0, 1200.0), |app| page(app, "changelog", "Changelog"));
}

fn island(app: &mut App, prefs: Value) {
    start(app, &[("island_prefs", prefs)]);
}

fn mac(app: &mut App) {
    *app.part_mut::<Os>() = Os::Mac;
    app.stage((640.0, 840.0), |app| page(app, "island", "Island"));
}

fn labs(app: &mut App, state: &str, voice: &str) {
    let model = json!({ "state": state, "done": 41e6, "total": 118e6 });
    let prefs = json!({ "island.voice": voice, "island.bubbles": "on", "island.phononVoice": "maeve" });
    start(app, &[("island_voice_model", model), ("island_prefs", prefs)]);
    app.stage((640.0, 600.0), |app| page(app, "labs", "Labs"));
}

fn page(app: &App, tab: &'static str, title: &str) -> El {
    // The page's window, not the piece of it on this stage.
    app.window.set(WindowFacts {
        size: (1200.0, 800.0),
        ..app.window.get()
    });
    let (body, heading) = with_heading(|| app.draw(Place::SettingsTab(tab)));
    frame(app, title, heading, body)
}

/// The settings page's own frame, near enough to judge a tab in: `SettingsTabs`.
fn frame(app: &App, title: &str, heading: Heading, body: Option<El>) -> El {
    let look = app.look();
    let font = TextStyle {
        tracking: -0.01 * 18.0,
        line_height: 28.0,
        ..TextStyle::new(18.0, 500.0)
    };
    let head = row()
        .h(32.0)
        .gap(8.0)
        .items_center()
        .child(text(title).font(font).color(look.c.foreground))
        .child(el().grow(1.0))
        .children(heading.actions);
    let column = col().w(576.0).gap(16.0).child(head).children(body);
    col()
        .w_full()
        .h(2000.0)
        .pt(8.0)
        .items_center()
        .fill(look.sheet())
        .child(column)
}
