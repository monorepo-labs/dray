use super::*;
use crate::{NewTask, Server, machines};
use ui_base::{fixture, store};

const DRAY: &str = fixture::DRAY;
const SITE: &str = fixture::SITE;
const REMOTE: &str = "github.com/ada/dray";

fn project(path: &str, last: &str, remote: Option<&str>) -> Value {
    json!({ "path": path, "name": "p", "space": null, "lastSelected": last, "remote": remote })
}
fn branches(current: &str, dirty: u32) -> Value {
    json!({ "current": current, "branches": ["main", "next"], "remoteBranches": [], "defaultBase": "origin/main", "dirty": dirty })
}

/// Connected, with two projects and this answer to every read of branches.
fn app_with(branches_: Value, more: &[(&str, Value)]) -> App {
    let mut app = App::with_parts(&[&NewTask]);
    fixture::world(&mut app);
    let mut answers = vec![
        (
            "list_projects",
            json!([
                project(DRAY, "2026-01-02", Some(REMOTE)),
                project(SITE, "2026-01-01", None)
            ]),
        ),
        ("list_branches", branches_),
        ("list_drafts", json!([])),
        ("save_draft", Value::Null),
        ("delete_draft", Value::Null),
        ("sandbox_accounts", json!([])),
        ("sandbox_plugins", json!([])),
        ("prewarm_session", Value::Null),
        ("drop_prewarm", Value::Null),
        ("set_last_selected_project", Value::Null),
    ];
    answers.retain(|(cmd, _)| !more.iter().any(|(c, _)| c == cmd));
    answers.extend(more.iter().cloned());
    app.answers(&answers);
    connected(&mut app);
    app
}
fn app() -> App {
    app_with(branches("main", 0), &[])
}
fn act(app: &mut App, action: Action) {
    app.act(action, &mut Tx::default());
}
fn typed(app: &mut App, key: Option<&str>, text: &str) {
    act(app, Action::Typed(key.map(Into::into), text.into()));
}
fn draft(id: &str, prompt: &str) -> Value {
    json!({
        "id": id, "prompt": prompt, "projectPath": SITE, "harness": "codex", "model": "gpt", "effort": "high",
        "permissionMode": "plan", "fast": true, "useWorktree": true, "base": "next", "created": "2026-01-01T00:00:00Z",
    })
}
fn drafts(app: &App) -> Vec<&str> {
    start(app).drafts.iter().map(|d| d.title.as_str()).collect()
}

#[test]
fn opens_on_the_project_last_picked_and_its_branch() {
    let app = app();
    assert_eq!(start(&app).project.as_deref(), Some(DRAY));
    assert_eq!(start(&app).branch.as_deref(), Some("main"));
}

#[test]
fn picking_a_project_stamps_it_newest_and_a_stand_in_reads_no_branches() {
    let mut app = app();
    act(&mut app, Action::PickProject(Some(SITE.into())));
    let last = store_last(&app);
    assert_eq!(last, SITE);
    act(
        &mut app,
        Action::PickProject(Some("/h/.dray/scratch/2026-01-01-a1b2c3".into())),
    );
    assert_eq!(start(&app).project.as_deref(), Some("/:no-project"));
    assert!(start(&app).branches.is_none());
    assert_eq!(store_last(&app), SITE);
}
fn store_last(app: &App) -> String {
    groups::last_selected(&app.store.projects).unwrap().path.clone()
}

#[test]
fn a_clean_tree_switches_and_a_dirty_one_waits_on_the_reader() {
    let checkout = ("checkout_branch", branches("next", 0));
    let mut clean = app_with(branches("main", 0), std::slice::from_ref(&checkout));
    select_branch(&mut clean, "main".into());
    assert_eq!(start(&clean).branch.as_deref(), Some("main"));
    select_branch(&mut clean, "next".into());
    assert_eq!(start(&clean).branch.as_deref(), Some("next"));

    let mut dirty = app_with(branches("main", 2), &[checkout]);
    select_branch(&mut dirty, "next".into());
    assert_eq!(start(&dirty).pending.as_deref(), Some("next"));
    assert_eq!(start(&dirty).branch.as_deref(), Some("main"));
    act(&mut dirty, Action::SwitchBranch(None));
    assert_eq!(start(&dirty).pending, None);
    select_branch(&mut dirty, "next".into());
    act(&mut dirty, Action::SwitchBranch(Some(true)));
    assert_eq!(start(&dirty).pending, None);
    assert_eq!(start(&dirty).branch.as_deref(), Some("next"));
}

#[test]
fn a_refused_switch_stays_put_and_stops_waiting() {
    // No answer for the checkout is a refusal.
    let mut app = app_with(branches("main", 2), &[]);
    select_branch(&mut app, "next".into());
    act(&mut app, Action::SwitchBranch(Some(false)));
    assert_eq!(start(&app).pending, None);
    assert_eq!(start(&app).branch.as_deref(), Some("main"));
}

