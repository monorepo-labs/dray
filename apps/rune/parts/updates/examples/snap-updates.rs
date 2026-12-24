//! `./snap updates`

use part_updates::star::Phase;
use rune::{El, Side, Tx, el};
use serde_json::{Value, from_value};
use ui_base::cloud::{Error, LOCAL, Server, ServerStatus};
use ui_base::kit::At;
use ui_base::{Action, App, fixture, json, snapshot};
use ui_updates::changelog::{Announcement, Highlight, Item};
use ui_updates::quit;
use ui_updates::server_update;
use ui_updates::updater::{self, ManualCheck, UpdateStatus, Updater};

const WINDOW: (f32, f32) = (1200.0, 800.0);

fn feed() -> Value {
    serde_json::from_str(include_str!("../fixtures/changelog.json")).expect("the fixture is JSON")
}

/// Points an item's pictures at the site's own, in this checkout.
fn item(value: &Value) -> Item {
    let mut item: Item = from_value(value.clone()).expect("an item");
    for media in &mut item.media {
        media.url = format!(
            "{}/../../../web/public/changelog/{}",
            env!("CARGO_MANIFEST_DIR"),
            media.url
        );
    }
    item
}

fn part(app: &mut App) {
    app.use_parts(&[&part_updates::Updates]);
}

/// Each state of the row at the sidebar's width, one under the other.
fn rows(app: &mut App, rail: bool) {
    part(app);
    let foot = if rail { rail_foot } else { full_foot };
    app.stage(if rail { (56.0, 44.0) } else { (240.0, 44.0) }, foot);
}

fn full_foot(app: &App) -> El {
    el().w_full().children(part_updates::foot(app, false))
}

fn rail_foot(app: &App) -> El {
    el().w_full().children(part_updates::foot(app, true))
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

fn lines(app: &App) -> El {
    let too_old = |id: &str| server_update::failure_line(app, &app.cloud.too_old(id), None);
    let refused = Error {
        text: "Boat refused the key".into(),
        too_old: None,
    };
    rune::col()
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .child(too_old("vps"))
        .child(too_old("ci"))
        .child(too_old(LOCAL))
        .child(server_update::failure_line(app, &refused, None))
}

fn card(app: &mut App) {
    part(app);
    app.stage((300.0, 360.0), |_| el());
    announce_card(app);
}

fn announce_card(app: &mut App) {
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
    let seen = "0.52.0".into();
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
    let seen = "0.52.0".into();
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
            app.stage((240.0, 72.0), full_foot);
        }),
        ("update-row-relaunch-failed", |app| {
            rows(app, false);
            ready(app);
            app.part_mut::<Updater>().manual = ManualCheck::RelaunchFailed;
            app.stage((240.0, 92.0), full_foot);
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
        ("server-update-line", |app| {
            servers(app, &[]);
            app.answers(&[("update_server", json!("restarting"))]);
            app.stage((360.0, 180.0), lines);
        }),
        ("whats-new-card", card),
        ("whats-new-rail", |app| {
            // Without the part, which would draw the corner's card too: no
            // sidebar is a rail yet.
            announce_card(app);
            app.stage((360.0, 380.0), |app| {
                let foot = part_updates::foot(app, true).unwrap_or_else(el);
                el().child(foot.pin(Some(0.0), None, None, Some(0.0)).w(56.0))
            });
            app.open_menu("whats-new", At::Key("whats-new/rail".into(), Side::Right));
        }),
        ("whats-new-page", |app| page(app, true, 3)),
        ("whats-new-page-even", |app| page(app, false, 2)),
        ("whats-new-page-one", |app| page(app, true, 1)),
        ("quit-dialog", |app| {
            part(app);
            app.stage(WINDOW, |_| el());
            quit::requested(app);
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
