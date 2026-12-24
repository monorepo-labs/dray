//! `./snap sidebar`

use rune::Side;
use ui_base::kit::At;
use ui_base::store::Machine;
use ui_base::store::fixture::{event_json, project, session_json};
use ui_base::{App, Page, Place, Value, fixture, json, rune, snapshot};

const SETTLED: &str = include_str!("../fixtures/settled.json");
const STAGES: &str = include_str!("../fixtures/stages.json");
const DRAFTS: &str = include_str!("../fixtures/drafts.json");

fn read(fixture: &str) -> Value {
    serde_json::from_str(fixture).expect("a fixture")
}

const FULL: (f32, f32) = (280.0, 764.0);

fn sidebar(app: &App) -> rune::El {
    app.draw(Place::Sidebar).unwrap_or_else(rune::el)
}

fn setup(app: &mut App) {
    app.use_parts(&[&part_sidebar::Sidebar]);
    fixture::world(app);
    app.nav.page = Page::Task;
    app.nav.session = Some("idle".into());
    app.stage((240.0, 764.0), sidebar);
}

/// One task in each stage, a family three deep, a pin and a split group, on a
/// machine that is up and one that is not.
fn stages(app: &mut App) {
    setup(app);
    let mut all = read(STAGES);
    app.store.land_sessions(all["sessions"].take());
    part_sidebar::scene::marks(app, all["marks"].take());
    app.store.machines = [("box", None), ("vps", Some("Boat stopped this sandbox"))]
        .map(|(id, offline)| {
            let (name, offline) = (id.to_string(), offline.map(String::from));
            (id.to_string(), Machine { name, offline })
        })
        .into();
    app.nav.session = Some("fix".into());
    app.stage((240.0, 1060.0), sidebar);
}

fn drafts(app: &mut App) {
    setup(app);
    part_sidebar::scene::drafts(app, &read(DRAFTS));
    app.nav.page = Page::NewTask;
}

fn settled(app: &mut App) {
    setup(app);
    let mut there = project("dray://box/srv/api");
    there.name = "api".into();
    app.store.projects.push(there);
    app.store.machines.insert(
        "box".into(),
        Machine {
            name: "build-box".into(),
            offline: Some("Can't reach build-box".into()),
        },
    );
    app.store.land_settled(read(SETTLED));
    part_sidebar::scene::marks(app, read(STAGES)["marks"].take());
    part_sidebar::scene::settled(app);
    app.nav.session = None;
}

