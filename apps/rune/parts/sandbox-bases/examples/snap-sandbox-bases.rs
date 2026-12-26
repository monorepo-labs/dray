//! `./snap sandbox-bases`

use part_sandbox_bases::{SandboxBases, page, state};
use rune::{El, Side, Tx, col, row};
use ui_base::kit::At;
use ui_base::{App, Place, Value, fixture, json, snapshot};
use ui_signin::Failure;

const BOAT: &str = "boat";

fn answers() -> Vec<(String, Value)> {
    let all: Value = serde_json::from_str(include_str!("../fixtures/answers.json")).expect("the answers");
    let all = all.as_object().cloned().unwrap_or_default();
    all.into_iter().collect()
}

/// The world, with the answers `change` leaves.
fn with(app: &mut App, change: impl FnOnce(&mut Value)) {
    app.use_parts(&[&SandboxBases]);
    fixture::world(app);
    for (p, repo) in app.store.projects.iter_mut().zip(["dray", "site"]) {
        p.remote = Some(format!("github.com/acme/{repo}"));
    }
    let mut all = Value::Object(answers().into_iter().collect());
    change(&mut all);
    let list = all.as_object().cloned().unwrap_or_default();
    let list: Vec<(&str, Value)> = list.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    app.answers(&list);
    state::mounted(app, BOAT);
    app.stage((1200.0, 800.0), tab);
}

fn world(app: &mut App) {
    with(app, |_| {});
}

/// The Sandboxes tab, as far as this part draws it.
fn tab(app: &App) -> El {
    let body = app.draw(Place::SettingsTab("sandboxes")).unwrap_or_else(|| {
        col()
            .w_full()
            .gap(16.0)
            .children(app.draw(Place::SandboxSize(BOAT)))
            .children(app.draw(Place::SandboxBases(BOAT)))
    });
    // Where Settings puts it: the panel starts at 240 and pads its page by 44.
    row()
        .size(1200.0, 800.0)
        .items_start()
        .fill(app.look().sheet())
        .child(col().w(640.0).ml(396.0).px(32.0).pt(44.0).child(body))
}

fn setup(app: &mut App) {
    world(app);
    page::open(app, BOAT, "acme/site");
}

fn building(app: &mut App) {
    world(app);
    state::watch(app, BOAT, "acme/building");
}

fn broken(app: &mut App) {
    world(app);
    state::watch(app, BOAT, "acme/broken");
}

fn picking(app: &mut App) {
    world(app);
    state::pick_repo(app, BOAT);
}

fn picked(app: &mut App) -> &mut state::Picking {
    let account = state::bases(app).accounts.get_mut(BOAT);
    account.and_then(|a| a.picking.as_mut()).expect("the dialog is up")
}

fn opened(app: &mut App) -> &mut page::Page {
    state::bases(app).page.as_mut().expect("the page is open")
}

fn menu(app: &mut App, id: &str, key: &str) {
    app.open_menu(
        format!("bases/boat/{id}"),
        At::Key(format!("bases/boat/{key}"), Side::Bottom),
    );
}

fn main() {
    snapshot::run(&[
        ("bases", world),
        ("empty", |app| {
            with(app, |all| all["boat_bases"] = json!([]));
            app.store.projects.clear();
        }),
        ("locked", |app| {
            with(app, |all| {
                all["boat_sign_ins"] = json!({});
                all["boat_bases"] = json!([]);
            });
        }),
        ("error", |app| {
            with(app, |all| {
                all["boat_home"]["error"] = json!("Boat has no room for another sandbox.")
            });
        }),
        ("size", |app| {
            world(app);
            menu(app, "size/menu", "size");
        }),
        ("menu", |app| {
            world(app);
            menu(app, "acme/dray/menu", "acme/dray/more");
            if let Some(open) = &mut app.menu {
                open.sub = Some("Auto rebuild\nAt".into());
            }
        }),
        ("weekly", |app| {
            with(app, |all| all["boat_bases"][0]["auto"]["every"] = json!("weekly"));
            menu(app, "acme/dray/menu", "acme/dray/more");
            if let Some(open) = &mut app.menu {
                open.sub = Some("Auto rebuild\nDay".into());
            }
        }),
        ("old-server", |app| {
            world(app);
            for account in state::bases(app).accounts.values_mut() {
                account.release = Some("0.26.0".into());
            }
            menu(app, "acme/dray/menu", "acme/dray/more");
        }),
        ("repo", |app| {
            picking(app);
            picked(app).picked = Some("acme/api".into());
        }),
        ("repo-reading", |app| {
            picking(app);
            picked(app).repos = None;
        }),
        ("repo-none", |app| {
            picking(app);
            picked(app).query = rune::TextEdit::new("zzz");
        }),
        ("repo-error", |app| {
            picking(app);
            let picking = picked(app);
            picking.repos = None;
            picking.error = Some(Failure::Said("GitHub is signed out on the sandbox.".into()));
        }),
        ("building", building),
        ("failed", broken),
        ("log", |app| {
            broken(app);
            state::read_log(app, BOAT, "acme/broken", "install", "Install log".into());
        }),
        ("setup", setup),
        ("setup-new", |app| {
            world(app);
            page::open(app, BOAT, "ada/notes");
        }),
        ("setup-edited", |app| {
            setup(app);
            page::reveal(app, "DATABASE_URL");
            let page = opened(app);
            page.add_app();
            page.fixing = Some("apps/web".into());
            page.error = Some(Failure::Said("Boat is out of sandboxes.".into()));
        }),
        ("setup-base", |app| {
            setup(app);
            // One frame is drawn, so nothing has measured the pick yet.
            opened(app).picker.set([504.0, 319.7, 488.0, 32.0]);
            app.open_menu("bases/from/menu", At::Key("bases/from".into(), Side::Bottom));
        }),
        ("setup-paste", |app| {
            setup(app);
            opened(app).pasting = Some(rune::TextEdit::new("API_KEY=made-up\n# a note\nPORT=3000\n"));
        }),
        ("setup-log", |app| {
            setup(app);
            state::read_log(app, BOAT, "acme/site", "app:apps/web", "Build web log".into());
            state::copy_log(app, &mut Tx::default());
        }),
    ]);
}
