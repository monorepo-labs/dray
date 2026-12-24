//! `./snap servers`: every state the page has, on the made-up servers of
//! `fixtures/worlds.json`. React draws the same file, for `./snap-compare`.

use part_servers::state;
use rune::{El, Side, TextEdit, TextStyle, Tx, col, row, text};
use serde_json::{Map, Value, json};
use ui_base::kit::At;
use ui_base::store::Link;
use ui_base::{App, Place, fixture, snapshot, type_};
use ui_settings_rows::with_heading;
use ui_vault::{Machine, Machines};

const LOCAL: &str = "local";
const QR: &str = include_str!("../fixtures/qr.svg");

/// Settings' own column round the page: its title, and what hangs beside it.
fn settings(app: &App) -> El {
    let look = app.look();
    let title = TextStyle {
        tracking: -0.18,
        ..type_::medium(TextStyle::new(18.0, 400.0))
    };
    let (tab, heading) = with_heading(|| app.draw(Place::SettingsTab("servers")));
    let head = row()
        .h(32.0)
        .items_center()
        .gap(8.0)
        .child(text("Servers").font(title).color(look.c.foreground).grow(1.0))
        .children(heading.actions);
    let page = col()
        .w(640.0)
        .h_full()
        .px(32.0)
        .pt(8.0)
        .pb(64.0)
        .gap(16.0)
        .child(head)
        .children(tab);
    // Room at the right for what floats past the column.
    row().w_full().h_full().fill(look.c.background).child(page)
}

fn world(app: &mut App, name: &str) {
    let worlds: Value = serde_json::from_str(include_str!("../fixtures/worlds.json")).expect("the fixture parses");
    let world = &worlds[name];
    let answers = world["answers"].clone();
    app.use_parts(&[&ui_vault::Vaults, &part_servers::Servers]);
    fixture::world(app);

    let orgs: Map<_, _> = answers
        .as_object()
        .into_iter()
        .flatten()
        .map(|(id, a)| (id.clone(), a["org_link_state"]["linked"]["org"].clone()))
        .collect();
    app.prefs.set("dray.serverOrgs", Value::Object(orgs));

    let servers = world["servers"].clone();
    let refused = |what: &str| Err(json!(format!("unknown command: {what}")));
    let ask = move |id: &str, cmd: &str, args: &Value| match cmd {
        "remote_access_qr" => Ok(json!(QR)),
        "remote_access_token" => Ok(json!("a-token")),
        "org_link_start" => Ok(json!({ "url": "https://www.drayhq.com/link?code=ABCD", "code": "ABCD-1234" })),
        "set_remote_access" => Ok(json!({
            "on": args["on"], "tailscale": args["tailscale"] == true, "used": true,
            "address": (args["on"] == true).then_some("wss://m7q2xk.relay.drayhq.com"),
        })),
        "set_share_machines" => Ok(json!({ "on": args["on"], "machines": [] })),
        "update_agents" => Ok(json!([
            { "harness": "codex", "label": "Codex", "latest": "0.175.0", "outcome": "failed", "error": "npm error EACCES" },
            { "harness": "claude_code", "label": "Claude Code", "latest": "2.1.354", "outcome": "updated", "error": null },
        ])),
        _ => match answers[id].get(cmd) {
            Some(answer) => Ok(answer.clone()),
            None => refused(cmd),
        },
    };
    let cmds = [
        "server_invoke",
        "list_servers",
        "server_unfinished",
        "check_server_update",
        "update_server",
        "restart_server_now",
        "rename_server",
        "remove_server",
        "set_server_on",
        "set_server_beta",
        "set_server_address",
        "ignore_server_update",
        "resume_boat",
        "org_link_state",
        "org_link_start",
        "org_link_cancel",
        "org_unlink",
        "get_remote_access",
        "set_remote_access",
        "remote_access_qr",
        "remote_access_token",
        "remote_access_fix",
        "share_machines",
        "set_share_machines",
        "vault_status",
        "list_secrets",
        "list_secret_names",
    ];
    let vaults: Vec<(String, Value)> = worlds[name]["answers"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(id, a)| (id.clone(), a["vault_status"].clone()))
        .collect();
    let list = servers.clone();
    app.answer_with(&cmds, move |cmd, args| match cmd {
        "server_invoke" => ask(
            args["server"].as_str().unwrap_or_default(),
            args["cmd"].as_str().unwrap_or_default(),
            &args["args"],
        ),
        "list_servers" => Ok(list.clone()),
        "server_unfinished" => Ok(json!(["Fix the flaky login test", "Port the settings page"])),
        "check_server_update" => Ok(Value::Null),
        "update_server" => Ok(json!("current")),
        "set_server_address" => Err(json!("That address did not answer.")),
        "rename_server"
        | "remove_server"
        | "set_server_on"
        | "set_server_beta"
        | "ignore_server_update"
        | "restart_server_now"
        | "resume_boat" => Ok(Value::Null),
        _ => ask(LOCAL, cmd, args),
    });
    app.part_mut::<Machines>().servers = servers
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| Machine {
            id: s["id"].as_str().unwrap_or_default().into(),
            name: s["name"].as_str().unwrap_or_default().into(),
            connected: s["status"] == "connected",
            cloud: false,
            boat: s["boat"].is_object(),
        })
        .collect();
    for (id, vault) in vaults {
        ui_vault::hear(app, &id, "live_state", &json!({ "vault": vault }));
    }
    state::connect(app);
    state::mount(app);
    app.stage((900.0, 960.0), settings);
}

