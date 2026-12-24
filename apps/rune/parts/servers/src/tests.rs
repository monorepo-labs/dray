//! What the page asks its servers, and what it makes of their answers.

use std::sync::{Arc, Mutex};

use rune::Tx;
use serde_json::{Value, json};
use ui_base::{Action, App, Part, Reply, ServerAsk};

use crate::model::{LOCAL, Status};
use crate::orgs::Filter;
use crate::state::*;

type Calls = Arc<Mutex<Vec<(String, String, Value)>>>;

const RELAY: &str = "wss://m7q2xk.relay.drayhq.com";

fn org(id: &str, name: &str) -> Value {
    json!({ "id": id, "name": name, "slug": id })
}

fn linked(org: &Value) -> Value {
    json!({ "linked": { "org": org, "site": "https://drayhq.test" }, "pending": null, "error": null })
}

fn server(id: &str, status: &str) -> Value {
    json!({
        "id": id, "name": id, "named": false, "url": "", "ssh": format!("ssh {id}"), "on": true,
        "status": status, "release": "0.36.0", "kind": "linux",
    })
}

/// `add-server`, as far as this page can tell: it takes the asks that are its own.
struct Dialogs;

#[derive(Default)]
struct Asked(Vec<ServerAsk>);

impl Part for Dialogs {
    fn id(&self) -> &'static str {
        "add-server"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        let Action::Server(ask) = action else { return false };
        app.part_mut::<Asked>().0.push(ask.clone());
        true
    }
}

/// What the page has asked of the dialogs since last looked at.
fn asks(app: &mut App) -> Vec<ServerAsk> {
    std::mem::take(&mut app.part_mut::<Asked>().0)
}

/// The page, open, over `servers`. `answer` is asked first; what it leaves gets
/// a server that is linked to nothing with Remote off.
fn open(servers: Value, answer: impl Fn(&str, &str, &Value) -> Option<Reply> + Send + Sync + 'static) -> (App, Calls) {
    let mut app = App::bare();
    app.use_parts(&[&crate::Servers, &Dialogs]);
    app.store.connected();
    let calls = Calls::default();
    let seen = calls.clone();
    let cmds = [
        "server_invoke",
        "list_servers",
        "org_link_state",
        "org_link_start",
        "org_unlink",
        "get_remote_access",
        "set_remote_access",
        "share_machines",
        "set_share_machines",
        "remote_access_qr",
        "server_unfinished",
        "remove_server",
        "rename_server",
        "set_server_on",
        "set_server_beta",
        "set_server_address",
        "check_server_update",
        "update_server",
        "restart_server_now",
        "update_agents",
        "vault_status",
        "list_secrets",
    ];
    app.answer_with(&cmds, move |cmd, args| {
        let (server, cmd, args) = match cmd {
            "server_invoke" => (
                args["server"].as_str().unwrap(),
                args["cmd"].as_str().unwrap(),
                &args["args"],
            ),
            _ => (LOCAL, cmd, args),
        };
        seen.lock().unwrap().push((server.into(), cmd.into(), args.clone()));
        answer(server, cmd, args).unwrap_or_else(|| match cmd {
            "list_servers" => Ok(servers.clone()),
            "org_link_state" => Ok(json!({ "linked": null, "pending": null, "error": null })),
            "get_remote_access" => Ok(json!({ "on": false, "tailscale": false, "used": true })),
            "share_machines" => Ok(json!({ "on": true, "machines": [] })),
            _ => Ok(Value::Null),
        })
    });
    connect(&mut app);
    mount(&mut app);
    (app, calls)
}

fn asked(calls: &Calls, cmd: &str) -> Vec<(String, Value)> {
    let calls = calls.lock().unwrap();
    let of = calls.iter().filter(|c| c.1 == cmd);
    of.map(|c| (c.0.clone(), c.2.clone())).collect()
}

fn tx() -> Tx {
    Tx::default()
}

fn from(app: &mut App, server: &str, event: &str, payload: Value) {
    let args = json!({ "server": server, "event": event, "payload": payload });
    hear(app, LOCAL, "server_event", &args, &mut tx());
}

