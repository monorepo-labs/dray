//! `./snap sidebar`

use ui_base::kit::At;
use ui_base::store::fixture::project;
use ui_base::{App, Page, Place, Value, fixture, json, rune, snapshot};

const SETTLED: &str = include_str!("../fixtures/settled.json");
const STAGES: &str = include_str!("../fixtures/stages.json");
const DRAFTS: &str = include_str!("../fixtures/drafts.json");

fn read(fixture: &str) -> Value {
    serde_json::from_str(fixture).expect("a fixture")
}

fn setup(app: &mut App) {
    app.use_parts(&[&part_sidebar::Sidebar]);
    fixture::world(app);
    app.nav.page = Page::Task;
    app.nav.session = Some("idle".into());
    app.stage((240.0, 764.0), |app| app.draw(Place::Sidebar).unwrap_or_else(rune::el));
}

/// One task in each stage, a family three deep, a pin and a split group, on a
/// machine that is up and one that is not.
fn stages(app: &mut App) {
    setup(app);
    let mut all = read(STAGES);
    app.store.marks = serde_json::from_value(all["marks"].take()).expect("marks");
    app.store.land_sessions(all["sessions"].take());
    app.store.machines = [("box", None), ("vps", Some("Boat stopped this sandbox"))]
        .map(|(id, offline)| {
            let (name, offline) = (id.to_string(), offline.map(String::from));
            (id.to_string(), ui_base::store::Machine { name, offline })
        })
        .into();
    app.nav.session = Some("fix".into());
    app.stage((240.0, 1060.0), |app| app.draw(Place::Sidebar).unwrap_or_else(rune::el));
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
        ui_base::store::Machine {
            name: "build-box".into(),
            offline: Some("Can't reach build-box".into()),
        },
    );
    app.store.marks = serde_json::from_value(read(STAGES)["marks"].take()).expect("marks");
    app.store.land_settled(read(SETTLED));
    part_sidebar::scene::settled(app);
    app.nav.session = None;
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
            app.stage((520.0, 1060.0), |app| {
                rune::row().child(app.draw(Place::Sidebar).unwrap_or_else(rune::el).w(240.0))
            });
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
                ui_base::store::fixture::session_json(&format!("n{n}"), &format!("Task number {n}"), &at, more)
            };
            app.store.land_sessions((0..300).map(row).collect());
        }),
        ("empty", |app| {
            setup(app);
            app.store.land_sessions(json!([]));
            app.store.land_bots(json!([]));
        }),
    ]);
}