fn menu(app: &mut App, id: &str, sub: Option<&str>) {
    app.open_menu(id, At::Key(id.into(), Side::Bottom));
    app.menu.as_mut().expect("just opened").sub = sub.map(Into::into);
}

fn main() {
    snapshot::run(&[
        ("orgs", |app| world(app, "orgs")),
        ("solo", |app| world(app, "solo")),
        ("updates", |app| world(app, "updates")),
        ("fixes", |app| world(app, "fixes")),
        ("needs", |app| world(app, "needs")),
        ("locked", |app| world(app, "locked")),
        ("down", |app| {
            world(app, "solo");
            app.store.link = Link::Down("connection lost".into());
        }),
        ("filter", |app| {
            world(app, "orgs");
            menu(app, "servers/filter", None);
        }),
        ("menu", |app| {
            world(app, "orgs");
            menu(app, "servers/vps/menu", Some("Move to"));
        }),
        ("menu-off", |app| {
            world(app, "orgs");
            menu(app, "servers/nas/menu", None);
        }),
        ("renaming", |app| {
            world(app, "orgs");
            state::rename(app, "vps", &mut Tx::default());
        }),
        ("removing", |app| {
            world(app, "orgs");
            state::ask_remove(app, "vps", &mut Tx::default());
        }),
        ("unlinking", |app| {
            world(app, "orgs");
            state::ask_unlink(app, "local", &mut Tx::default());
        }),
        ("picking", |app| {
            world(app, "orgs");
            state::press_remote(app, "vps", &mut Tx::default());
        }),
        ("turning-off", |app| {
            world(app, "orgs");
            state::press_remote(app, "local", &mut Tx::default());
        }),
        ("cutting-off", |app| {
            world(app, "relayed");
            state::press_remote(app, "studio", &mut Tx::default());
        }),
        ("switching", |app| {
            world(app, "orgs");
            state::press_remote(app, "vps", &mut Tx::default());
            state::pick(app, "vps", state::Way::Tailscale, &mut Tx::default());
        }),
        ("pairing", |app| {
            world(app, "orgs");
            state::open_qr(app, "local", &mut Tx::default());
        }),
        ("unlocking", |app| {
            world(app, "locked");
            state::page_mut(app).row("vps").unlocking = true;
        }),
        ("checked", |app| {
            world(app, "updates");
            state::check_update(app, "beta");
            state::update_server(app, "behind");
            state::update_agents(app, "mini");
            state::ask_restart(app, "landed", &mut Tx::default());
        }),
        ("busy", |app| {
            world(app, "updates");
            state::page_mut(app).update("beta").checking = true;
            state::page_mut(app).update("behind").busy = true;
        }),
        ("new-address", |app| {
            world(app, "fixes");
            state::page_mut(app).row("moved").address = TextEdit::new("wss://new1.relay.drayhq.com");
            state::save_address(app, "moved");
        }),
    ]);
}
