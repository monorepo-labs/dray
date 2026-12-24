//! The state behind the tab, with every reply landed by hand.

use dray_core::harness::Harness;
use rune::{TextEdit, Tx};
use ui_base::servers::fixture::server;
use ui_base::{App, Reply, Value, json};
use ui_signin::{LOCAL, Land, Machines};

use crate::data::subtext;
use crate::state::{self, CUSTOM_PROVIDER, Form, Gh, State, Tab};

struct Held {
    server: String,
    cmd: String,
    args: Value,
    land: Land,
}

/// The calls out, and whether the box is asleep.
#[derive(Default)]
struct Wire {
    held: Vec<Held>,
    asleep: bool,
}

fn hold(app: &mut App, server: &str, cmd: &str, args: Value, land: Land) {
    app.part_mut::<Wire>().held.push(Held {
        server: server.into(),
        cmd: cmd.into(),
        args,
        land,
    });
}

fn app() -> App {
    let mut app = App::bare();
    app.use_parts(&[&crate::Accounts]);
    *app.part_mut::<Machines>() = Machines {
        name: |_, id| if id == "box" { "Box" } else { "This machine" }.into(),
        asleep: |app, id| id == "box" && app.part::<Wire>().is_some_and(|w| w.asleep),
        wake: |app, server, brief, land| hold(app, server, "wake", json!({ "brief": brief }), land),
        call: hold,
        ..Machines::default()
    };
    app
}

fn opened() -> App {
    let mut app = app();
    state::open(&mut app, None);
    app
}

/// Every call still out, oldest first.
fn out(app: &mut App) -> Vec<String> {
    app.part_mut::<Wire>().held.iter().map(|h| h.cmd.clone()).collect()
}

/// Takes the oldest call of `cmd` still out.
fn take(app: &mut App, cmd: &str) -> Held {
    let held = &mut app.part_mut::<Wire>().held;
    let at = held.iter().position(|h| h.cmd == cmd);
    held.remove(at.unwrap_or_else(|| panic!("no `{cmd}` out")))
}

/// Answers the oldest `cmd`, and says what it was asked with.
fn land(app: &mut App, cmd: &str, reply: Reply) -> Value {
    let held = take(app, cmd);
    (held.land)(app, reply, &mut Tx::default());
    held.args
}

fn tab(app: &mut App) -> &mut Tab {
    state::tab(app).expect("the tab is open")
}

fn form(app: &mut App) -> &mut Form {
    tab(app).form.as_mut().expect("the form is up")
}

fn agents(who: &str) -> Value {
    json!([{ "harness": "claude_code", "label": who, "installed": true, "accounts": [] }])
}

fn rows(app: &App) -> Option<&Vec<ui_signin::AgentAccounts>> {
    let tab = app.part::<State>()?.tab.as_ref()?;
    tab.accounts(app).agents.as_deref()
}

/// Why the last read or write of an account failed.
fn error(app: &App) -> Option<&str> {
    let tab = app.part::<State>()?.tab.as_ref()?;
    tab.accounts(app).error.as_deref()
}

fn busy(app: &App) -> bool {
    app.part::<State>().and_then(|s| s.tab.as_ref()).unwrap().busy(app)
}

fn again(app: &App) -> bool {
    let tab = app.part::<State>().and_then(|s| s.tab.as_ref()).unwrap();
    tab.form.as_ref().unwrap().again(tab.options(app))
}

fn shown(app: &mut App) -> Option<String> {
    Some(rows(app)?.first()?.label.clone())
}

/// pi: some providers of its own, and any other by name.
fn pi() -> Value {
    json!([{
        "harness": "pi", "label": "pi", "installed": true, "accounts": [],
        "providers": [{ "id": "anthropic", "label": "Anthropic" }], "providerFreeform": true,
    }])
}

fn key_option() -> Value {
    json!({ "id": "api_key", "label": "API key", "needsKey": true })
}

