//! `./snap settings-spaces`
//!
//! The tabs in the page's own column, in every state the notes name. Those that
//! need a hand (a drag, a chord being recorded) are pressed through it by a
//! script in `fixtures/`.

use part_settings_spaces::SettingsSpaces;
use rune::{El, col, el, row};
use ui_base::{App, Part, Place, fixture, json, snapshot};

fn main() {
    snapshot::run(&[
        ("spaces", |app| spaces(app, |_| {})),
        ("spaces-empty", |app| {
            set_up(app);
            app.store.projects.clear();
            show(app, "spaces");
        }),
        ("spaces-long", |app| {
            spaces(app, |app| {
                let long = "A space whose name goes on for longer than any row could ever hold it, and then some more";
                app.prefs.set("ade.spaces", json!([long, "Work"]));
                app.store.projects[0].name =
                    "a-project-folder-with-a-really-very-long-name-that-has-to-be-cut-short-somewhere".into();
                app.store.projects[0].space = Some(long.into());
                app.store.projects[1].path = format!("/home/ada/{}site", "deeper/and/".repeat(12));
            });
        }),
        ("spaces-many", |app| {
            spaces(app, |app| {
                let names: Vec<_> = (1..=40).map(|i| format!("Space {i}")).collect();
                app.prefs.set("ade.spaces", names);
            });
        }),
        ("spaces-remote", |app| {
            spaces(app, |app| {
                app.store.projects[1] = ui_base::store::fixture::project("dray://mini/srv/site");
            });
        }),
        ("spaces-profiles", |app| {
            set_up(app);
            app.answers(&[("browser_profiles", json!({
                "perTask": false,
                "profiles": [{ "id": "default", "name": "Default" }, { "id": "0197f3c2-51aa-7c30", "name": "Client work" }],
                "sessions": {},
                "spaces": { "Work": "0197f3c2-51aa-7c30", "Side": "task" },
            }))]);
            SettingsSpaces.connected(app);
            show(app, "spaces");
        }),
        ("shortcuts", |app| {
            set_up(app);
            show(app, "shortcuts");
        }),
        ("shortcuts-moved", |app| {
            set_up(app);
            app.prefs.set(
                "ade.shortcuts",
                json!({ "zoom.in": "mod+alt+pageup", "settings": null, "search": "mod+shift+!" }),
            );
            app.prefs.set(
                "ade.digitChords",
                json!({ "session.jump": { "meta": true, "ctrl": false, "alt": true, "shift": true } }),
            );
            show(app, "shortcuts");
        }),
        ("projects", |app| {
            set_up(app);
            app.store.projects[1].runs_on = Some("mini".into());
            app.store.projects[2].runs_on = Some("cubicle".into());
            show(app, "projects");
        }),
        ("projects-empty", |app| {
            set_up(app);
            app.store.projects.clear();
            show(app, "projects");
        }),
        ("projects-gone", |app| {
            set_up(app);
            app.store.projects[0].runs_on = Some("a-machine-since-removed".into());
            show(app, "projects");
        }),
    ]);
}

fn set_up(app: &mut App) {
    app.use_parts(&[&SettingsSpaces]);
    fixture::world(app);
    app.prefs.set("ade.spaces", json!(["Work", "Personal", "Side"]));
    app.store
        .projects
        .push(ui_base::store::fixture::project("/home/ada/notes"));
    app.store.projects[0].space = Some("Work".into());
    app.store.projects[0].remote = Some("github.com/ada/dray".into());
    app.answers(&[
        (
            "list_servers",
            json!([
                { "id": "mini", "name": "Mac mini", "kind": "mac", "status": "connected", "release": "0.20.0" },
                { "id": "box", "name": "Studio box", "kind": "linux", "status": "connected", "release": "0.36.0" },
            ]),
        ),
        ("sandbox_plugins", json!([{ "id": "cubicle", "name": "Cubicle" }])),
        ("boat_account", json!({ "connected": true })),
        ("update_server", json!("restarting")),
        ("move_project", json!([])),
    ]);
    SettingsSpaces.connected(app);
}

fn spaces(app: &mut App, then: fn(&mut App)) {
    set_up(app);
    then(app);
    show(app, "spaces");
}

/// The page's own column: 640 with 32 either side, the tab's action at the end
/// of a title of its own. Shortcuts is taller than the window: `--size 1200x2360`.
fn show(app: &mut App, tab: &'static str) {
    let view: fn(&App) -> El = match tab {
        "spaces" => |app| page(app, "spaces"),
        "shortcuts" => |app| page(app, "shortcuts"),
        _ => |app| page(app, "projects"),
    };
    let height = if tab == "shortcuts" { 2320.0 } else { 700.0 };
    app.stage((640.0, height), view);
}

fn page(app: &App, tab: &'static str) -> El {
    let action = app.draw(Place::SettingsAction(tab));
    col()
        .w(640.0)
        .h_full()
        .px(32.0)
        .py(16.0)
        .gap(16.0)
        .fill(app.look().sheet())
        .children(action.map(|a| row().h(32.0).items_center().child(el().grow(1.0)).child(a)))
        .children(app.draw(Place::SettingsTab(tab)))
}
