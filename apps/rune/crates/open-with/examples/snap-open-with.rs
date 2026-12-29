//! `./snap open-with`
//!
//! The failed button is a press on it:
//! `./snap open-with button --script crates/open-with/fixtures/press.json --at 1`

use rune::{El, Side, row};
use ui_base::kit::At;
use ui_base::snapshot::{self, Scene};
use ui_base::{App, Value, json};
use ui_open_with::{DIR_OPENER, FILE_OPENER, Opener, TERMINAL_OPENER, open_in_button};

const PATH: &str = "/home/ada/dray";

const SCENES: &[Scene] = &[
    ("button", |app| scene(app, fixture(), |app| one(app, &DIR_OPENER))),
    ("picked", |app| {
        app.prefs.set(DIR_OPENER.key, "/usr/bin/xterm");
        scene(app, fixture(), |app| one(app, &DIR_OPENER));
    }),
    ("file", |app| scene(app, fixture(), |app| one(app, &FILE_OPENER))),
    ("terminal", |app| {
        scene(app, fixture(), |app| one(app, &TERMINAL_OPENER))
    }),
    ("all", |app| {
        scene(app, fixture(), |app| {
            let button = |opener| open_in_button(app, "snap", PATH, opener, None);
            place(
                app,
                vec![button(&DIR_OPENER), button(&FILE_OPENER), button(&TERMINAL_OPENER)],
            )
        });
    }),
    ("menu", |app| menu(app, fixture(), &DIR_OPENER)),
    ("menu-file", |app| menu(app, fixture(), &FILE_OPENER)),
    ("menu-one", |app| menu(app, fixture(), &TERMINAL_OPENER)),
    ("menu-long-names", |app| {
        let app_at = |path: &str, name: &str, kind: &str| json!({ "path": path, "name": name, "kind": kind, "icon": null, "folders": true });
        let list = json!([
            app_at("/a", "VS Code Insiders", "editor"),
            app_at("/b", "IntelliJ IDEA Community Edition", "editor"),
            app_at("/c", "Windows PowerShell", "terminal"),
        ]);
        app.prefs.set(DIR_OPENER.key, "/b");
        menu(app, list, &DIR_OPENER);
    }),
    ("menu-many", |app| {
        let list = (0..60).map(|i| {
            json!({ "path": format!("/{i}"), "name": format!("Editor {i}"), "kind": "editor", "icon": null, "folders": true })
        });
        menu(app, list.collect(), &DIR_OPENER);
    }),
    ("none", |app| scene(app, json!([]), |app| one(app, &DIR_OPENER))),
    ("remote", |app| {
        scene(app, fixture(), |app| {
            place(
                app,
                vec![open_in_button(app, "snap", "dray://box/home/ada", &DIR_OPENER, None)],
            )
        });
    }),
];

fn main() {
    snapshot::run(SCENES);
}

fn fixture() -> Value {
    serde_json::from_str(include_str!("../fixtures/apps.json")).expect("the fixture is JSON")
}

/// `open_in_app` has no answer here, so a press on the button is a launch that fails.
fn scene(app: &mut App, apps: Value, view: fn(&App) -> El) {
    app.answers(&[("list_open_apps", apps)]);
    app.stage((400.0, 300.0), view);
}

fn menu(app: &mut App, apps: Value, opener: &'static Opener) {
    let key = format!("open-in/snap/{}", opener.key);
    app.open_menu(format!("{key}/menu"), At::Key(format!("{key}/pick"), Side::Bottom));
    let view: fn(&App) -> El = match opener.key {
        key if key == DIR_OPENER.key => |app| one(app, &DIR_OPENER),
        key if key == FILE_OPENER.key => |app| one(app, &FILE_OPENER),
        _ => |app| one(app, &TERMINAL_OPENER),
    };
    scene(app, apps, view);
}

fn one(app: &App, opener: &'static Opener) -> El {
    place(app, vec![open_in_button(app, "snap", PATH, opener, None)])
}

/// With room to its right for a tooltip wider than the button.
fn place(app: &App, buttons: Vec<Option<El>>) -> El {
    let row = row()
        .w(328.0)
        .justify_end()
        .gap(4.0)
        .children(buttons.into_iter().flatten());
    rune::col()
        .w_full()
        .h_full()
        .fill(app.look().c.background)
        .padding(16.0)
        .child(row)
}