/// A bot in every state its row has, on top of the world's tasks.
fn inbox(app: &mut App) {
    setup(app);
    app.stage(FULL, sidebar);
    let path = |id: &str| format!("/home/ada/.dray/bots/{id}");
    let bot = |id: &str, name: &str, avatar: Value| json!({ "id": id, "name": name, "path": path(id), "created": "2025-12-01T09:00:00Z", "avatar": avatar });
    let face = |shape: &str, hue: f32, colour: &str| json!({ "shape": shape, "hue": hue, "colour": colour });
    let mut away = bot("away", "Build box", face("cloud", 30.0, "orange"));
    away["path"] = json!("dray://box/home/ada/.dray/bots/away");
    let mut fresh = bot("fresh", "Dray Bot", Value::Null);
    fresh["greeting"] = json!(["Hi, I'm Dray Bot.", "What should I call you?"]);
    app.store.land_bots(json!([
        bot("still", "Developer", face("cloud", 250.0, "blue")),
        bot("busy", "Release manager", face("cloud", 150.0, "green")),
        bot("asks", "Reviewer", face("cloud", 300.0, "purple")),
        bot(
            "many",
            "Support inbox with quite a long name",
            face("cloud", 20.0, "red")
        ),
        bot("one", "Notes", face("cloud", 90.0, "yellow")),
        away,
        fresh,
    ]));
    app.store.sessions.retain(|s| s.session_id != "bot-chat");
    let mut sessions = json!(app.store.sessions);
    let mut add = |id: &str, at: &str, more: Value| {
        let mut own = json!({ "cwd": path(id) });
        own.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let at = format!("2026-01-01T{at}:00Z");
        sessions
            .as_array_mut()
            .unwrap()
            .push(session_json(&format!("{id}-chat"), id, &at, own));
    };
    add("still", "11:20", json!({}));
    add("busy", "11:59", json!({ "status": "in_progress" }));
    add("asks", "11:58", json!({}));
    add("many", "10:02", json!({ "status": "completed" }));
    add("one", "08:00", json!({ "status": "completed" }));
    add("away", "07:00", json!({ "cwd": "dray://box/home/ada/.dray/bots/away" }));
    app.store.land_sessions(sessions);
    app.store.land_previews(json!({
        "still-chat": { "text": "Merged. Nothing else is open.", "replies": 0, "plain": true },
        "busy-chat": { "text": "Cutting 1.8.0 now, the changelog is written", "replies": 0, "plain": true },
        "asks-chat": { "text": "Can I run the migration?", "replies": 1, "plain": true },
        "many-chat": { "text": "**Three** customers hit `E1042`, see [the thread](https://x/1)", "replies": 3 },
        "one-chat": { "text": "👍", "replies": 0, "plain": true },
        "away-chat": { "text": "The nightly build is green.", "replies": 0, "plain": true },
    }));
    let ask = event_json(
        "asks-chat",
        "ask-bot",
        9,
        json!({ "type": "questions_asked", "requestId": "r9", "toolUseId": "t9", "questions": [] }),
    );
    app.store.event("agent_event", &ask);
    let away = Machine {
        name: "Build box".into(),
        offline: Some("Build box is offline · it stopped answering".into()),
    };
    app.store.machines.insert("box".into(), away);
}

fn rail(app: &mut App) {
    narrow(app, inbox);
}

/// Enough projects and spaces for both menus, filtered to one project.
fn spaces(app: &mut App) {
    setup(app);
    app.stage(FULL, sidebar);
    let project = |path: &str, space: Value| json!({ "path": path, "name": path.rsplit('/').next(), "space": space, "lastSelected": "" });
    app.store.land_projects(json!([
        project(fixture::DRAY, json!("Work")),
        project(fixture::SITE, json!("Work")),
        project("/home/ada/a-project-with-a-name-longer-than-its-place", json!("Work")),
        project("/home/ada/notes", json!("Work")),
    ]));
    app.prefs
        .set("ade.spaces", json!(["Work", "Personal", "Open source", "Clients"]));
    app.prefs.set("ade.space", "Work");
    app.prefs.set("ade.projectFilter", fixture::SITE);
}

/// The titlebar's switcher over the sidebar, as the shell places it.
fn titled(app: &App) -> rune::El {
    let bar = rune::row()
        .h(36.0)
        .w_full()
        .items_center()
        .justify_end()
        .pr(40.0)
        .children(app.draw(Place::SpaceSwitcher));
    rune::col()
        .w_full()
        .h_full()
        .child(bar)
        .child(rune::col().grow(1.0).min_h(0.0).w_full().child(sidebar(app)))
}

/// The strip of icons, over whatever `set` puts up.
fn narrow(app: &mut App, set: fn(&mut App)) {
    set(app);
    app.prefs.set("ade.sidebarWidth", 56.0);
    app.stage((56.0, 764.0), sidebar);
}