fn browser_option() -> Value {
    json!({ "id": "oauth", "label": "Browser", "command": "pi" })
}

fn with_agents(list: Value) -> App {
    let mut app = opened();
    land(&mut app, "agent_accounts", Ok(list));
    land(&mut app, "recheck_gh", Ok(json!(false)));
    app
}

/// The form on pi's Anthropic with both ways in offered.
fn with_form(auth: Option<&str>, reauth: bool) -> App {
    let mut app = with_agents(pi());
    let form = Form::new(Harness::Pi, Some("anthropic".into()), auth.map(String::from), reauth);
    state::start_form(&mut app, form);
    let options = json!([browser_option(), key_option()]);
    land(&mut app, "agent_auth_options", Ok(options));
    app
}

/// The box on the list, as one of Dray Cloud's or not.
fn away(app: &mut App, cloud: bool) {
    app.machines.servers.list = vec![server("box", json!({ "cloud": cloud }))];
}

#[test]
fn the_newest_read_wins_whatever_order_they_land_in() {
    let mut app = opened();
    state::refresh(&mut app);
    let first = take(&mut app, "agent_accounts");
    land(&mut app, "agent_accounts", Ok(agents("new")));
    (first.land)(&mut app, Ok(agents("old")), &mut Tx::default());
    assert_eq!(shown(&mut app).as_deref(), Some("new"));
}

#[test]
fn a_read_from_a_visit_that_ended_is_kept_for_the_next_one() {
    let mut app = opened();
    state::close(&mut app, None);
    land(&mut app, "agent_accounts", Ok(agents("late")));
    assert!(state::tab(&mut app).is_none());
    state::open(&mut app, None);
    assert_eq!(shown(&mut app).as_deref(), Some("late"));
}

#[test]
fn a_failed_refresh_leaves_the_rows_and_says_why() {
    let mut app = with_agents(agents("here"));
    state::refresh(&mut app);
    land(&mut app, "agent_accounts", Err(json!("no answer")));
    assert_eq!(shown(&mut app).as_deref(), Some("here"));
    assert_eq!(error(&app), Some("no answer"));
}

#[test]
fn closing_the_install_dialog_leaves_the_settings_tab() {
    let mut app = opened();
    state::close(&mut app, Some("box"));
    assert!(state::tab(&mut app).is_some());
    // From one server's install to the next: the last one's end is not this one's.
    state::open(&mut app, Some("box"));
    state::open(&mut app, Some("den"));
    state::close(&mut app, Some("box"));
    assert_eq!(tab(&mut app).server, "den");
}

#[test]
fn another_server_never_shows_this_ones_rows() {
    let mut app = with_agents(agents("mine"));
    away(&mut app, false);
    state::set_server(&mut app, "box");
    assert_eq!(shown(&mut app), None);
    let asked = take(&mut app, "agent_accounts");
    assert_eq!((asked.server.as_str(), &asked.args), ("box", &json!({ "cwd": "" })));
    state::set_server(&mut app, LOCAL);
    assert_eq!(shown(&mut app).as_deref(), Some("mine"));
    (asked.land)(&mut app, Ok(agents("theirs")), &mut Tx::default());
    assert_eq!(shown(&mut app).as_deref(), Some("mine"));
}

