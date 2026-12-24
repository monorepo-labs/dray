//! `./snap sidebar`

use rune::Side;
use ui_base::kit::At;
use ui_base::store::fixture::{event_json, session_json};
use ui_base::{App, Place, Value, fixture, json, snapshot};

const FULL: (f32, f32) = (280.0, 764.0);

fn sidebar(app: &App) -> rune::El {
    app.draw(Place::Sidebar).unwrap_or_else(rune::el)
}

fn setup(app: &mut App) {
    app.use_parts(&[&part_sidebar::Sidebar]);
    fixture::world(app);
    app.nav.page = ui_base::Page::Task;
    app.nav.session = Some("idle".into());
    app.stage(FULL, sidebar);
}

/// A bot in every state its row has, on top of the world's tasks.
fn inbox(app: &mut App) {
    setup(app);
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
    app.store
        .offline
        .insert("box".into(), "Build box is offline · it stopped answering".into());
}

fn rail(app: &mut App) {
    inbox(app);
    app.prefs.set("ade.sidebarWidth", 56.0);
    app.stage((56.0, 764.0), sidebar);
}

/// Enough projects and spaces for both menus, filtered to one project.
fn spaces(app: &mut App) {
    setup(app);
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

fn main() {
    snapshot::run(&[
        ("live", setup),
        ("menu", |app| {
            setup(app);
            app.open_menu("session/idle", At::Point(60.0, 380.0));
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
    ]);
}