#[test]
fn a_worktree_base_stays_with_the_project_it_was_picked_in() {
    let mut app = app();
    pick_base(&mut app, Some("next".into()));
    act(&mut app, Action::Picked);
    assert_eq!(start(&app).base.as_deref(), Some("next"));
    act(&mut app, Action::PickProject(Some(SITE.into())));
    assert_eq!(start(&app).base, None);
    act(&mut app, Action::PickProject(Some(DRAY.into())));
    assert_eq!(start(&app).base.as_deref(), Some("next"));
    act(&mut app, Action::Go(Page::NewTask));
    assert_eq!(start(&app).base, None);
}

#[test]
fn a_project_taken_away_leaves_the_composer_on_the_first() {
    let mut app = app();
    app.store.projects = vec![store::fixture::project(SITE)];
    act(&mut app, Action::Picked);
    assert_eq!(start(&app).project.as_deref(), Some(SITE));
    app.store.projects.clear();
    act(&mut app, Action::Picked);
    assert_eq!(start(&app).project, None);
}

#[test]
fn the_worktree_switch_is_remembered() {
    let mut app = app();
    toggle_worktree(&mut app);
    act(&mut app, Action::Open("idle".into()));
    act(&mut app, Action::Go(Page::NewTask));
    assert!(start(&app).worktree);
    assert_eq!(app.prefs.get(PREFS), Some(&json!({ "useWorktree": true })));
}

#[test]
fn the_chords_step_projects_and_the_machines_that_are_up() {
    let mut app = app();
    assert_eq!(next_server(&app), None);
    assert!(next_project(&mut app));
    assert_eq!(start(&app).project.as_deref(), Some(SITE));
    next_project(&mut app);
    assert_eq!(start(&app).project.as_deref(), Some(DRAY));

    let there = serde_json::from_value(project("dray://box/srv/dray", "", Some(REMOTE))).unwrap();
    app.store.projects.push(there);
    assert_eq!(next_server(&app), None);
    machines(&mut app).servers = vec![Server {
        id: "box".into(),
        connected: true,
        ..Server::default()
    }];
    assert_eq!(next_server(&app).as_deref(), Some("dray://box/srv/dray"));
}

#[test]
fn a_draft_is_saved_out_of_the_composer_and_only_its_own_text_leaves() {
    let mut app = app();
    app.prefs.set(
        PREFS,
        json!({ "harness": "codex", "modelByHarness": { "codex": "gpt" }, "useWorktree": true }),
    );
    act(&mut app, Action::Go(Page::NewTask));
    pick_base(&mut app, Some("next".into()));
    act(&mut app, Action::Picked);
    typed(&mut app, None, "  ");
    assert!(save_draft(&mut app, &mut Tx::default()));
    assert!(drafts(&app).is_empty());

    typed(&mut app, None, "Fix it\nsoon");
    save_draft(&mut app, &mut Tx::default());
    assert_eq!(drafts(&app), ["Fix it"]);
    let id = start(&app).drafts[0].id.clone();
    let saved = of(&app).drafts.get(&id).unwrap().0.clone();
    for (key, value) in [
        ("prompt", json!("Fix it\nsoon")),
        ("projectPath", json!(DRAY)),
        ("harness", json!("codex")),
        ("model", json!("gpt")),
        ("permissionMode", json!("auto")),
        ("useWorktree", json!(true)),
        ("base", json!("next")),
    ] {
        assert_eq!(saved[key], value, "{key}");
    }
    assert!(!of(&app).text.contains_key(&None));
    assert_eq!(start(&app).draft, None);
}

#[test]
fn a_draft_that_did_not_reach_the_disk_leaves_the_text_where_it_was() {
    let mut app = app();
    app.answers(&[]);
    typed(&mut app, None, "Fix it");
    save_draft(&mut app, &mut Tx::default());
    assert!(drafts(&app).is_empty());
    assert_eq!(of(&app).text[&None], "Fix it");
}

#[test]
fn a_draft_out_of_a_session_is_a_new_task_on_its_settings() {
    let mut app = app();
    act(&mut app, Action::Open("site".into()));
    typed(&mut app, Some("site"), "And then this");
    assert!(save_draft(&mut app, &mut Tx::default()));
    let id = start(&app).drafts[0].id.clone();
    let saved = &of(&app).drafts.get(&id).unwrap().0;
    assert_eq!(saved["projectPath"], SITE);
    assert_eq!(saved["model"], "haiku");
    assert_eq!(saved["base"], Value::Null);
    assert_eq!(saved["useWorktree"], false);
    app.nav.view = View::Files;
    assert!(!save_draft(&mut app, &mut Tx::default()));
}

#[test]
fn an_open_draft_brings_its_picks_and_saves_itself() {
    let mut app = app_with(branches("main", 0), &[("list_drafts", json!([draft("d", "Plan it")]))]);
    assert_eq!(drafts(&app), ["Plan it"]);
    act(&mut app, Action::OpenDraft("d".into()));
    let now = start(&app).clone();
    assert_eq!(now.project.as_deref(), Some(SITE));
    assert_eq!((now.worktree, now.base.as_deref()), (true, Some("next")));
    assert_eq!(now.composer_key().as_deref(), Some("draft:d"));
    let picks = app.part::<Picks>().unwrap();
    assert_eq!((picks.model.as_str(), picks.fast), ("gpt", true));
    // Opening it changed nothing worth writing.
    assert_eq!(of(&app).drafts.due(), None);

    typed(&mut app, Some("draft:d"), "Plan it all");
    assert_eq!(drafts(&app), ["Plan it all"]);
    assert!(of(&app).drafts.due().is_some());
    typed(&mut app, None, "the other composer's");
    assert_eq!(drafts(&app), ["Plan it all"]);

    save_draft(&mut app, &mut Tx::default());
    assert!(start(&app).nudged);
    assert_eq!(drafts(&app).len(), 1);
}

