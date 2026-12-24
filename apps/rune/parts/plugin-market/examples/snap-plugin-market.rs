//! `./snap plugin-market`

use part_plugin_market::state::{self, Row, State};
use ui_base::kit::At;
use ui_base::rune::{self, El, Side};
use ui_base::servers::fixture::server_json;
use ui_base::{App, Place, Reply, Value, fixture, json, snapshot};
use ui_plugins::{LOCAL, Market};

const FACES: [(&str, &[u8]); 2] = [
    ("monorepo-labs", include_bytes!("../fixtures/face.png")),
    ("ada", include_bytes!("../fixtures/ada.png")),
];
const OFFLINE: &str = "Couldn't download the plugin. Check your connection and try again.";

fn listings() -> Value {
    serde_json::from_str(include_str!("../fixtures/listings.json")).expect("fixtures/listings.json")
}

/// The section on `listings`: Nimbus installed and connected, Cubicle behind
/// and not connected, Harbor from a folder, Quarry new.
fn on(app: &mut App, listings: Reply) {
    app.use_parts(&[&part_plugin_market::PluginMarket]);
    fixture::world(app);
    let keyed = json!([{ "id": "nimbus", "provider": "nimbus" }]);
    let installed = json!([
        { "id": "nimbus", "listed": "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" },
        { "id": "cubicle", "listed": "0000000" },
        { "id": "harbor", "listed": null },
    ]);
    let cmds = ["plugin_listings", "sandbox_accounts", "sandbox_plugins"];
    app.answer_everywhere(&cmds, move |cmd, _| match cmd {
        "plugin_listings" => listings.clone(),
        "sandbox_accounts" => Ok(keyed.clone()),
        _ => Ok(installed.clone()),
    });
    for (login, face) in FACES {
        app.part_mut::<Market>().pictures.hold_face(login, face);
    }
    ui_plugins::load(app, LOCAL, false);
    app.stage((720.0, 360.0), |app| page(app, 640.0));
}

/// The section on the page's own fill, as `demo/plugin-install.html` has it.
fn page(app: &App, width: f32) -> El {
    let section = rune::col().w(width).children(app.draw(Place::PluginMarket));
    rune::col()
        .w_full()
        .h_full()
        .items_start()
        .padding(40.0)
        .fill(app.look().c.background)
        .child(section)
}

fn rows(app: &mut App) {
    on(app, Ok(listings()));
}

/// The dialog, on `name`.
fn asking(app: &mut App, name: &str) {
    rows(app);
    let listing = app.part_mut::<Market>().listing(name).cloned().expect("listed");
    state::ask(app, listing);
    app.stage((1200.0, 800.0), |app| page(app, 640.0));
}

fn dialog(app: &mut App) -> &mut state::Asking {
    app.part_mut::<State>().asking.as_mut().expect("asked")
}

fn servers(app: &mut App, names: &[(&str, &str)]) {
    let list = names.iter().map(|(id, name)| server_json(id, json!({ "name": name })));
    let list: Vec<_> = list.collect();
    app.heard_from(LOCAL, "servers_changed", json!(list), &mut rune::Tx::default());
}

fn main() {
    snapshot::run(&[
        ("rows", rows),
        ("row-states", |app| {
            rows(app);
            state::set_removing(app, "nimbus", true);
            let rows = &mut app.part_mut::<State>().rows;
            let busy = Row {
                busy: true,
                ..Row::default()
            };
            let failed = Row {
                error: Some(OFFLINE.into()),
                ..Row::default()
            };
            rows.insert("cubicle".into(), busy);
            rows.insert("harbor".into(), failed);
        }),
        ("one", |app| {
            let all = listings();
            on(app, Ok(json!([all[3]])));
        }),
        ("long", |app| {
            let mut all = listings();
            all[0]["title"] =
                "Nimbus sandboxes with a name that goes on well past the end of its row and then some more".into();
            all[0]["author"] = "a-login-as-long-as-github-allows-one-39".into();
            all[1]["title"] =
                "A plugin nobody has installed whose name also goes on well past the end of its row".into();
            on(app, Ok(all));
            let long = Row {
                error: Some(format!("{OFFLINE} {OFFLINE}")),
                ..Row::default()
            };
            app.part_mut::<State>().rows.insert("nimbus".into(), long);
        }),
        ("narrow", |app| {
            rows(app);
            app.stage((400.0, 360.0), |app| page(app, 320.0));
        }),
        ("many", |app| {
            let one = &listings()[3];
            let many = (0..200).map(|i| {
                let mut l = one.clone();
                l["name"] = format!("quarry{i}").into();
                l["title"] = format!("Quarry {i}").into();
                l
            });
            on(app, Ok(many.collect()));
        }),
        ("empty", |app| on(app, Ok(json!([])))),
        ("failed", |app| {
            on(
                app,
                Err("Couldn't reach the marketplace. Check your connection and try again.".into()),
            );
        }),
        ("servers", |app| {
            rows(app);
            servers(app, &[("vps", "vps"), ("mini", "Mac mini")]);
            app.open_menu(
                "plugin-market/server",
                At::Key("plugin-market/server".into(), Side::Bottom),
            );
        }),
        ("servers-long", |app| {
            rows(app);
            servers(app, &[("vps", "vps"), ("mini", "my-long-production-server-name")]);
            app.open_menu(
                "plugin-market/server",
                At::Key("plugin-market/server".into(), Side::Bottom),
            );
        }),
        ("other-server", |app| {
            rows(app);
            servers(app, &[("vps", "vps")]);
            app.part_mut::<State>().server = Some("vps".into());
        }),
        ("install", |app| asking(app, "quarry")),
        ("install-on-server", |app| {
            asking(app, "nimbus");
            servers(app, &[("vps", "vps")]);
            app.part_mut::<State>().server = Some("vps".into());
        }),
        ("installing", |app| {
            asking(app, "quarry");
            dialog(app).busy = true;
        }),
        ("install-failed", |app| {
            asking(app, "quarry");
            dialog(app).error = Some(OFFLINE.into());
        }),
    ]);
}