fn main() {
    snapshot::run(&[
        ("live", setup),
        ("stages", stages),
        ("reached", |app| {
            stages(app);
            part_sidebar::scene::reach(app, "long");
        }),
        ("reached-live", |app| {
            stages(app);
            part_sidebar::scene::reach(app, "checks");
        }),
        ("badges", |app| {
            stages(app);
            part_sidebar::scene::badges(app);
        }),
        ("split", |app| {
            stages(app);
            let group = json!([{ "id": 1, "columns": [["asking"], ["idle"]], "space": null }]);
            app.prefs.set("ade.splitGroups", group);
        }),
        ("menu", |app| {
            stages(app);
            app.open_menu("session/idle", At::Point(60.0, 380.0));
        }),
        ("menu-fork", |app| {
            stages(app);
            app.stage((520.0, 1060.0), |app| rune::row().child(sidebar(app).w(240.0)));
            app.open_menu("session/idle", At::Point(60.0, 380.0));
            app.menu.iter_mut().for_each(|m| m.sub = Some("Fork".into()));
        }),
        ("menu-delete", |app| {
            stages(app);
            app.open_menu("session/idle", At::Point(60.0, 380.0));
            part_sidebar::scene::arm(app, "session/idle");
        }),
        ("menu-child", |app| {
            stages(app);
            app.open_menu("session/child", At::Point(60.0, 380.0));
        }),
        ("settled", settled),
        ("settled-filter", |app| {
            settled(app);
            app.prefs.set("ade.projectFilter", fixture::DRAY);
        }),
        ("drafts", drafts),
        ("drafts-menu", |app| {
            drafts(app);
            app.open_menu("draft/d1", At::Point(60.0, 260.0));
        }),
        ("search", |app| {
            stages(app);
            part_sidebar::scene::search(app, "the");
        }),
        ("search-empty", |app| {
            stages(app);
            part_sidebar::scene::search(app, "nothing like it");
        }),
        ("hundreds", |app| {
            setup(app);
            let row = |n: usize| {
                let at = format!("2026-01-01T{:02}:{:02}:00Z", 11 - n / 60, 59 - n % 60);
                let more = json!({ "projectPath": fixture::DRAY, "cwd": fixture::DRAY });
                session_json(&format!("n{n}"), &format!("Task number {n}"), &at, more)
            };
            app.store.land_sessions((0..300).map(row).collect());
        }),
        ("empty", |app| {
            setup(app);
            app.store.land_sessions(json!([]));
            app.store.land_bots(json!([]));
        }),
        ("bots-inbox", inbox),
        ("bots-menu", |app| {
            inbox(app);
            app.open_menu("bot/busy", At::Point(90.0, 200.0));
        }),
        ("bots-jump", |app| {
            inbox(app);
            app.jumps = ["still-chat", "busy-chat", "asks-chat", "many-chat"]
                .map(Into::into)
                .into();
        }),
        ("rail", rail),
        ("rail-jump", |app| {
            rail(app);
            app.jumps = ["still-chat", "busy-chat", "asking", "done"].map(Into::into).into();
        }),
        ("rail-filter", |app| {
            spaces(app);
            app.prefs.set("ade.sidebarWidth", 56.0);
            app.stage((56.0, 764.0), sidebar);
        }),
        ("rail-menu", |app| {
            spaces(app);
            app.prefs.set("ade.sidebarWidth", 56.0);
            app.stage((320.0, 764.0), |app| rune::el().w(56.0).h_full().child(sidebar(app)));
            app.open_menu("projects", At::Key("filter/band".into(), Side::Right));
        }),
        ("filter-space", |app| {
            spaces(app);
            app.stage(FULL, titled);
            app.open_menu("projects", At::Key("filter/band".into(), Side::Bottom));
        }),
        ("space-menu", |app| {
            spaces(app);
            app.stage((400.0, 764.0), |app| rune::el().w(280.0).h_full().child(titled(app)));
            app.open_menu("spaces", At::Key("spaces/band".into(), Side::Bottom));
        }),
        ("empty-space", |app| {
            spaces(app);
            app.prefs.set("ade.space", "Clients");
            app.prefs.set("ade.projectFilter", Value::Null);
            app.stage(FULL, titled);
        }),
        ("empty-project", |app| {
            spaces(app);
            app.prefs.set("ade.projectFilter", "/home/ada/notes");
        }),
        ("rail-stages", |app| narrow(app, stages)),
        ("rail-drafts", |app| narrow(app, drafts)),
        ("rail-row-menu", |app| {
            narrow(app, stages);
            app.stage((320.0, 764.0), |app| rune::el().w(56.0).h_full().child(sidebar(app)));
            app.open_menu("session/idle", At::Point(60.0, 380.0));
        }),
    ]);
}