#[test]
fn reads_each_connected_server_and_no_other() {
    let list = json!([server("up", "connected"), server("down", "disconnected")]);
    let (mut app, calls) = open(list, |_, _, _| None);
    let of = |calls: &Calls| {
        asked(calls, "org_link_state")
            .into_iter()
            .map(|c| c.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(of(&calls), [LOCAL, "up"]);
    let now = json!([server("up", "connected"), server("down", "connected")]);
    hear(&mut app, LOCAL, "servers_changed", &now, &mut tx());
    assert_eq!(of(&calls), [LOCAL, "up", "down"]);
}

#[test]
fn a_shut_page_asks_nothing_and_keeps_only_the_list() {
    let (mut app, calls) = open(json!([server("up", "connected")]), |_, _, _| None);
    page_mut(&mut app).filter = Filter::Unlinked;
    unmount(&mut app, &mut Tx::default());
    let before = calls.lock().unwrap().len();
    hear(&mut app, LOCAL, "org_link_changed", &json!({}), &mut tx());
    from(&mut app, "up", "remote_access_changed", json!({ "on": true }));
    assert_eq!(calls.lock().unwrap().len(), before);
    assert_eq!(servers(&app).len(), 1);
    mount(&mut app);
    assert_eq!(page(&app).unwrap().filter, Filter::All);
}

#[test]
fn a_server_this_build_cannot_read_costs_only_its_own_row() {
    let list = json!([server("up", "connected"), { "id": 7 }, server("odd", "a_new_status")]);
    let (app, _) = open(list, |_, _, _| None);
    let ids: Vec<_> = servers(&app).iter().map(|s| (s.id.as_str(), s.status)).collect();
    assert_eq!(ids, [("up", Status::Connected), ("odd", Status::Disconnected)]);
}

#[test]
fn remembers_a_servers_org_for_when_it_cannot_be_asked() {
    let acme = org("o2", "Acme");
    let said = linked(&acme);
    let (mut app, _) = open(json!([server("up", "connected")]), move |server, cmd, _| {
        (server == "up" && cmd == "org_link_state").then(|| Ok(said.clone()))
    });
    assert_eq!(org_of(&app, "up").unwrap().name, "Acme");
    assert_eq!(app.prefs.get("dray.serverOrgs").unwrap()["up"], acme);
    assert_eq!(app.prefs.get("dray.serverOrgs").unwrap().get(LOCAL), None);
    unmount(&mut app, &mut Tx::default());
    assert_eq!(org_of(&app, "up").unwrap().id, "o2");
}

#[test]
fn a_filter_on_an_org_nothing_is_in_any_more_shows_every_org() {
    let (mut app, _) = open(json!([]), |_, cmd, _| {
        (cmd == "org_link_state").then(|| Ok(linked(&org("o1", "Personal"))))
    });
    page_mut(&mut app).filter = Filter::Org("o1".into());
    hear(&mut app, LOCAL, "servers_changed", &json!([]), &mut tx());
    assert_eq!(page(&app).unwrap().filter, Filter::Org("o1".into()));
    page_mut(&mut app).filter = Filter::Org("gone".into());
    hear(&mut app, LOCAL, "servers_changed", &json!([]), &mut tx());
    assert_eq!(page(&app).unwrap().filter, Filter::All);
}

/// Remote off on one server, having last been on over the relay, or never on.
fn off(used: bool) -> (App, Calls) {
    open(json!([server("up", "connected")]), move |_, cmd, args| match cmd {
        "get_remote_access" => Some(Ok(json!({ "on": false, "tailscale": false, "used": used }))),
        "set_remote_access" => Some(Ok(json!({
            "on": args["on"], "tailscale": args["tailscale"] == true, "used": true,
            "address": (args["on"] == true).then_some(RELAY),
        }))),
        "remote_access_qr" => Some(Ok(json!("<svg/>"))),
        _ => None,
    })
}

#[test]
fn turning_remote_on_waits_for_the_way_then_opens_the_code() {
    let (mut app, calls) = off(true);
    press_remote(&mut app, "up", &mut tx());
    assert!(page(&app).unwrap().rows["up"].picking);
    assert!(asked(&calls, "set_remote_access").is_empty());
    pick(&mut app, "up", Way::Relay, &mut tx());
    let sent = asked(&calls, "set_remote_access");
    assert_eq!(sent, [("up".to_string(), json!({ "on": true, "tailscale": false }))]);
    assert!(app.menu(&qr_menu("up")).is_some());
    assert_eq!(asked(&calls, "remote_access_qr").len(), 1);
}

#[test]
fn asks_before_switching_ways_once_remote_has_been_on() {
    let (mut app, calls) = off(true);
    press_remote(&mut app, "up", &mut tx());
    pick(&mut app, "up", Way::Tailscale, &mut tx());
    assert_eq!(page(&app).unwrap().rows["up"].switching, Some(Way::Tailscale));
    assert!(asked(&calls, "set_remote_access").is_empty());
    turn_on(&mut app, "up", Way::Tailscale, &mut tx());
    assert_eq!(asked(&calls, "set_remote_access")[0].1["tailscale"], true);
    assert_eq!(page(&app).unwrap().rows["up"].switching, None);

    let (mut app, calls) = off(false);
    press_remote(&mut app, "up", &mut tx());
    pick(&mut app, "up", Way::Tailscale, &mut tx());
    assert_eq!(asked(&calls, "set_remote_access").len(), 1);
}

#[test]
fn turning_remote_off_asks_first_and_names_no_way() {
    let (mut app, calls) = open(json!([]), |_, cmd, args| match cmd {
        "get_remote_access" => Some(Ok(json!({ "on": true, "tailscale": true, "address": RELAY }))),
        "set_remote_access" => Some(Ok(json!({ "on": args["on"], "tailscale": true }))),
        _ => None,
    });
    press_remote(&mut app, LOCAL, &mut tx());
    assert!(page(&app).unwrap().rows[LOCAL].turning_off);
    assert!(asked(&calls, "set_remote_access").is_empty());
    turn_off(&mut app, LOCAL, &mut tx());
    assert_eq!(asked(&calls, "set_remote_access")[0].1, json!({ "on": false }));
    let page = page(&app).unwrap();
    assert!(!page.remotes[LOCAL].on && !page.rows[LOCAL].turning_off);
}

#[test]
fn a_refused_switch_goes_back_and_as_in_react_says_nothing() {
    let (mut app, _) = open(json!([]), |_, cmd, _| {
        (cmd == "set_remote_access").then(|| Err(json!("no relay to be had")))
    });
    turn_on(&mut app, LOCAL, Way::Relay, &mut tx());
    let page = page(&app).unwrap();
    assert!(!page.remotes[LOCAL].on);
    assert_eq!(page.announced[LOCAL].error, None);
}

#[test]
fn a_press_moves_the_controls_and_the_servers_word_moves_the_lines() {
    let (mut app, _) = off(true);
    turn_on(&mut app, "up", Way::Relay, &mut tx());
    let on = |app: &App| {
        let page = page(app).unwrap();
        (page.remotes["up"].on, page.announced["up"].on)
    };
    assert_eq!(on(&app), (true, false));
    from(&mut app, "up", "remote_access_changed", json!({ "on": true }));
    assert_eq!(on(&app), (true, true));
}

#[test]
fn a_code_and_a_menu_go_with_their_server_and_stay_gone() {
    let (mut app, _) = off(true);
    let up = json!([server("up", "connected")]);
    turn_on(&mut app, "up", Way::Relay, &mut tx());
    assert!(!shut_orphan(&mut app) && app.menu.is_some());
    hear(
        &mut app,
        LOCAL,
        "servers_changed",
        &json!([server("up", "connecting")]),
        &mut tx(),
    );
    assert!(shut_orphan(&mut app) && app.menu.is_none());
    hear(&mut app, LOCAL, "servers_changed", &up, &mut tx());
    assert!(app.menu.is_none());

    let under = |app: &mut App, id: &str| {
        let key = format!("servers/{id}/menu");
        app.open_menu(key.clone(), ui_base::kit::At::Key(key, rune::Side::Bottom));
    };
    under(&mut app, "up");
    hear(
        &mut app,
        LOCAL,
        "servers_changed",
        &json!([server("up", "disconnected")]),
        &mut tx(),
    );
    assert!(!shut_orphan(&mut app), "a server that is down keeps its menu");
    hear(&mut app, LOCAL, "servers_changed", &json!([]), &mut tx());
    assert!(shut_orphan(&mut app));
    under(&mut app, LOCAL);
    assert!(!shut_orphan(&mut app));
    app.store.dropped("gone".into());
    assert!(shut_orphan(&mut app));
}

#[test]
fn reads_every_server_again_once_this_ones_link_is_back() {
    let (mut app, calls) = open(json!([server("up", "connected")]), |_, _, _| None);
    calls.lock().unwrap().clear();
    app.store.dropped("gone".into());
    app.store.connected();
    connect(&mut app);
    let read: Vec<_> = asked(&calls, "get_remote_access").into_iter().map(|c| c.0).collect();
    assert_eq!(read, [LOCAL, "up"]);
}

#[test]
fn a_list_asked_for_before_a_change_does_not_undo_it() {
    let (mut app, _) = open(json!([]), |_, _, _| None);
    let ids = |app: &App| servers(app).iter().map(|s| s.id.clone()).collect::<Vec<_>>();
    let list = |id: &str| json!([server(id, "connected")]);
    hear(&mut app, LOCAL, "servers_changed", &list("new"), &mut tx());
    land_list(&mut app, Ok(list("old")), &mut tx());
    assert_eq!(ids(&app), ["new"]);
    connect(&mut app);
    assert!(ids(&app).is_empty(), "a list asked for since is the newest");
}

#[test]
fn a_link_that_failed_says_so_only_on_the_page_that_asked() {
    let (mut app, _) = open(json!([server("up", "connected")]), |_, _, _| None);
    let fail = |app: &mut App, asked| land_link(app, "up", None, asked, Err(json!("no")), &mut tx());
    let first = opening(&app);
    fail(&mut app, first);
    assert_eq!(page(&app).unwrap().link_errors["up"], "no");
    unmount(&mut app, &mut tx());
    mount(&mut app);
    fail(&mut app, first);
    assert!(page(&app).unwrap().link_errors.is_empty());
}

#[test]
fn a_vault_nobody_has_heard_from_is_asked_about_once() {
    let locked = json!({ "state": "locked", "keeper": "passphrase" });
    let (mut app, calls) = open(json!([server("up", "connected")]), move |id, cmd, _| {
        (cmd == "vault_status" && id == "up").then(|| Ok(locked.clone()))
    });
    assert!(ui_vault::locked(&app, "up"));
    unmount(&mut app, &mut tx());
    mount(&mut app);
    let of_up = asked(&calls, "vault_status").into_iter().filter(|c| c.0 == "up");
    assert_eq!(of_up.count(), 1);
}

#[test]
fn a_new_address_field_leaves_with_what_was_in_it() {
    let moved = |fix: Value| {
        let mut s = server("up", "disconnected");
        s["fix"] = fix;
        json!([s])
    };
    let ask = json!({ "kind": "new_address" });
    let (mut app, _) = open(moved(ask.clone()), |_, cmd, _| {
        (cmd == "set_server_address").then(|| Err(json!("no answer there")))
    });
    page_mut(&mut app).row("up").address = rune::TextEdit::new("wss://old");
    save_address(&mut app, "up");
    hear(&mut app, LOCAL, "servers_changed", &moved(ask.clone()), &mut tx());
    assert_eq!(page(&app).unwrap().rows["up"].address.text, "wss://old");
    hear(&mut app, LOCAL, "servers_changed", &moved(Value::Null), &mut tx());
    hear(&mut app, LOCAL, "servers_changed", &moved(ask), &mut tx());
    let row = &page(&app).unwrap().rows["up"];
    assert_eq!((row.address.text.as_str(), &row.address_error), ("", &None));
}

#[test]
fn an_outcome_this_build_cannot_spell_costs_only_its_own_words() {
    let run = |label: &str, outcome: &str| json!({ "label": label, "latest": "1.0", "outcome": outcome });
    let (mut app, _) = open(json!([server("up", "connected")]), move |_, cmd, _| {
        (cmd == "update_agents").then(|| Ok(json!([run("pi", "postponed"), run("Codex", "updated")])))
    });
    update_agents(&mut app, "up");
    assert_eq!(page(&app).unwrap().updates["up"].said.as_deref(), Some("Codex 1.0"));
}

#[test]
fn the_code_shuts_with_its_address_and_never_opens_by_itself() {
    let (mut app, calls) = off(true);
    let on = json!({ "on": true, "tailscale": false, "address": RELAY });
    from(&mut app, "up", "remote_access_changed", on);
    assert!(app.menu.is_none(), "it came on at nobody's word here");
    open_qr(&mut app, "up", &mut tx());
    assert_eq!(page(&app).unwrap().qr.as_ref().unwrap().svg.as_deref(), Some("<svg/>"));
    from(&mut app, "up", "remote_access_changed", json!({ "on": false }));
    assert!(app.menu.is_none());
    assert_eq!(asked(&calls, "remote_access_qr").len(), 1);
}

#[test]
fn remove_reads_what_is_unfinished_before_it_can_be_pressed() {
    let (mut app, calls) = open(json!([server("up", "connected")]), |_, cmd, _| {
        (cmd == "server_unfinished").then(|| Ok(json!(["Fix login"])))
    });
    press_remote(&mut app, "up", &mut tx());
    ask_remove(&mut app, "up", &mut tx());
    let now = page(&app).unwrap();
    assert_eq!(now.confirming, Some(Confirm::Remove("up".into())));
    assert_eq!(now.unfinished["up"], ["Fix login"]);
    assert!(!now.rows["up"].picking, "the question took the chips' place");
    assert!(asked(&calls, "remove_server").is_empty());
    confirm(&mut app);
    assert_eq!(
        asked(&calls, "remove_server"),
        [(LOCAL.to_string(), json!({ "id": "up" }))]
    );
}

#[test]
fn a_failed_read_of_the_unfinished_still_lets_go() {
    let (mut app, _) = open(json!([server("up", "connected")]), |_, cmd, _| {
        (cmd == "server_unfinished").then(|| Err(json!("no")))
    });
    ask_remove(&mut app, "up", &mut tx());
    assert!(page(&app).unwrap().unfinished["up"].is_empty());
}

#[test]
fn an_unlink_says_the_warning_it_ended_on() {
    let (mut app, calls) = open(json!([server("up", "connected")]), |_, cmd, _| {
        (cmd == "org_unlink").then(|| Ok(json!({ "warning": "drayhq.com still lists it" })))
    });
    ask_unlink(&mut app, "up", &mut tx());
    confirm(&mut app);
    assert_eq!(asked(&calls, "org_unlink")[0].0, "up");
    assert_eq!(page(&app).unwrap().link_errors["up"], "drayhq.com still lists it");
    ask_unlink(&mut app, LOCAL, &mut tx());
    assert_eq!(page(&app).unwrap().confirming, Some(Confirm::Unlink(LOCAL.into())));
}

#[test]
fn renaming_starts_from_the_readers_own_name_alone_and_sends_what_is_left() {
    let mut named = server("named", "connected");
    named["named"] = json!(true);
    let (mut app, calls) = open(json!([server("up", "connected"), named]), |_, _, _| None);
    rename(&mut app, "named", &mut tx());
    assert_eq!(page(&app).unwrap().renaming.as_ref().unwrap().1.text, "named");
    rename(&mut app, "up", &mut tx());
    assert_eq!(page(&app).unwrap().renaming.as_ref().unwrap().1.text, "");
    commit_rename(&mut app);
    assert_eq!(asked(&calls, "rename_server")[0].1, json!({ "id": "up", "name": "" }));
    assert!(page(&app).unwrap().renaming.is_none());
}

#[test]
fn says_what_an_update_came_to() {
    let (mut app, _) = open(json!([server("up", "connected")]), |_, cmd, _| match cmd {
        "check_server_update" => Some(Ok(Value::Null)),
        "update_server" => Some(Ok(json!("current"))),
        "restart_server_now" => Some(Err(json!("it is gone"))),
        _ => None,
    });
    let said = |app: &App| page(app).unwrap().updates["up"].said.clone();
    check_update(&mut app, "up");
    assert_eq!(said(&app).as_deref(), Some("Up to date."));
    update_server(&mut app, "up");
    assert_eq!(said(&app).as_deref(), Some("No newer release is out yet."));
    ask_restart(&mut app, "up", &mut tx());
    assert_eq!(said(&app), None);
    restart(&mut app, "up");
    assert_eq!(said(&app).as_deref(), Some("it is gone"));
}

#[test]
fn a_new_address_is_taken_out_of_a_whole_connect_line() {
    let (mut app, calls) = open(json!([server("up", "disconnected")]), |_, cmd, _| {
        (cmd == "set_server_address").then(|| Err(json!("no answer there")))
    });
    save_address(&mut app, "up");
    assert!(asked(&calls, "set_server_address").is_empty(), "nothing to send yet");
    let line = format!("{RELAY} {}", "0a".repeat(32));
    page_mut(&mut app).row("up").address = rune::TextEdit::new(line);
    save_address(&mut app, "up");
    assert_eq!(
        asked(&calls, "set_server_address")[0].1,
        json!({ "id": "up", "url": RELAY })
    );
    let row = &page(&app).unwrap().rows["up"];
    assert!(!row.address_busy);
    assert_eq!(row.address_error.as_deref(), Some("no answer there"));
}

#[test]
fn the_dialogs_hear_the_orgs_as_they_move_and_go_with_the_page() {
    let (mut app, _) = open(json!([server("up", "connected")]), |id, cmd, _| {
        (cmd == "org_link_state" && id == "up").then(|| Ok(linked(&org("o1", "Acme"))))
    });
    let orgs = orgs(&app);
    assert_eq!(orgs.len(), 1);
    assert_eq!(asks(&mut app), [ServerAsk::Orgs(orgs)]);
    from(&mut app, "up", "org_link_changed", Value::Null);
    assert_eq!(asks(&mut app), [], "the same orgs are no news");
    unmount(&mut app, &mut tx());
    assert_eq!(asks(&mut app), [ServerAsk::Leave]);
}

#[test]
fn a_host_key_and_a_missing_dray_are_asked_about_with_what_the_server_said() {
    let fix = json!({ "kind": "trust_host", "host": "h", "keyType": "ED25519", "fingerprint": "SHA256:x" });
    let (mut key, mut bare) = (server("key", "disconnected"), server("bare", "disconnected"));
    key["fix"] = fix.clone();
    bare["fix"] = json!({ "kind": "install" });
    let (mut app, calls) = open(json!([key, bare]), |_, _, _| None);
    check_host_key(&mut app, "key", &mut tx());
    retry(&mut app, "bare", &mut tx());
    let (id, line) = ("key".to_string(), "ssh key".to_string());
    let trust = ServerAsk::Trust { id, line, fix };
    let (id, line, name) = ("bare".to_string(), "ssh bare".to_string(), "bare".to_string());
    assert_eq!(asks(&mut app), [trust, ServerAsk::SetUp { id, line, name }]);
    assert!(asked(&calls, "set_server_on").is_empty());
}

#[test]
fn tailscale_picked_in_a_row_turns_remote_on_over_it() {
    let (mut app, calls) = open(json!([server("up", "connected")]), |_, cmd, _| {
        (cmd == "get_remote_access").then(|| Ok(json!({ "on": false, "tailscale": false, "used": false })))
    });
    app.act(Action::Server(ServerAsk::PickTailscale("up".into())), &mut tx());
    let sent = json!({ "on": true, "tailscale": true });
    assert_eq!(asked(&calls, "set_remote_access"), [("up".to_string(), sent)]);
}