#[test]
fn leaving_an_emptied_draft_drops_it_and_the_next_task_is_on_the_readers_own_defaults() {
    let mut app = app_with(branches("main", 0), &[("list_drafts", json!([draft("d", "Plan it")]))]);
    act(&mut app, Action::OpenDraft("d".into()));
    act(&mut app, Action::Open("idle".into()));
    assert_eq!(start(&app).draft, None);
    assert_eq!(drafts(&app), ["Plan it"]);
    assert!(!start(&app).worktree);
    act(&mut app, Action::OpenDraft("d".into()));
    typed(&mut app, Some("draft:d"), " ");
    act(&mut app, Action::Go(Page::NewTask));
    assert!(drafts(&app).is_empty());
}

#[test]
fn a_sent_draft_goes_and_a_failed_send_puts_it_back() {
    let listed = [("list_drafts", json!([draft("d", "Plan it")]))];
    let send = |app: &mut App| {
        act(app, Action::OpenDraft("d".into()));
        act(app, Action::Sending);
        assert_eq!(start(app).draft, None);
        // The composer clears, which is not an edit to the draft.
        typed(app, Some("draft:d"), "");
        assert_eq!(drafts(app), ["Plan it"]);
    };
    let mut made = app_with(branches("main", 0), &listed);
    send(&mut made);
    act(&mut made, Action::Sent(true));
    assert!(drafts(&made).is_empty());

    let mut failed = app_with(branches("main", 0), &listed);
    send(&mut failed);
    act(&mut failed, Action::Sent(false));
    assert_eq!(start(&failed).draft.as_deref(), Some("d"));
    assert_eq!(of(&failed).text[&Some("draft:d".into())], "Plan it");

    let mut left = app_with(branches("main", 0), &listed);
    send(&mut left);
    act(&mut left, Action::Open("idle".into()));
    act(&mut left, Action::Sent(false));
    assert_eq!(start(&left).draft, None);
    assert_eq!(drafts(&left), ["Plan it"]);
}

#[test]
fn an_open_draft_the_cli_took_away_closes() {
    let mut app = app_with(branches("main", 0), &[("list_drafts", json!([draft("d", "Plan it")]))]);
    act(&mut app, Action::OpenDraft("d".into()));
    app.answers(&[("list_drafts", json!([]))]);
    event(&mut app, "drafts_changed", &mut Tx::default());
    assert_eq!(start(&app).draft, None);
    assert!(drafts(&app).is_empty());
}

#[test]
fn only_a_new_task_in_a_real_project_warms_and_a_worktree_only_off_the_default_branch() {
    let mut app = app();
    let warm = to_warm(&app).unwrap();
    assert_eq!((warm.cwd.as_str(), warm.worktree), (DRAY, false));
    assert_eq!(warm.picks.model, "opus");
    toggle_worktree(&mut app);
    assert!(to_warm(&app).unwrap().worktree);
    pick_base(&mut app, Some("next".into()));
    act(&mut app, Action::Picked);
    assert_eq!(to_warm(&app), None);
    act(&mut app, Action::PickProject(Some("/:no-project".into())));
    assert_eq!(to_warm(&app), None);
    act(&mut app, Action::PickProject(Some(SITE.into())));
    assert!(to_warm(&app).is_some());
    act(&mut app, Action::Open("idle".into()));
    assert_eq!(to_warm(&app), None);
}

#[test]
fn a_sandbox_pick_takes_the_task_while_its_account_is_connected() {
    let boat = json!([{ "id": "boat", "provider": "boat", "account": { "connected": true } }]);
    let sizes = json!({ "sizes": [{ "id": "l", "name": "L", "vcpu": 4, "memoryGb": 8 }], "picked": "l" });
    let mut app = app_with(
        branches("main", 0),
        &[("sandbox_accounts", boat), ("boat_sizes", sizes)],
    );
    machines::pick(&mut app.prefs, REMOTE, Some("boat"));
    act(&mut app, Action::Picked);
    assert_eq!(start(&app).sandbox.as_deref(), Some("boat"));
    assert!(!offers_worktree(&app));
    let machine = to_warm(&app).unwrap().machine.unwrap();
    assert_eq!((machine.remote.as_str(), machine.size.as_deref()), (REMOTE, Some("l")));
    act(&mut app, Action::PickProject(Some(SITE.into())));
    assert_eq!(start(&app).sandbox, None);
    machines(&mut app).accounts.clear();
    act(&mut app, Action::PickProject(Some(DRAY.into())));
    assert_eq!(start(&app).sandbox, None);
}