#[test]
fn a_sleeping_cloud_machine_is_woken_once_per_pick() {
    let mut app = with_agents(agents("mine"));
    away(&mut app, true);
    app.part_mut::<Wire>().asleep = true;
    state::set_server(&mut app, "box");
    assert!(tab(&mut app).wake.starting);
    let wakes = |app: &mut App| out(app).iter().filter(|c| *c == "wake").count();
    assert_eq!(wakes(&mut app), 1);
    land(&mut app, "wake", Err(json!("no room")));
    let why = "Couldn't start Box: no room";
    assert_eq!(tab(&mut app).wake.error.as_deref(), Some(why));
    state::refresh(&mut app);
    assert_eq!(wakes(&mut app), 0);

    state::wake(&mut app);
    // It could not say which agents it has while asleep.
    let asked = |app: &mut App| out(app).iter().filter(|c| *c == "agent_availability").count();
    while asked(&mut app) > 0 {
        land(&mut app, "agent_availability", Err(json!("not connected")));
    }
    let before = out(&mut app).iter().filter(|c| *c == "agent_accounts").count();
    app.part_mut::<Wire>().asleep = false;
    assert_eq!(land(&mut app, "wake", Ok(json!(null))), json!({ "brief": true }));
    assert!(!tab(&mut app).wake.starting);
    let after = out(&mut app).iter().filter(|c| *c == "agent_accounts").count();
    assert_eq!(after, before + 1);
    assert_eq!(asked(&mut app), 1);
}

#[test]
fn a_wake_that_lands_after_moving_on_says_nothing() {
    let mut app = with_agents(agents("mine"));
    away(&mut app, true);
    app.part_mut::<Wire>().asleep = true;
    state::set_server(&mut app, "box");
    state::set_server(&mut app, LOCAL);
    land(&mut app, "wake", Err(json!("no room")));
    assert_eq!(tab(&mut app).wake.error, None);
}

