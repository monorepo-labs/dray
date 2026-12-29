//! `./snap assistants`: the account card, then the assistants on Settings' MCP tab.

use part_assistants::model::Reach;
use part_assistants::roster::Change;
use part_assistants::{Assistants, account, section};
use rune::{El, Side, col, row};
use ui_base::kit::At;
use ui_base::theme::Theme;
use ui_base::{App, Place, Value, json, snapshot};
use ui_settings_rows::with_heading;

fn answers() -> Vec<(&'static str, Value)> {
    let held = include_str!("../fixtures/assistants.json");
    vec![
        ("account_state", account(json!({}))),
        ("org_link_state", json!({ "linked": { "serverName": "Mac" } })),
        (
            "mcp_assistants",
            serde_json::from_str(held).expect("the fixture is JSON"),
        ),
        ("mcp_set_servers", Value::Null),
        ("mcp_sign_out", Value::Null),
        ("account_sign_out", Value::Null),
    ]
}

/// Ada, signed in with GitHub and Google, with `more` over the top.
fn account(more: Value) -> Value {
    let mut user = json!({
        "id": "u1", "name": "Ada Lovelace", "email": "ada@example.com",
        "image": null, "providers": ["google", "github"],
    });
    if let (Some(user), Value::Object(more)) = (user.as_object_mut(), more) {
        user.extend(more);
    }
    json!({ "user": user })
}

/// Everything answered as usual bar `cmd`.
fn answer(app: &mut App, cmd: &str, with: Value) {
    let mut all = answers();
    all.retain(|(name, _)| *name != cmd);
    all.push((cmd, with));
    app.answers(&all.iter().map(|(c, v)| (*c, v.clone())).collect::<Vec<_>>());
}

fn setup(app: &mut App) {
    app.use_parts(&[&Assistants]);
    app.store.connected();
    app.answers(&answers());
}

/// Settings' column of tabs, 240 with 8 either side.
fn card(app: &mut App) {
    setup(app);
    app.stage((240.0, 220.0), |app| {
        let look: &Theme = app.look();
        col()
            .w_full()
            .h_full()
            .px(8.0)
            .fill(look.frame())
            .children(app.draw(Place::SettingsAccount))
    });
}

fn as_user(app: &mut App, more: Value) {
    card(app);
    answer(app, "account_state", account(more));
}

/// The settings page's own column.
fn page(app: &mut App) {
    setup(app);
    app.stage((720.0, 420.0), sheet);
}

/// The page, then `then` once its list has landed: a menu or a question belongs
/// to a row, and goes with one that isn't there.
fn page_then(app: &mut App, then: fn(&mut App)) {
    page(app);
    app.part_mut::<Then>().0 = Some(then);
    app.stage((720.0, 420.0), |app| {
        sheet(app).child(rune::el().on_mount(|app: &mut App, _| {
            if let Some(then) = app.part_mut::<Then>().0.take() {
                then(app);
            }
        }))
    });
}

#[derive(Default)]
struct Then(Option<fn(&mut App)>);

/// The Connect dialog, which centres on the window.
fn dialog(app: &mut App, copied: Option<section::Copied>) {
    setup(app);
    app.part_mut::<Copy>().0 = copied;
    app.stage((1200.0, 800.0), |app| {
        // Once the list has landed: it takes the dialog of an empty one down.
        let up = rune::el().on_mount(|app: &mut App, _| {
            let copied = app.part_mut::<Copy>().0;
            let state = app.part_mut::<section::State>();
            state.connecting = true;
            state.copied = copied;
        });
        sheet(app).items_center().child(up)
    });
}

#[derive(Default)]
struct Copy(Option<section::Copied>);

fn sheet(app: &App) -> El {
    let look: &Theme = app.look();
    let (tab, heading) = with_heading(|| app.draw(Place::SettingsTab("mcp")));
    let head = row().w_full().h(32.0).justify_end().children(heading.actions);
    let column = col().w_full().max_w(688.0).gap(16.0).child(head).children(tab);
    col().w_full().h_full().padding(16.0).fill(look.sheet()).child(column)
}

fn servers_menu(app: &mut App, id: &str) {
    let key = format!("assistant/{id}/servers");
    app.open_menu(key.clone(), At::Key(key, Side::Bottom));
}

fn listing(assistants: Value, servers: Value) -> Value {
    json!({ "url": "https://mcp.drayhq.com", "assistants": assistants, "servers": servers })
}

