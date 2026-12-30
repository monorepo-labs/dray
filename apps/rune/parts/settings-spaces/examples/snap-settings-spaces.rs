//! `./snap settings-spaces`
//!
//! The tabs in the page's own column, in every state the notes name. Those that
//! need a hand (a drag, a chord being recorded, an open menu) are pressed by a
//! script: `./snap settings-spaces spaces --script <this part>/fixtures/drag.json --at 0.6`.

use part_settings_spaces::SettingsSpaces;
use rune::{El, TextStyle, Tx, col, el, icon, row, text};
use ui_base::icons::dray;
use ui_base::servers::{LOCAL, fixture::server_json};
use ui_base::{App, Chord, Part, Place, Shortcut, Value, faces, fixture, json, snapshot, type_};
use ui_settings_rows::with_heading;

/// `text-lg/7 font-medium tracking-tight`, as the Settings page writes its titles.
const TITLE: TextStyle = TextStyle {
    line_height: 28.0,
    ..TextStyle::new(18.0, 500.0).tracking(-0.18)
};

/// What's New's bots: a name, a shape, a hue and colour, and a space.
const SHOWN: [(&str, &str, f64, &str, &str); 3] = [
    ("Developer", "round", 250.0, "blue", "Work"),
    ("Marketer", "triangle", 145.0, "green", "Work"),
    ("Chef", "cloud", 50.0, "orange", "Home"),
];

fn filed(app: &mut App) {
    set_up(app);
    app.prefs.set("ade.spaces", json!(["Work", "Home"]));
    let bots = SHOWN.map(|(name, shape, hue, colour, space)| {
        json!({
            "id": name, "name": name, "path": format!("/home/ada/.dray/bots/{name}"),
            "created": "2026-01-01T00:00:00Z", "space": space, "takesSpace": true,
            "avatar": { "shape": shape, "hue": hue, "colour": colour },
        })
    });
    app.store.land_bots(json!(bots));
}

/// The other take: the tab's own Bots card.
fn picture_rows(app: &mut App) {
    filed(app);
    app.stage((320.0, 180.0), |app| {
        let tab = app.draw(Place::SettingsTab("spaces")).unwrap_or_else(el);
        let shown = col().w(284.0).h(146.0).clip_y().child(tab.mt(-ABOVE).shrink_by(0.0));
        let ground = col().w_full().h_full().center().fill(app.look().sheet());
        ground.child(shown)
    });
}

/// How far down the tab the Bots card starts: under a card of two spaces.
const ABOVE: f32 = 36.0 + 97.0 + 16.0 + 36.0;

/// What's New's picture, `changelog/bot-spaces.png`: each space with the faces in it.
/// 2560×1440 at `--scale 8`.
fn picture(app: &mut App) {
    filed(app);
    app.stage((320.0, 180.0), |app| {
        let look = app.look();
        let space = |name: &str, faces: [(&str, f32, &str); 3]| {
            let title = row()
                .gap(6.0)
                .items_center()
                .child(icon(&dray::SPACES, 14.0).color(look.c.foreground))
                .child(
                    text(name.to_string())
                        .font(type_::medium(type_::UI))
                        .color(look.c.foreground),
                );
            let faces = faces.map(|(shape, hue, colour)| {
                let avatar = faces::Avatar {
                    shape: shape.into(),
                    hue,
                    colour: Some(colour.into()),
                };
                faces::bot_face(look, &avatar, 40.0, faces::Mood::Idle)
            });
            let [a, b, c] = faces;
            let pile = col()
                .gap(8.0)
                .items_center()
                .child(a)
                .child(row().gap(10.0).child(b).child(c));
            col()
                .w(136.0)
                .h(144.0)
                .padding(14.0)
                .items_center()
                .justify_between()
                .radius(16.0)
                .fill(look.var("--settings-card"))
                .child(title)
                .child(pile)
        };
        let two = row()
            .gap(12.0)
            .child(space(
                "Work",
                [
                    ("round", 250.0, "blue"),
                    ("triangle", 145.0, "green"),
                    ("brain", 25.0, "red"),
                ],
            ))
            .child(space(
                "Home",
                [
                    ("cloud", 50.0, "orange"),
                    ("ghost", 295.0, "purple"),
                    ("clover", 340.0, "pink"),
                ],
            ));
        let ground = col().w_full().h_full().center().fill(look.sheet());
        ground.child(two)
    });
}

