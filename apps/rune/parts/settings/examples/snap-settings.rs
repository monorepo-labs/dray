//! `./snap settings`

use ui_base::store::fixture::session_json;
use ui_base::{Action, App, ManualCheck, Part, Place, UpdateStatus, Updater, fixture, json, snapshot};

static PARTS: &[&dyn Part] = &[&part_settings::Settings];

/// Settings open on `tab`, over a world with a turn running, the server answering.
fn open(app: &mut App, tab: &'static str, answers: &[(&str, ui_base::Value)]) {
    app.use_parts(PARTS);
    fixture::world(app);
    app.answers(answers);
    app.act(Action::OpenSettings(tab), &mut ui_base::rune::Tx::default());
    app.stage((1100.0, 780.0), |app| {
        app.draw(Place::Settings).unwrap_or_else(ui_base::rune::el)
    });
}

fn analytics(locked: bool) -> (&'static str, ui_base::Value) {
    ("analytics_setting", json!({ "enabled": !locked, "locked": locked }))
}

fn apps(editors: bool) -> (&'static str, ui_base::Value) {
    let app = |name: &str, kind: &str| json!({ "path": format!("/Applications/{name}.app"), "name": name, "kind": kind, "icon": null, "folders": true });
    let files = app("Finder", "files");
    let all = match editors {
        true => json!([
            app("Zed", "editor"),
            app("Cursor", "editor"),
            app("Ghostty", "terminal"),
            files
        ]),
        false => json!([files]),
    };
    ("list_open_apps", all)
}

fn updater(app: &mut App, status: Option<UpdateStatus>, manual: ManualCheck) {
    *app.part_mut::<Updater>() = Updater { status, manual };
}

fn main() {
    snapshot::run(&[
        ("default", |app| open(app, "appearance", &[])),
        ("dark-only", |app| {
            open(app, "appearance", &[]);
            app.set_palette(ui_base::theme::Palette::Cobalt2);
        }),
        ("about", |app| open(app, "about", &[analytics(false)])),
        // Shorter than its cards, so both columns scroll.
        ("short", |app| {
            open(app, "about", &[analytics(false)]);
            app.stage((1100.0, 460.0), |app| {
                app.draw(Place::Settings).unwrap_or_else(ui_base::rune::el)
            });
        }),
        ("about-blocked", |app| {
            open(app, "about", &[analytics(true)]);
            let version = "0.53.0".into();
            updater(
                app,
                Some(UpdateStatus::Ready { version, notes: None }),
                ManualCheck::Idle,
            );
        }),
        ("about-ready", |app| {
            open(app, "about", &[analytics(false)]);
            app.store
                .land_sessions(json!([session_json("a", "Quiet", "2026-01-01T11:00:00Z", json!({}))]));
            let version = "0.53.0".into();
            updater(
                app,
                Some(UpdateStatus::Ready { version, notes: None }),
                ManualCheck::Idle,
            );
        }),
        ("about-checking", |app| {
            open(app, "about", &[]);
            updater(app, None, ManualCheck::Checking);
        }),
        ("about-failed", |app| {
            open(app, "about", &[analytics(false)]);
            updater(app, None, ManualCheck::InstallFailed);
        }),
        ("composer", |app| {
            open(app, "composer", &[("prompt_suggestions", json!(true))])
        }),
        ("integrations", |app| {
            let ready = json!({ "state": "ready", "version": "151.3.24", "sizeBytes": 327_000_000 });
            open(app, "integrations", &[apps(true), ("chromium_status", ready)]);
        }),
        ("integrations-none", |app| {
            let failed = json!({ "state": "failed", "message": "no route to host" });
            open(app, "integrations", &[apps(false), ("chromium_status", failed)]);
        }),
        ("integrations-loading", |app| {
            let loading = json!({ "state": "downloading", "received": 42, "total": 100 });
            open(app, "integrations", &[apps(true), ("chromium_status", loading)]);
        }),
    ]);
}