fn main() {
    // SAFETY: nothing else runs yet.
    unsafe { std::env::set_var("VITE_DRAY_SIGN_IN", "1") };
    snapshot::run(&[
        ("card", card),
        ("card-menu", |app| {
            card(app);
            app.open_menu("account/menu", At::Key("account/trigger".into(), Side::Bottom));
        }),
        ("card-menu-email", |app| {
            as_user(app, json!({ "providers": null }));
            app.open_menu("account/menu", At::Key("account/trigger".into(), Side::Bottom));
        }),
        ("card-long", |app| {
            as_user(
                app,
                json!({ "name": "Augusta Ada King, Countess of Lovelace", "email": "augusta.ada.king.lovelace@analytical-engines.example" }),
            );
        }),
        ("card-no-email", |app| {
            as_user(app, json!({ "name": "ada", "email": null }))
        }),
        ("card-signed-out", |app| {
            card(app);
            answer(app, "account_state", json!({ "user": null }));
        }),
        ("card-ask", |app| {
            card(app);
            app.stage((1200.0, 800.0), |app| {
                let look: &Theme = app.look();
                col()
                    .w_full()
                    .h_full()
                    .fill(look.sheet())
                    .child(col().w(240.0).px(8.0).children(app.draw(Place::SettingsAccount)))
            });
            app.part_mut::<account::State>().asking = true;
        }),
        ("list", page),
        ("menu", |app| {
            page_then(app, |app| servers_menu(app, "a2"));
        }),
        ("menu-any", |app| {
            page_then(app, |app| servers_menu(app, "a1"));
        }),
        ("menu-no-servers", |app| {
            page_then(app, |app| servers_menu(app, "a1"));
            let one = json!([{ "id": "a1", "name": "Claude", "access": "full", "servers": [], "usedAt": "2026-01-01T09:00:00Z" }]);
            answer(app, "mcp_assistants", listing(one, json!([])));
        }),
        ("menu-long", |app| {
            page_then(app, |app| servers_menu(app, "a1"));
            let one = json!([{ "id": "a1", "name": "Claude", "access": "full", "servers": ["s1"], "usedAt": "2026-01-01T09:00:00Z" }]);
            let servers: Vec<_> = (0..60)
                .map(|i| json!({ "id": format!("s{i}"), "name": format!("Box {i}"), "org": "Home" }))
                .collect();
            answer(app, "mcp_assistants", listing(one, json!(servers)));
        }),
        ("asking", |app| {
            page_then(app, |app| {
                app.part_mut::<section::State>().asking.insert("a2".into());
            });
        }),
        ("empty", |app| {
            page(app);
            answer(app, "mcp_assistants", listing(json!([]), json!([])));
        }),
        ("long", |app| {
            page_then(app, |app| servers_menu(app, "a1"));
            let name = "An assistant that calls itself by a very long name indeed, version 2026.1 (enterprise preview)";
            let one = json!([{ "id": "a1", "name": name, "access": "read", "servers": ["s1"], "usedAt": "2025-05-04T12:00:00Z" }]);
            let server =
                json!([{ "id": "s1", "name": "Build machine in the cupboard under the stairs", "org": "Home" }]);
            answer(app, "mcp_assistants", listing(one, server));
        }),
        ("many", |app| {
            page(app);
            let many: Vec<_> = (0..200)
                .map(|i| json!({ "id": format!("m{i}"), "name": format!("Assistant {i}"), "access": "full", "servers": "any", "usedAt": "2026-01-01T09:00:00Z" }))
                .collect();
            answer(app, "mcp_assistants", listing(json!(many), json!([])));
        }),
        ("failed", |app| {
            page_then(app, |app| section::change(app, Change::Reach("a2".into(), Reach::Any)));
            let held = answers();
            let cmds: Vec<_> = held.iter().map(|(cmd, _)| *cmd).collect();
            app.answer_with(&cmds, move |cmd, _| match held.iter().find(|(name, _)| *name == cmd) {
                Some((_, reply)) if cmd != "mcp_set_servers" => Ok(reply.clone()),
                _ => Err(json!("Could not reach drayhq.com")),
            });
        }),
        ("connect", |app| dialog(app, None)),
        ("connect-copied", |app| dialog(app, Some(section::Copied::Url))),
        ("unread", |app| {
            page(app);
            let held = answers();
            let cmds: Vec<_> = held.iter().map(|(cmd, _)| *cmd).collect();
            app.answer_with(&cmds, move |cmd, _| match held.iter().find(|(name, _)| *name == cmd) {
                Some((_, reply)) if cmd != "mcp_assistants" => Ok(reply.clone()),
                _ => Err(json!("Couldn't reach drayhq.com")),
            });
        }),
        ("signed-out", |app| {
            page(app);
            answer(app, "account_state", json!({ "user": null }));
        }),
    ]);
}
