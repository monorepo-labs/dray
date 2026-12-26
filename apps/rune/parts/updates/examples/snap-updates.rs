//! `./snap updates`

use base64::{Engine, engine::general_purpose::STANDARD};
use part_updates::star::Phase;
use rune::{El, Side, Tx, el};
use serde_json::{Value, from_value};
use ui_base::cloud::{Server, ServerStatus};
use ui_base::kit::At;
use ui_base::{Action, App, ManualCheck, Place, UpdateStatus, Updater, fixture, json, snapshot};
use ui_updates::changelog::{Announcement, Highlight, Item, Seen};
use ui_updates::server_update;
use ui_updates::updater;

const WINDOW: (f32, f32) = (1200.0, 800.0);

fn feed() -> Value {
    serde_json::from_str(include_str!("../fixtures/changelog.json")).expect("the fixture is JSON")
}

/// Puts the site's own pictures, from this checkout, in place of their addresses.
fn item(value: &Value) -> Item {
    let mut item: Item = from_value(value.clone()).expect("an item");
    for media in &mut item.media {
        let site = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../web/public/changelog");
        // One the part draws live is known by its name.
        if media.url != "bot-faces.png" {
            let bytes = std::fs::read(format!("{site}/{}", media.url)).expect("the site's picture");
            media.url = format!("data:image/png;base64,{}", STANDARD.encode(bytes));
        }
    }
    item
}

fn part(app: &mut App) {
    app.use_parts(&[&part_updates::Updates, &part_updates::QuitQuestion]);
}

/// Each state of the row at the sidebar's width, one under the other.
fn rows(app: &mut App, rail: bool) {
    part(app);
    if rail {
        on_the_rail(app);
    }
    let width = if rail { 56.0 } else { 240.0 };
    app.stage((width, 44.0), foot);
}

fn foot(app: &App) -> El {
    el().w_full().children(app.draw(Place::SidebarFoot))
}

fn on_the_rail(app: &mut App) {
    app.prefs.set("ade.sidebarWidth", 56);
}

fn downloading(app: &mut App) {
    let (version, percent) = ("0.53.0".into(), Some(42));
    updater::report(app, UpdateStatus::Downloading { version, percent });
}

fn ready(app: &mut App) {
    let (version, notes) = ("0.53.0".into(), None);
    updater::report(app, UpdateStatus::Ready { version, notes });
}

fn servers(app: &mut App, behind: &[&str]) {
    part(app);
    app.stage(WINDOW, |_| el());
    app.answers(&[("servers_behind", json!(behind))]);
    let list = [("vps", "Hetzner"), ("ci", "Build box")].map(|(id, name)| Server {
        id: id.into(),
        name: name.into(),
        release: Some("0.34.0".into()),
        status: ServerStatus::Connected,
        ..Server::default()
    });
    app.cloud.set_servers(list.into());
    server_update::request_install(app);
}

fn card(app: &mut App) {
    part(app);
    app.stage((300.0, 360.0), |_| el());
    let mut feed = feed()["card"].take();
    for section in feed["sections"].as_array_mut().into_iter().flatten() {
        for i in section["items"].as_array_mut().into_iter().flatten() {
            let read = item(i);
            if let Some(media) = read.media.first() {
                i["media"][0]["url"] = json!(media.url);
            }
        }
    }
    let release = from_value(feed).expect("a release");
    let seen = Seen::default();
    part_updates::announce(app, Announcement::Card { release, seen }, &mut Tx::default());
}

fn page(app: &mut App, required: bool, features: usize) {
    part(app);
    app.stage(WINDOW, |_| el());
    let feed = feed();
    let must = required.then(|| item(&feed["required"]));
    let rest = feed["features"].as_array().into_iter().flatten().take(features);
    let highlights = must
        .into_iter()
        .chain(rest.map(item))
        .map(|item| Highlight {
            version: "0.52.0".into(),
            item,
        })
        .collect();
    let seen = Seen::default();
    part_updates::announce(app, Announcement::Highlights { highlights, seen }, &mut Tx::default());
}

fn asked_for_a_star(app: &mut App) {
    part(app);
    app.stage((320.0, 110.0), |_| el());
    app.answers(&[
        ("note_merge_for_star", json!(true)),
        ("star_dray", json!(null)),
        ("track_feature", json!(null)),
    ]);
    app.act(Action::Merged, &mut Tx::default());
}

fn main() {
    snapshot::run(&[
        ("update-row-checking", |app| {
            rows(app, false);
            app.part_mut::<Updater>().manual = ManualCheck::Checking;
        }),
        ("update-row-up-to-date", |app| {
            rows(app, false);
            app.answers(&[("check_update", json!(null))]);
            updater::check(app, true);
        }),
        ("update-row-check-failed", |app| {
            rows(app, false);
            updater::check(app, true);
        }),
        ("update-row-downloading", |app| {
            rows(app, false);
            downloading(app);
        }),
        ("update-row-ready", |app| {
            rows(app, false);
            ready(app);
        }),
        ("update-row-blocked", |app| {
            rows(app, false);
            fixture::world(app);
            ready(app);
        }),
        ("update-row-install-failed", |app| {
            rows(app, false);
            ready(app);
            updater::install(app, &mut Tx::default());
            app.stage((240.0, 72.0), foot);
        }),
        ("update-row-relaunch-failed", |app| {
            rows(app, false);
            ready(app);
            app.part_mut::<Updater>().manual = ManualCheck::RelaunchFailed;
            app.stage((240.0, 92.0), foot);
        }),
        ("update-row-rail", |app| {
            rows(app, true);
            ready(app);
        }),
        ("update-row-rail-downloading", |app| {
            rows(app, true);
            downloading(app);
        }),
        ("servers-behind-dialog", |app| servers(app, &["vps", "ci"])),
        ("servers-behind-one", |app| servers(app, &["vps"])),
        ("servers-behind-failed", |app| {
            servers(app, &["vps", "ci"]);
            app.replies(&[("update_server", Err(json!("The download failed: 503")))]);
            server_update::update_all(app);
        }),
        ("whats-new-card", card),
        ("whats-new-rail", |app| {
            card(app);
            on_the_rail(app);
            app.stage((360.0, 380.0), |app| {
                let rail = rune::col().w(56.0).items_center().pb(12.0);
                let rail = rail.children(app.draw_all(Place::RailFoot));
                el().child(rail.pin(Some(0.0), None, None, Some(0.0)))
            });
            app.open_menu("whats-new", At::Key("whats-new/rail".into(), Side::Right));
        }),
        ("whats-new-page", |app| page(app, true, 3)),
        ("whats-new-page-even", |app| page(app, false, 2)),
        ("whats-new-page-one", |app| page(app, true, 1)),
        ("quit-dialog", |app| {
            part(app);
            app.stage(WINDOW, |_| el());
            app.offer(&Action::Quit, &mut Tx::default());
        }),
        ("star-card", asked_for_a_star),
        ("star-card-starring", |app| {
            asked_for_a_star(app);
            *app.part_mut::<Phase>() = Phase::Starring;
        }),
        ("star-card-thanks", |app| {
            asked_for_a_star(app);
            *app.part_mut::<Phase>() = Phase::Thanks;
        }),
    ]);
}