fn main() {
    snapshot::run(&[
        ("whats-new-rows", picture_rows),
        ("whats-new", picture),
        ("spaces", |app| spaces(app, |_| {})),
        ("spaces-bots", |app| {
            spaces(app, |app| {
                let bot = |id: &str, name: &str, space: Option<&str>, takes: bool| {
                    json!({
                        "id": id, "name": name, "path": format!("/home/ada/.dray/bots/{id}"),
                        "created": "2026-01-01T00:00:00Z", "space": space, "takesSpace": takes,
                    })
                };
                app.store.land_bots(json!([
                    bot("ops", "Ops", Some("Work"), true),
                    bot("home", "Home", None, true),
                    // On a server from before a bot could be filed.
                    bot("old", "Old", None, false),
                ]));
            });
        }),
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
        // The three `./scratch` seeds, to lay beside the React app.
        ("spaces-live", |app| {
            seeded(app);
            show(app, "spaces");
        }),
        ("projects-live", |app| {
            seeded(app);
            show(app, "projects");
        }),
        ("shortcuts", |app| {
            set_up(app);
            show(app, "shortcuts");
        }),
        ("shortcuts-moved", |app| {
            set_up(app);
            let page_up = chord("PageUp", false, true);
            app.set_chord(Shortcut::ZoomIn, page_up);
            app.set_chord(Shortcut::Search, chord("!", true, false));
            app.clear_chord(Shortcut::Settings);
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
        // With `update.json`: a machine with nothing newer to take.
        ("projects-current", |app| {
            set_up(app);
            app.answers(&[("update_server", json!("current"))]);
            SettingsSpaces.connected(app);
            app.store.projects[1].runs_on = Some("mini".into());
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
    app.heard_from(LOCAL, "servers_changed", servers(), &mut Tx::default());
    app.prefs.set("ade.spaces", json!(["Work", "Personal", "Side"]));
    app.store
        .projects
        .push(ui_base::store::fixture::project("/home/ada/notes"));
    app.store.projects[0].space = Some("Work".into());
    app.store.projects[0].remote = Some("github.com/ada/dray".into());
    app.answers(&[
        ("sandbox_plugins", json!([{ "id": "cubicle", "name": "Cubicle" }])),
        (
            "plugin_listings",
            json!([{ "name": "cubicle", "kind": "sandbox", "title": "Cubicle", "description": "", "author": "", "repo": "", "commit": "", "version": "", "icon": CUBICLE }]),
        ),
        ("boat_account", json!({ "connected": true })),
        ("update_server", json!("restarting")),
        ("move_project", json!([])),
    ]);
    app.answer_elsewhere(|_, cmd, _| match cmd {
        "boat_account" => Ok(json!({ "connected": true })),
        _ => Err(json!(format!("unknown command: {cmd}"))),
    });
    SettingsSpaces.connected(app);
}

fn chord(key: &'static str, shift: bool, alt: bool) -> Chord {
    Chord {
        key: key.into(),
        meta: true,
        shift,
        alt,
        code: None,
    }
}

/// The picture its marketplace listing has.
const CUBICLE: &str = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAxNiAxNiI+PGNpcmNsZSBjeD0iOCIgY3k9IjgiIHI9IjciIGZpbGw9ImhzbCgyODAgNzAlIDYwJSkiLz48L3N2Zz4=";

fn servers() -> Value {
    json!([
        server_json(
            "mini",
            json!({ "name": "Mac mini", "kind": "mac", "release": "0.20.0" })
        ),
        server_json("box", json!({ "name": "Studio box", "release": "0.36.0" })),
    ])
}

fn seeded(app: &mut App) {
    set_up(app);
    app.store.projects = ["acme-web", "acme-api", "notes"]
        .map(|name| ui_base::store::fixture::project(&format!("/home/user/.dray-rune/seed/projects/{name}")))
        .into();
}

fn spaces(app: &mut App, then: fn(&mut App)) {
    set_up(app);
    then(app);
    show(app, "spaces");
}

/// The page's own column: 640 with 32 either side, under the title the page
/// draws. Shortcuts is taller than the window: `--size 1200x2400`.
fn show(app: &mut App, tab: &'static str) {
    let view: fn(&App) -> El = match tab {
        "spaces" => |app| page(app, "spaces", "Spaces"),
        "shortcuts" => |app| page(app, "shortcuts", "Shortcuts"),
        _ => |app| page(app, "projects", "Projects"),
    };
    let height = if tab == "shortcuts" { 2368.0 } else { 700.0 };
    app.stage((640.0, height), view);
}

fn page(app: &App, tab: &'static str, title: &'static str) -> El {
    let look = app.look();
    let (body, heading) = with_heading(|| app.draw(Place::SettingsTab(tab)));
    let title = text(title).font(TITLE).color(look.c.foreground);
    let head = row()
        .h(32.0)
        .items_center()
        .child(title)
        .child(el().grow(1.0))
        .children(heading.actions);
    col()
        .w(640.0)
        .h_full()
        .px(32.0)
        .py(8.0)
        .gap(16.0)
        .fill(look.sheet())
        .child(head)
        .children(body)
}