#[test]
fn gh_is_missing_signed_out_or_somebody() {
    let mut app = opened();
    land(&mut app, "recheck_gh", Ok(json!(false)));
    assert_eq!(tab(&mut app).github.account, Some(Gh::Missing));

    let mut read = |view: Value| {
        state::refresh(&mut app);
        land(&mut app, "recheck_gh", Ok(json!(true)));
        land(&mut app, "get_integrations", Ok(view));
        match &tab(&mut app).github.account {
            Some(Gh::Account(a)) => subtext(a),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(read(json!({ "github": null })).as_deref(), Some("Not signed in"));
    let ada = json!({ "github": { "userId": "ada" } });
    assert_eq!(read(ada).as_deref(), Some("ada"));
}

#[test]
fn the_method_in_use_is_picked_else_the_only_one() {
    let mut app = with_form(Some("api_key"), true);
    assert_eq!(form(&mut app).auth.as_deref(), Some("api_key"));
    let mut app = with_form(None, false);
    assert_eq!(form(&mut app).auth, None);
    let one = |v: Value| serde_json::from_value::<ui_signin::AuthOption>(v).expect("an option");
    form(&mut app).land_options(&[one(key_option())]);
    assert_eq!(form(&mut app).auth.as_deref(), Some("api_key"));
    // A provider that takes only the other way strands that pick.
    form(&mut app).land_options(&[one(browser_option())]);
    assert_eq!(form(&mut app).auth.as_deref(), Some("oauth"));
}

#[test]
fn it_reauthorizes_only_while_on_the_method_in_use() {
    let mut app = with_form(Some("api_key"), true);
    assert!(again(&app));
    form(&mut app).auth = Some("oauth".into());
    assert!(!again(&app));
    let app = with_form(None, true);
    assert!(again(&app));
    let app = with_form(Some("api_key"), false);
    assert!(!again(&app));
}

#[test]
fn a_typed_provider_asks_for_its_own_methods() {
    let mut app = with_form(None, false);
    form(&mut app).provider = Some(CUSTOM_PROVIDER.into());
    state::read_options(&mut app);
    let asked = take(&mut app, "agent_auth_options");
    assert_eq!(asked.args, json!({ "harness": "pi", "provider": null }));

    form(&mut app).typed = TextEdit::new(" openrouter ");
    state::read_options(&mut app);
    let args = land(&mut app, "agent_auth_options", Ok(json!([key_option()])));
    assert_eq!(args["provider"], "openrouter");
    (asked.land)(&mut app, Ok(json!([browser_option()])), &mut Tx::default());
    assert_eq!(form(&mut app).auth.as_deref(), Some("api_key"));
    // The same provider again asks nothing.
    state::read_options(&mut app);
    assert!(!out(&mut app).contains(&"agent_auth_options".into()));
}

#[test]
fn save_waits_for_all_the_method_needs() {
    let mut app = with_form(None, false);
    let ready = |app: &mut App| {
        let tab = app.part::<State>().and_then(|s| s.tab.as_ref()).unwrap();
        let (form, agent) = tab.signing_in(app).expect("the form is up");
        form.ready(agent, tab.options(app))
    };
    assert!(!ready(&mut app));
    form(&mut app).auth = Some("oauth".into());
    assert!(ready(&mut app));
    form(&mut app).auth = Some("api_key".into());
    form(&mut app).key.text = "  ".into();
    assert!(!ready(&mut app));
    form(&mut app).key.text = "test-key".into();
    assert!(ready(&mut app));
    form(&mut app).provider = Some(CUSTOM_PROVIDER.into());
    assert!(!ready(&mut app));
}

#[test]
fn an_agent_that_lists_no_providers_wants_a_name_with_its_key() {
    let mut app = with_agents(json!([{
        "harness": "opencode", "label": "OpenCode", "installed": true, "providerFreeform": true,
    }]));
    state::start_form(&mut app, Form::new(Harness::OpenCode, None, None, false));
    land(&mut app, "agent_auth_options", Ok(json!([key_option()])));
    form(&mut app).key.text = "test-key".into();
    state::submit_form(&mut app);
    assert!(!out(&mut app).contains(&"add_agent_account".into()));
    form(&mut app).typed = TextEdit::new("groq");
    state::submit_form(&mut app);
    let args = take(&mut app, "add_agent_account").args;
    let sent = json!({ "harness": "opencode", "provider": "groq", "auth": "api_key", "key": "test-key" });
    assert_eq!(args, sent);
}

#[test]
fn a_saved_key_closes_the_form_once_the_rows_are_in() {
    let mut app = with_form(Some("api_key"), true);
    form(&mut app).key.text = "test-key".into();
    state::submit_form(&mut app);
    // A second press while the first is out does nothing.
    state::submit_form(&mut app);
    land(&mut app, "add_agent_account", Ok(json!(null)));
    assert!(!out(&mut app).contains(&"add_agent_account".into()));
    assert!(tab(&mut app).form.is_some());
    land(&mut app, "agent_accounts", Ok(pi()));
    assert!(tab(&mut app).form.is_none());
}

#[test]
fn a_refused_key_keeps_the_form_and_what_was_typed() {
    let mut app = with_form(Some("api_key"), true);
    form(&mut app).key.text = "test-ke".into();
    state::submit_form(&mut app);
    land(&mut app, "add_agent_account", Err(json!("That key looks cut short.")));
    let why = "That key looks cut short.";
    assert_eq!(error(&app), Some(why));
    land(&mut app, "agent_accounts", Ok(pi()));
    assert_eq!(form(&mut app).key.text.as_str(), "test-ke");
    // Coming back with the key whole is no answer to it. Refresh is.
    assert_eq!(error(&app), Some(why));
    state::focused(&mut app);
    land(&mut app, "agent_accounts", Ok(pi()));
    assert_eq!(error(&app), Some(why));
    state::refresh(&mut app);
    assert_eq!(error(&app), None);
}

#[test]
fn a_terminal_that_will_not_open_says_so_under_the_command() {
    let mut app = with_form(None, false);
    form(&mut app).auth = Some("oauth".into());
    state::run_form(&mut app);
    assert!(form(&mut app).running.is_some());
    let args = land(&mut app, "run_agent_login", Err(json!("no terminal")));
    let sent = json!({ "harness": "pi", "provider": "anthropic", "auth": "oauth", "cwd": "" });
    assert_eq!(args, sent);
    assert!(form(&mut app).running.is_none());
    assert_eq!(form(&mut app).run_failed.as_deref(), Some("no terminal"));
}

#[test]
fn a_run_that_fails_late_says_nothing_on_the_next_form() {
    let mut app = with_form(Some("oauth"), true);
    state::run_form(&mut app);
    state::leave_form(&mut app);
    let next = Form::new(Harness::Pi, Some("anthropic".into()), Some("oauth".into()), true);
    state::start_form(&mut app, next);
    land(&mut app, "agent_auth_options", Ok(json!([browser_option()])));
    state::run_form(&mut app);
    land(&mut app, "run_agent_login", Err(json!("no terminal")));
    assert!(form(&mut app).running.is_some());
    assert_eq!(form(&mut app).run_failed, None);
}

/// The terminal is on the reader's own screen, so the app's own server is told
/// which one to log in to, and that one is never asked.
#[test]
fn another_servers_sign_ins_are_this_machines_to_run() {
    let mut app = opened();
    away(&mut app, false);
    state::set_server(&mut app, "box");
    // This machine's rows first, then the box's.
    land(&mut app, "agent_accounts", Ok(json!([])));
    land(&mut app, "agent_accounts", Ok(pi()));
    let form_ = Form::new(Harness::Pi, Some("anthropic".into()), Some("oauth".into()), true);
    state::start_form(&mut app, form_);
    land(&mut app, "agent_auth_options", Ok(json!([browser_option()])));
    state::run_form(&mut app);
    let asked = take(&mut app, "run_server_login");
    let sent = json!({ "server": "box", "harness": "pi", "provider": "anthropic", "auth": "oauth" });
    assert_eq!((asked.server.as_str(), asked.args), ("local", sent));

    state::sign_in_github(&mut app);
    let asked = take(&mut app, "run_gh_login");
    assert_eq!(
        (asked.server.as_str(), asked.args),
        ("local", json!({ "server": "box" }))
    );
    state::set_server(&mut app, LOCAL);
    state::sign_in_github(&mut app);
    let asked = take(&mut app, "run_gh_login");
    assert_eq!(
        (asked.server.as_str(), asked.args),
        ("local", json!({ "server": null }))
    );
}

#[test]
fn leaving_the_form_reads_the_rows_again() {
    let mut app = with_form(None, false);
    state::leave_form(&mut app);
    assert!(tab(&mut app).form.is_none());
    assert_eq!(out(&mut app).iter().filter(|c| *c == "agent_accounts").count(), 1);
}

#[test]
fn signing_out_reads_the_rows_again() {
    let mut app = with_agents(pi());
    state::sign_out(&mut app, Harness::Pi, Some("anthropic"));
    assert!(busy(&app));
    let args = land(&mut app, "sign_out_agent", Ok(json!(null)));
    assert_eq!(args, json!({ "harness": "pi", "provider": "anthropic" }));
    assert!(out(&mut app).contains(&"agent_accounts".into()));
}

#[test]
fn signing_out_and_leaving_still_moves_the_kept_rows() {
    let mut app = with_agents(agents("in"));
    state::sign_out(&mut app, Harness::ClaudeCode, None);
    state::close(&mut app, None);
    land(&mut app, "sign_out_agent", Ok(json!(null)));
    land(&mut app, "agent_accounts", Ok(agents("out")));
    state::open(&mut app, None);
    assert_eq!(shown(&mut app).as_deref(), Some("out"));
}

#[test]
fn the_form_takes_what_the_list_remembered_with_it() {
    let mut app = with_agents(pi());
    state::state(&mut app).merge_refused.insert("dev".into(), "no".into());
    let tab_ = tab(&mut app);
    tab_.confirming = Some("pi:anthropic".into());
    tab_.acp.command = TextEdit::new("half a comm");
    tab_.acp.error = Some("not found".into());
    state::start_form(&mut app, Form::new(Harness::Pi, None, None, false));
    assert!(state::state(&mut app).merge_refused.is_empty());
    let tab = tab(&mut app);
    assert!(tab.acp.command.text.is_empty());
    assert_eq!(tab.acp.error.as_deref(), Some("not found"));
    assert_eq!(tab.confirming.as_deref(), Some("pi:anthropic"));
}

#[test]
fn agents_are_asked_in_the_tasks_folder_or_the_projects() {
    let project = |path: &str, at: &str| json!({ "path": path, "name": path, "lastSelected": at });
    let mut app = app();
    app.store.land_projects(json!([
        project("/old", "2026-01-01T00:00:00Z"),
        project("/new", "2026-01-02T00:00:00Z"),
    ]));
    state::open(&mut app, None);
    assert_eq!(take(&mut app, "agent_accounts").args["cwd"], "/new");
    state::state(&mut app).tab = None;
    // A folder on another machine is no place to ask this one in.
    app.store.project = Some("dray://box/far".into());
    state::open(&mut app, None);
    assert_eq!(take(&mut app, "agent_accounts").args["cwd"], "");
    state::state(&mut app).tab = None;
    app.store.project = Some("/picked".into());
    state::open(&mut app, None);
    assert_eq!(take(&mut app, "agent_accounts").args["cwd"], "/picked");
    state::state(&mut app).tab = None;
    // Another server is asked in its own home.
    state::open(&mut app, Some("box"));
    assert_eq!(take(&mut app, "agent_accounts").args["cwd"], "");
}

fn availability(added: bool) -> Value {
    let mut list = vec![
        json!({ "harness": "claude_code", "available": true }),
        json!({ "harness": "grok", "available": false }),
    ];
    if added {
        list.push(json!({ "harness": "acp:goose", "available": true, "acp": {} }));
    }
    json!(list)
}

#[test]
fn an_added_agent_shows_once_the_server_lists_it() {
    let mut app = opened();
    land(&mut app, "agent_availability", Ok(availability(false)));
    state::read_registry(&mut app);
    land(
        &mut app,
        "acp_registry",
        Ok(json!([{ "id": "goose", "label": "Goose" }])),
    );
    assert_eq!(tab(&mut app).registry().map(<[_]>::len), Some(1));
    // Held for the visit.
    state::read_registry(&mut app);
    assert!(!out(&mut app).contains(&"acp_registry".into()));

    state::add_registry_agent(&mut app, "goose");
    assert!(tab(&mut app).acp.adding);
    assert_eq!(
        land(&mut app, "acp_agent_add", Ok(json!(null))),
        json!({ "id": "goose" })
    );
    assert!(!tab(&mut app).acp.adding);
    land(&mut app, "agent_availability", Ok(availability(true)));
    assert_eq!(state::state(&mut app).added().count(), 1);

    state::remove_agent(&mut app, "acp:goose");
    let args = land(&mut app, "acp_agent_remove", Err(json!("in use")));
    assert_eq!(args, json!({ "id": "goose" }));
    assert!(tab(&mut app).acp.removing.is_empty());
    assert_eq!(tab(&mut app).acp.error.as_deref(), Some("in use"));

    state::remove_agent(&mut app, "acp:goose");
    land(&mut app, "acp_agent_remove", Ok(json!(null)));
    // Waits until the section has gone, then is done for good.
    assert!(!tab(&mut app).acp.removing.is_empty());
    land(&mut app, "agent_availability", Ok(availability(false)));
    assert!(tab(&mut app).acp.removing.is_empty());
}

#[test]
fn a_refused_command_keeps_the_dialog_and_the_command() {
    let mut app = opened();
    let acp = &mut tab(&mut app).acp;
    (acp.dialog, acp.command) = (true, TextEdit::new("  "));
    state::add_custom_agent(&mut app);
    assert!(!out(&mut app).contains(&"acp_agent_add_custom".into()));

    tab(&mut app).acp.command = TextEdit::new(" omp acp ");
    state::add_custom_agent(&mut app);
    let args = land(&mut app, "acp_agent_add_custom", Err(json!("not found")));
    assert_eq!(args, json!({ "command": "omp acp" }));
    let acp = &tab(&mut app).acp;
    assert!(acp.dialog && !acp.saving && !acp.adding);
    assert_eq!(acp.error.as_deref(), Some("not found"));

    state::add_custom_agent(&mut app);
    land(&mut app, "acp_agent_add_custom", Ok(json!(null)));
    let acp = &tab(&mut app).acp;
    assert!(!acp.dialog && acp.command.text.is_empty() && acp.error.is_none());
}

#[test]
fn coming_back_looks_again_for_missing_agents_at_most_so_often() {
    let mut app = opened();
    land(&mut app, "agent_availability", Ok(availability(false)));
    state::focused(&mut app);
    assert_eq!(
        land(&mut app, "recheck_agent", Ok(json!(true))),
        json!({ "harness": "grok" })
    );
    land(&mut app, "agent_availability", Ok(availability(false)));
    state::focused(&mut app);
    assert!(!out(&mut app).contains(&"recheck_agent".into()));
}

#[test]
fn an_agent_installed_meanwhile_reaches_the_rest_of_the_app() {
    let mut app = opened();
    let grok = |app: &App| Some(app.store.agents.as_ref()?.first()?.available);
    let list = |there: bool| json!([{ "harness": "grok", "label": "Grok", "available": there, "reason": "" }]);
    land(&mut app, "agent_availability", Ok(list(false)));
    assert_eq!(grok(&app), Some(false));
    state::focused(&mut app);
    land(&mut app, "recheck_agent", Ok(json!(true)));
    land(&mut app, "agent_availability", Ok(list(true)));
    assert_eq!(grok(&app), Some(true));
}

#[test]
fn a_failed_look_leaves_every_agent_as_it_was() {
    let mut app = opened();
    land(&mut app, "agent_availability", Ok(availability(true)));
    state::reread_availability(&mut app, "local");
    land(&mut app, "agent_availability", Err(json!("no answer")));
    assert_eq!(state::state(&mut app).added().count(), 1);
}

#[test]
fn a_bot_that_may_not_merge_says_why_until_the_next_try() {
    let mut app = opened();
    state::set_auto_merge(&mut app, "box", "dev", true);
    let asked = take(&mut app, "set_bot_auto_merge");
    assert_eq!(
        (asked.server.as_str(), asked.args),
        ("box", json!({ "id": "dev", "on": true }))
    );
    (asked.land)(&mut app, Err(json!("not this agent")), &mut Tx::default());
    let refused = |app: &mut App| app.part_mut::<State>().merge_refused.get("dev").cloned();
    assert_eq!(refused(&mut app).as_deref(), Some("not this agent"));
    state::set_auto_merge(&mut app, "box", "dev", true);
    assert_eq!(refused(&mut app), None);
}

#[test]
fn a_press_on_the_form_leaves_the_caret_in_the_key() {
    let mut app = with_form(Some("api_key"), false);
    app.stage((640.0, 500.0), |app| {
        let tab = app.part::<State>().and_then(|s| s.tab.as_ref()).unwrap();
        rune::col().size(640.0, 500.0).children(crate::list::view(app, tab))
    });
    let mut rt = ui_base::offscreen(app);
    rt.frame(0.1);
    for key in ["form/key/text", "form/title"] {
        rt.click(key);
        rt.frame(0.1);
        rt.frame(0.1);
        let focused = rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
        assert_eq!(focused.as_deref(), Some("form/key/text"), "after a press on {key}");
    }
}

#[test]
fn an_agent_added_elsewhere_is_read_from_there() {
    let mut app = opened();
    away(&mut app, false);
    app.part_mut::<Wire>().held.clear();
    app.heard_from("box", "acp_agents_changed", json!(null), &mut Tx::default());
    assert_eq!(take(&mut app, "agent_availability").server, "box");
}
