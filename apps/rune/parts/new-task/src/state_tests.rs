use super::*;
use crate::NewTask;
use ui_base::cloud::{Server, ServerStatus};
use ui_base::dray_core::events::ApprovalPolicy;
use ui_base::store::{GiveBack, Prompt};
use ui_base::{Part, fixture, store};

const DRAY: &str = fixture::DRAY;
const SITE: &str = fixture::SITE;
const REMOTE: &str = "github.com/ada/dray";

fn picked(app: &App) -> Option<&str> {
    app.store.project.as_deref()
}

fn project(path: &str, last: &str, remote: Option<&str>) -> Value {
    json!({ "path": path, "name": "p", "space": null, "lastSelected": last, "remote": remote })
}
fn model(id: &str) -> Value {
    json!({
        "id": id, "label": id, "efforts": ["low", "high"], "defaultEffort": "high", "arg": id,
        "supportsImages": true, "supportsFast": true,
    })
}
fn branches(current: &str, dirty: u32) -> Value {
    json!({ "current": current, "branches": ["main", "next"], "remoteBranches": [], "defaultBase": "origin/main", "dirty": dirty })
}

/// Connected, with two projects and this answer to every read of branches.
fn app_with(branches_: Value, more: &[(&str, Value)]) -> App {
    let mut app = App::with_parts(&[&NewTask, &Ears]);
    fixture::world(&mut app);
    let mut answers = vec![
        (
            "list_projects",
            json!([
                project(DRAY, "2025-12-02", Some(REMOTE)),
                project(SITE, "2025-12-01", None)
            ]),
        ),
        ("list_branches", branches_),
        ("list_drafts", json!([])),
        ("save_draft", Value::Null),
        ("delete_draft", Value::Null),
        ("sandbox_accounts", json!([])),
        ("sandbox_plugins", json!([])),
        ("boat_sizes", json!({ "sizes": [], "picked": "" })),
        ("prewarm_session", Value::Null),
        ("drop_prewarm", Value::Null),
        ("list_models", json!([model("opus"), model("gpt"), model("haiku")])),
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
/// How a send ends, as the store tells it: moved back already where the reader
/// is still on the task that was never made.
fn ended(app: &mut App, id: &str, made: bool) {
    let prompt = Prompt {
        id: Some(id.into()),
        ..Prompt::default()
    };
    if made {
        return act(app, Action::PromptSent(prompt));
    }
    let to = None;
    act(
        app,
        Action::GiveBack(GiveBack {
            prompt,
            to,
            taken: false,
        }),
    );
}
fn typed(app: &mut App, key: Option<&str>, text: &str) {
    let typing = ui_base::Typing {
        session: key.map(Into::into),
        text: text.into(),
        caret: text.len(),
        ..Default::default()
    };
    act(app, Action::Typed(typing));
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
    assert_eq!(picked(&app), Some(DRAY));
    assert_eq!(start(&app).branch.as_deref(), Some("main"));
}

#[test]
fn never_opens_on_another_machines_project_however_lately_picked() {
    let mut app = app();
    let there = json!([project("dray://box/api", "2027-01-01", None)]);
    app.store
        .projects
        .extend(serde_json::from_value::<Vec<_>>(there).unwrap());
    app.store.project = None;
    connected(&mut app);
    assert_eq!(app.store.project.as_deref(), Some(DRAY));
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
    assert_eq!(picked(&app), Some("/:no-project"));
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
    let asked = Action::AskSwitch {
        branch: "next".into(),
        dirty: 2,
        over: "new-task/branch".into(),
    };
    assert_eq!(dirty.part_mut::<Heard>().asked, [asked]);
    assert_eq!(start(&dirty).branch.as_deref(), Some("main"));
    // Moving on under the question doesn't move what it is about.
    act(&mut dirty, Action::PickProject(Some(SITE.into())));
    act(&mut dirty, switch_to("next", true));
    assert_eq!(start(&dirty).branch.as_deref(), Some("main"));
    act(&mut dirty, Action::PickProject(Some(DRAY.into())));
    select_branch(&mut dirty, "next".into());
    // Held while the question is up, and again until git has answered.
    dirty.open_menu(ASKING, ui_base::kit::At::Point(0.0, 0.0));
    assert!(holds_branch(&dirty));
    dirty.menu = None;
    assert!(!holds_branch(&dirty));
    act(&mut dirty, switch_to("next", true));
    assert_eq!(start(&dirty).branch.as_deref(), Some("next"));
    assert!(!holds_branch(&dirty));
    dirty.replies(&[("checkout_branch", ui_base::snapshot::WAITING)]);
    state(&mut dirty).asked = Some(DRAY.into());
    act(&mut dirty, switch_to("main", false));
    assert!(holds_branch(&dirty));
}

/// Hears what is asked of `attach-project`, and every agent warmed.
struct Ears;
#[derive(Default)]
struct Heard {
    asked: Vec<Action>,
    warmed: Vec<Value>,
    told: Vec<Action>,
}

impl ui_base::Part for Ears {
    fn id(&self) -> &'static str {
        "ears"
    }

    /// A composer taller than the window it is tested in.
    fn draw(&self, place: ui_base::Place, _: &App) -> Option<rune::El> {
        matches!(place, ui_base::Place::Composer(None)).then(|| rune::el().key("composer").w_full().h(500.0))
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        let asked = matches!(action, Action::AskSwitch { .. });
        if asked {
            app.part_mut::<Heard>().asked.push(action.clone());
        }
        if matches!(action, Action::Raise(_) | Action::Play(_)) {
            app.part_mut::<Heard>().told.push(action.clone());
        }
        asked
    }

    fn answer(&self, cmd: &str, args: &Value, app: &mut App) -> Option<ui_base::Work> {
        (cmd == "prewarm_session").then(|| {
            app.part_mut::<Heard>().warmed.push(args.clone());
            Box::new(|| Ok(Value::Null)) as ui_base::Work
        })
    }
}

fn switch_to(branch: &str, stash: bool) -> Action {
    let branch = branch.into();
    Action::SwitchBranch { branch, stash }
}

#[test]
fn a_refused_switch_stays_put_and_lets_the_picker_go() {
    // No answer for the checkout is a refusal.
    let mut app = app_with(branches("main", 2), &[]);
    select_branch(&mut app, "next".into());
    act(&mut app, switch_to("next", false));
    assert!(!holds_branch(&app));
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
    assert_eq!(picked(&app), Some(SITE));
    app.store.projects.clear();
    act(&mut app, Action::Picked);
    assert_eq!(app.store.project, None);
}

#[test]
fn the_worktree_switch_is_remembered() {
    let mut app = app();
    toggle_worktree(&mut app);
    act(&mut app, Action::Open("idle".into()));
    act(&mut app, Action::Go(Page::NewTask));
    assert!(start(&app).worktree);
    assert_eq!(app.prefs.get(PREFS).unwrap()["useWorktree"], true);
    // A pick saves every default, and must not put the old one back.
    app.chats(|s| s.set_fast(true));
    assert_eq!(app.prefs.get(PREFS).unwrap()["useWorktree"], true);
}

#[test]
fn the_chords_step_projects_and_the_machines_that_are_up() {
    let mut app = app();
    assert_eq!(next_server(&app), None);
    assert!(next_project(&mut app));
    assert_eq!(picked(&app), Some(SITE));
    next_project(&mut app);
    assert_eq!(picked(&app), Some(DRAY));

    let there = serde_json::from_value(project("dray://box/srv/dray", "", Some(REMOTE))).unwrap();
    app.store.projects.push(there);
    assert_eq!(next_server(&app), None);
    app.cloud.set_servers(vec![Server {
        id: "box".into(),
        on: true,
        status: ServerStatus::Connected,
        ..Server::default()
    }]);
    assert_eq!(next_server(&app).as_deref(), Some("dray://box/srv/dray"));
}

#[test]
fn a_draft_is_saved_out_of_the_composer_and_only_its_own_text_leaves() {
    let mut app = app();
    app.chats(|s| {
        s.set_harness(Harness::Codex);
        s.set_model(serde_json::from_value(json!("gpt")).unwrap(), None);
        s.set_use_worktree(true);
    });
    act(&mut app, Action::Go(Page::NewTask));
    pick_base(&mut app, Some("next".into()));
    act(&mut app, Action::Picked);
    typed(&mut app, None, "  ");
    assert!(save_draft(&mut app));
    assert!(drafts(&app).is_empty());

    typed(&mut app, None, "Fix it\nsoon");
    save_draft(&mut app);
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
    let card = Notice::new(id, NoticeKind::DraftSaved, "Saved as draft");
    let told = std::mem::take(&mut app.part_mut::<Heard>().told);
    assert_eq!(told, [Action::Raise(card), Action::Play(Sound::Notification)]);
}

#[test]
fn a_draft_that_did_not_reach_the_disk_leaves_the_text_where_it_was() {
    let mut app = app();
    app.answers(&[]);
    typed(&mut app, None, "Fix it");
    save_draft(&mut app);
    assert!(drafts(&app).is_empty());
    assert_eq!(of(&app).text[&None], "Fix it");
}

#[test]
fn a_draft_out_of_a_session_is_a_new_task_on_its_settings() {
    let mut app = app();
    act(&mut app, Action::Open("site".into()));
    typed(&mut app, Some("site"), "And then this");
    assert!(save_draft(&mut app));
    let id = start(&app).drafts[0].id.clone();
    let saved = &of(&app).drafts.get(&id).unwrap().0;
    assert_eq!(saved["projectPath"], SITE);
    assert_eq!(saved["model"], "haiku");
    assert_eq!(saved["base"], Value::Null);
    assert_eq!(saved["useWorktree"], false);
    app.nav.view = View::Files;
    assert!(!save_draft(&mut app));
}

#[test]
fn an_open_draft_brings_its_picks_and_saves_itself() {
    let mut app = app_with(branches("main", 0), &[("list_drafts", json!([draft("d", "Plan it")]))]);
    assert_eq!(drafts(&app), ["Plan it"]);
    act(&mut app, Action::OpenDraft("d".into()));
    let now = start(&app).clone();
    assert_eq!(picked(&app), Some(SITE));
    assert_eq!((now.worktree, now.base.as_deref()), (true, Some("next")));
    assert_eq!(now.composer_key().as_deref(), Some("draft:d"));
    let picks = app.store.pick();
    assert_eq!((picks.model.as_str(), picks.fast), ("gpt", true));
    // Opening it changed nothing worth writing.
    assert_eq!(of(&app).drafts.due(), None);

    let held = |app: &App| of(app).drafts.get("d").unwrap().prompt().to_string();
    typed(&mut app, Some("draft:d"), "Plan it all");
    assert_eq!(held(&app), "Plan it all");
    let due = of(&app).drafts.due().unwrap();
    typed(&mut app, None, "the other composer's");
    assert_eq!(held(&app), "Plan it all");
    // Its row takes the new title once typing settles.
    assert_eq!(drafts(&app), ["Plan it"]);
    wake(&mut app, due);
    assert_eq!(drafts(&app), ["Plan it all"]);

    save_draft(&mut app);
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
        act(app, Action::Sending("s".into()));
        assert_eq!(start(app).draft, None);
        // The composer clears, which is not an edit to the draft.
        typed(app, Some("draft:d"), "");
        assert_eq!(drafts(app), ["Plan it"]);
        // The task it makes comes up as part of the send.
        act(app, Action::Open("s".into()));
        assert_eq!(app.nav.session.as_deref(), Some("s"));
        assert_eq!(picked(app), Some(SITE));
    };
    let mut made = app_with(branches("main", 0), &listed);
    send(&mut made);
    ended(&mut made, "s", true);
    assert!(drafts(&made).is_empty());
    assert_eq!(made.nav.session.as_deref(), Some("s"));

    let mut failed = app_with(branches("main", 0), &listed);
    send(&mut failed);
    ended(&mut failed, "s", false);
    assert_eq!((failed.nav.page, failed.nav.session.as_deref()), (Page::NewTask, None));
    assert_eq!(start(&failed).draft.as_deref(), Some("d"));
    assert_eq!(start(&failed).base.as_deref(), Some("next"));
    assert_eq!(of(&failed).text[&Some("draft:d".into())], "Plan it");
    assert_eq!(to_warm(&failed), None, "on another branch's worktree");
    assert!(of(&failed).composing);

    // Another task, the same one pressed again, and a new task are all leaving.
    for left in [
        Action::Open("idle".into()),
        Action::Open("s".into()),
        Action::Go(Page::NewTask),
    ] {
        let mut app = app_with(branches("main", 0), &listed);
        send(&mut app);
        act(&mut app, left);
        // The task that was never made is no place to stay on.
        let on = match app.nav.session.clone() {
            Some(s) if s == "s" => (Page::NewTask, None),
            session => (app.nav.page, session),
        };
        ended(&mut app, "s", false);
        assert_eq!((app.nav.page, app.nav.session.clone()), on);
        assert_eq!(start(&app).draft, None);
        assert_eq!(drafts(&app), ["Plan it"]);
    }
}

#[test]
fn a_plain_task_that_failed_to_start_gives_its_words_back() {
    let send = |app: &mut App| {
        typed(app, None, " Fix it ");
        act(app, Action::Sending("s".into()));
        typed(app, None, "");
        act(app, Action::Open("s".into()));
    };
    let mut app = app();
    send(&mut app);
    ended(&mut app, "s", false);
    assert_eq!(app.nav.page, Page::NewTask);
    assert_eq!(of(&app).text[&None], "Fix it");

    // Still being placed as the reader starts another.
    act(&mut app, Action::Sending("s".into()));
    typed(&mut app, None, "");
    act(&mut app, Action::Open("idle".into()));
    act(&mut app, Action::Go(Page::NewTask));
    typed(&mut app, None, "Another");
    ended(&mut app, "s", false);
    assert_eq!(of(&app).text[&None], "Another\n\nFix it");

    // Gone back for another once it had come up.
    send(&mut app);
    act(&mut app, Action::Go(Page::NewTask));
    typed(&mut app, None, "Another");
    ended(&mut app, "s", false);
    assert_eq!(of(&app).text[&None], "Another\n\nFix it");

    // Nothing but blank space is nothing typed.
    send(&mut app);
    act(&mut app, Action::Go(Page::NewTask));
    typed(&mut app, None, " \n");
    ended(&mut app, "s", false);
    assert_eq!(of(&app).text[&None], "Fix it");
}

#[test]
fn two_sends_out_at_once_each_settle_their_own_draft() {
    let listed = [("list_drafts", json!([draft("a", "First"), draft("b", "Second")]))];
    let mut app = app_with(branches("main", 0), &listed);
    act(&mut app, Action::OpenDraft("a".into()));
    act(&mut app, Action::Sending("1".into()));
    act(&mut app, Action::OpenDraft("b".into()));
    act(&mut app, Action::Sending("2".into()));
    // A plain new task's own send names no draft.
    act(&mut app, Action::Sending("3".into()));
    ended(&mut app, "3", true);
    assert_eq!(drafts(&app), ["First", "Second"]);
    ended(&mut app, "2", true);
    assert_eq!(drafts(&app), ["First"]);
    // The reader moved on from this one.
    ended(&mut app, "1", false);
    assert_eq!(drafts(&app), ["First"]);
    assert_eq!(start(&app).draft, None);
}

#[test]
fn opening_the_open_draft_again_keeps_it_however_empty() {
    let mut app = app_with(branches("main", 0), &[("list_drafts", json!([draft("d", "Plan it")]))]);
    act(&mut app, Action::OpenDraft("d".into()));
    typed(&mut app, Some("draft:d"), "");
    act(&mut app, Action::OpenDraft("d".into()));
    assert_eq!(start(&app).draft.as_deref(), Some("d"));
    act(&mut app, Action::DeleteDraft("d".into()));
    assert!(drafts(&app).is_empty());
    assert_eq!(start(&app).draft, None);
}

#[test]
fn a_deleted_draft_takes_its_text_along() {
    let mut app = app_with(branches("main", 0), &[("list_drafts", json!([draft("d", "Plan it")]))]);
    act(&mut app, Action::OpenDraft("d".into()));
    act(&mut app, Action::Open("idle".into()));
    assert!(of(&app).text.contains_key(&Some("draft:d".into())));
    act(&mut app, Action::DeleteDraft("d".into()));
    assert!(!of(&app).text.contains_key(&Some("draft:d".into())));
}

#[test]
fn a_bots_folder_is_picked_without_a_stamp_and_has_no_pickers() {
    let mut app = app();
    let bot = app.store.bots[0].path.clone();
    act(&mut app, Action::PickProject(Some(bot.clone())));
    assert_eq!(app.store.project.as_ref(), Some(&bot));
    assert_eq!(store_last(&app), DRAY);
    assert!(crate::tools::row(&app).is_none());
    assert_eq!(to_warm(&app), None);
}

#[test]
fn projects_an_import_attached_never_move_the_pick() {
    let mut app = app_with(branches("main", 0), &[("list_projects", json!([]))]);
    let project = json!([project(DRAY, "2026-01-02", None)]);
    app.answers(&[("list_projects", project), ("list_branches", branches("main", 0))]);
    event(&mut app, LOCAL, "projects_changed");
    assert_eq!(app.store.projects.len(), 1);
    assert_eq!(app.store.project, None);
    connected(&mut app);
    assert_eq!(picked(&app), Some(DRAY));
}

#[test]
fn a_switch_answered_after_the_project_changed_leaves_the_new_one_alone() {
    let next = ("checkout_branch", branches("next", 0));
    let mut app = app_with(branches("main", 0), &[next]);
    act(&mut app, Action::PickProject(Some(SITE.into())));
    for dirty in [0, 2] {
        let reply = Ok(branches("main", dirty));
        switch_read(&mut app, DRAY.into(), "next".into(), reply, &mut Tx::default());
        assert_eq!(start(&app).branch.as_deref(), Some("main"));
    }
}

#[test]
fn an_open_draft_the_cli_took_away_closes() {
    let mut app = app_with(branches("main", 0), &[("list_drafts", json!([draft("d", "Plan it")]))]);
    act(&mut app, Action::OpenDraft("d".into()));
    app.answers(&[("list_drafts", json!([]))]);
    event(&mut app, LOCAL, "drafts_changed");
    assert_eq!(start(&app).draft, None);
    assert!(drafts(&app).is_empty());
}

#[test]
fn only_a_new_task_in_a_real_project_warms_and_a_worktree_only_off_the_default_branch() {
    let mut app = app();
    let warm = to_warm(&app).unwrap();
    assert_eq!((warm.cwd.as_str(), warm.worktree), (DRAY, false));
    assert_eq!(warm.picks.model.as_str(), "opus");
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
    let boat = |connected: bool| json!([{ "id": "boat", "provider": "boat", "account": { "connected": connected } }]);
    let sizes = json!({ "sizes": [{ "id": "l", "name": "L", "vcpu": 4, "memoryGb": 8 }], "picked": "l" });
    let mut app = app_with(
        branches("main", 0),
        &[("sandbox_accounts", boat(true)), ("boat_sizes", sizes)],
    );
    app.cloud.set_sandbox_pick(REMOTE, Some("boat"));
    assert!(tick(&mut app));
    assert_eq!(start(&app).sandbox.as_deref(), Some("boat"));
    assert!(!offers_worktree(&app));
    let machine = to_warm(&app).unwrap().machine.unwrap();
    assert_eq!((machine.remote.as_str(), machine.size.as_deref()), (REMOTE, Some("l")));
    // Typing starts it, and another size starts that one in its place.
    let started = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let heard = started.clone();
    let start_machine: ui_base::Answer = std::sync::Arc::new(move |args| {
        heard.lock().unwrap().push(args["size"].clone());
        Err("full".into())
    });
    app.fixture_wire(ui_base::Wire::fixture(
        [("boat_start_machine".to_string(), start_machine)].into(),
    ));
    // The composer coming on screen, or its caret moving, is no keystroke either.
    typed(&mut app, None, "");
    assert!(started.lock().unwrap().is_empty());
    typed(&mut app, None, "Fix it");
    assert_eq!(*started.lock().unwrap(), ["l"]);
    typed(&mut app, None, "Fix it");
    assert_eq!(started.lock().unwrap().len(), 1);
    app.cloud.set_boat_size("boat", "s");
    tick(&mut app);
    assert_eq!(*started.lock().unwrap(), ["l", "s"]);

    // The composer's clear after a send is no keystroke, which would start another.
    act(&mut app, Action::Sending("s".into()));
    typed(&mut app, None, "");
    assert_eq!(started.lock().unwrap().len(), 2);

    app.answers(&[("list_branches", branches("main", 0))]);
    act(&mut app, Action::Go(Page::NewTask));
    act(&mut app, Action::PickProject(Some(SITE.into())));
    assert_eq!(start(&app).sandbox, None);
    app.answers(&[("sandbox_accounts", boat(false)), ("sandbox_plugins", json!([]))]);
    drop(app.cloud.refresh_sandboxes());
    act(&mut app, Action::PickProject(Some(DRAY.into())));
    assert_eq!(start(&app).sandbox, None);
}

fn tick(app: &mut App) -> bool {
    follow(app, &mut Tx::default())
}

#[test]
fn the_pick_stays_in_the_space_and_a_settled_page_asks_for_no_frame() {
    let mut app = app();
    let mut projects = json!(app.store.projects);
    projects[1]["space"] = "Work".into();
    app.store.land_projects(projects);
    app.prefs.set("ade.space", "Work");
    assert!(tick(&mut app));
    assert_eq!(picked(&app), Some(SITE));
    assert!(!tick(&mut app));
    assert!(!next_project(&mut app));
    app.prefs.set("ade.spaces", json!(["Empty"]));
    app.prefs.set("ade.space", "Empty");
    assert!(tick(&mut app));
    assert_eq!(app.store.project, None);
    assert!(!tick(&mut app));
    // No project is in every space, and a bot's folder where the bot is.
    let bot = app.store.bots[0].path.clone();
    app.store.bots[0].space = Some("Empty".into());
    for path in ["/:no-project".to_string(), bot.clone()] {
        act(&mut app, Action::PickProject(Some(path.clone())));
        assert!(!tick(&mut app));
        assert_eq!(app.store.project, Some(path));
    }
    app.store.bots[0].space = None;
    assert!(tick(&mut app));
    assert_ne!(app.store.project, Some(bot));
}

#[test]
fn a_bot_with_no_chat_opens_on_its_folder_and_the_pick_it_was_made_with() {
    let mut app = app();
    let mut bot = app.store.bots[0].clone();
    bot.id = "new".into();
    bot.path = "/home/ada/.dray/bots/new".into();
    bot.first_pick = serde_json::from_value(json!({ "harness": "codex", "model": "gpt", "effort": "high" })).unwrap();
    let path = bot.path.clone();
    app.store.bots.push(bot);
    act(&mut app, Action::OpenBot("new".into()));
    assert_eq!(app.nav.new_bot.as_deref(), Some("new"));
    assert!(tick(&mut app));
    assert_eq!(app.store.project.as_ref(), Some(&path));
    let picks = app.store.pick();
    assert_eq!((picks.model.as_str(), picks.fast), ("gpt", false));
    assert!(!tick(&mut app));

    // Its first send failing leaves the reader on it.
    act(&mut app, Action::Sending("s".into()));
    act(&mut app, Action::Open("s".into()));
    tick(&mut app);
    ended(&mut app, "s", false);
    assert_eq!(app.nav.new_bot.as_deref(), Some("new"));
    assert!(!tick(&mut app));
    assert_eq!(app.store.project.as_ref(), Some(&path));

    // The store has put the reader back itself by now, with what went wrong.
    act(&mut app, Action::Sending("s2".into()));
    act(&mut app, Action::Open("s2".into()));
    tick(&mut app);
    app.nav.session = None;
    (app.nav.page, app.nav.new_bot) = (Page::NewTask, Some("new".into()));
    app.store.error = Some("no agent".into());
    ended(&mut app, "s2", false);
    tick(&mut app);
    assert_eq!(app.store.error.as_deref(), Some("no agent"));

    act(&mut app, Action::Go(Page::NewTask));
    assert_eq!(picked(&app), Some(DRAY));
    assert!(!tick(&mut app));
}

#[test]
fn a_draft_keeps_the_stance_picked_and_only_the_agent_warmed_is_narrowed() {
    let mut app = app();
    app.chats(|s| {
        s.set_harness(Harness::Pi);
        s.set_permission_mode(ApprovalPolicy::Plan);
    });
    act(&mut app, Action::Picked);
    let warm = to_warm(&app).unwrap().picks.permission_mode;
    assert_eq!(warm, ApprovalPolicy::BypassPermissions);
    typed(&mut app, None, "Fix it");
    save_draft(&mut app);
    let id = start(&app).drafts[0].id.clone();
    assert_eq!(of(&app).drafts.get(&id).unwrap().0["permissionMode"], "plan");
    act(&mut app, Action::OpenDraft(id.clone()));
    app.chats(|s| s.set_harness(Harness::ClaudeCode));
    act(&mut app, Action::Picked);
    assert_eq!(of(&app).drafts.get(&id).unwrap().0["permissionMode"], "plan");
    assert_eq!(to_warm(&app).unwrap().picks.permission_mode, ApprovalPolicy::Plan);
}

#[test]
fn a_draft_warms_its_own_project_alone() {
    let mut own = draft("d", "Plan it");
    (own["useWorktree"], own["base"]) = (false.into(), Value::Null);
    let mut app = app_with(branches("main", 0), &[("list_drafts", json!([own]))]);
    typed(&mut app, None, "Something");
    let asked = |app: &mut App| std::mem::take(&mut app.part_mut::<Heard>().warmed);
    asked(&mut app);
    act(&mut app, Action::OpenDraft("d".into()));
    let cwds: Vec<_> = asked(&mut app).iter().map(|a| a["cwd"].clone()).collect();
    assert_eq!(cwds, [SITE]);
}

#[test]
fn a_new_task_in_a_project_leaves_the_task_for_its_last_machine() {
    let mut app = app();
    act(&mut app, Action::Open("idle".into()));
    act(&mut app, Action::NewTaskIn(SITE.into()));
    assert_eq!((app.nav.page, app.nav.session.as_deref()), (Page::NewTask, None));
    assert_eq!(picked(&app), Some(SITE));
}

const LONG: &str = "worktree-a-branch-with-a-name-far-too-long-for-any-menu-to-show-on-one-line";

/// The toolbar in a window, over a repo with these branches.
fn window(branches: &[&str], worktree: bool, size: (f32, f32)) -> rune::Runtime<App> {
    let held = json!({ "current": "main", "branches": branches, "remoteBranches": [], "defaultBase": "origin/main", "dirty": 0 });
    let mut app = app_with(held, &[]);
    if worktree != start(&app).worktree {
        toggle_worktree(&mut app);
    }
    app.stage(size, |app| {
        let stance = rune::el().key("stance").size(60.0, 28.0).shrink_by(0.0);
        rune::col()
            .w_full()
            .h_full()
            .child(rune::row().w_full().children(crate::tools::row(app)).child(stance))
    });
    let mut rt = ui_base::snapshot::headless(app);
    rt.frame(0.0);
    rt.frame(0.1);
    rt
}
fn at(rt: &rune::Runtime<App>, key: &str) -> [f32; 4] {
    let found = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no {key}")).target
}
fn open_at(rt: &mut rune::Runtime<App>, key: &str) {
    let [x, y, w, h] = at(rt, key);
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    for _ in 0..3 {
        rt.frame(0.1);
    }
}

#[test]
fn a_narrow_toolbar_cuts_the_branch_then_the_project_and_keeps_what_follows_in_reach() {
    let width = |rt: &rune::Runtime<App>, key| at(rt, key)[2];
    for worktree in [false, true] {
        let branch = ["new-task/branch", "new-task/base"][usize::from(worktree)];
        let wide = window(&["main", "next"], worktree, (800.0, 100.0));
        let project = width(&wide, "new-task/project");
        let [x, _, w, _] = at(&wide, "stance");
        let missing = width(&wide, branch) - 28.0;

        let tight = window(&["main", "next"], worktree, (x + w - missing, 100.0));
        assert!((width(&tight, "new-task/project") - project).abs() < 0.5);
        assert!((width(&tight, branch) - 28.0).abs() < 0.5);

        let end = x + w - missing - 20.0;
        let tighter = window(&["main", "next"], worktree, (end, 100.0));
        let [x, _, w, _] = at(&tighter, "stance");
        assert!(x + w <= end + 0.5, "ends at {}", x + w);
        assert!((width(&tighter, "new-task/project") - (project - 20.0)).abs() < 0.5);
    }
}

#[test]
fn a_long_branch_name_stays_on_one_line_of_the_menu() {
    let mut rt = window(&["main", LONG], false, (800.0, 600.0));
    open_at(&mut rt, "new-task/branch");
    let height = |key| at(&rt, key)[3];
    assert_eq!(height("new-task/branch-menu/1"), height("new-task/branch-menu/0"));
}

#[test]
fn under_the_branch_filter_the_row_pointed_at_lights() {
    let many: Vec<String> = (0..10).map(|i| format!("b{i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let mut rt = window(&many, true, (800.0, 600.0));
    open_at(&mut rt, "new-task/base");
    let on = |rt: &rune::Runtime<App>| rt.elements().into_iter().find(|e| e.focused)?.key;
    assert_eq!(on(&rt).as_deref(), Some("new-task/base-filter"));
    let [x, y, w, h] = at(&rt, "new-task/base-menu/3");
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    rt.frame(0.1);
    assert_eq!(on(&rt).as_deref(), Some("new-task/base-menu/3"));
}

#[test]
fn down_from_the_branch_filter_goes_to_the_first_branch() {
    let many: Vec<String> = (0..10).map(|i| format!("b{i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let mut rt = window(&many, true, (800.0, 600.0));
    open_at(&mut rt, "new-task/base");
    rt.key(rune::KeyEvent {
        key: rune::Key::Down,
        mods: rune::Mods::default(),
    });
    rt.frame(0.1);
    let on = rt.elements().into_iter().find(|e| e.focused).expect("one has it");
    assert_eq!(on.role, "menuitemradio", "{:?}", on.key);
}

#[test]
fn a_page_taller_than_the_window_shows_its_scroll_bar() {
    let width = |high| {
        let mut app = app();
        app.stage((600.0, high), |app| {
            ui_base::Part::draw(&NewTask, ui_base::Place::Page(Page::NewTask), app).expect("a page")
        });
        let mut rt = ui_base::offscreen(app);
        for i in 0..3 {
            rt.frame(f64::from(i) / 60.0);
        }
        let composer = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("composer"));
        composer.expect("drawn").rect[2]
    };
    assert_eq!([width(780.0), width(300.0)], [600.0, 592.0]);
}

#[test]
fn branches_a_dropped_server_never_gave_are_read_when_it_is_back() {
    let mut app = app();
    app.replies(&[
        ("list_branches", Err(json!("This Mac is not connected"))),
        ("set_last_selected_project", Ok(Value::Null)),
    ]);
    act(&mut app, Action::PickProject(Some(SITE.into())));
    assert!(start(&app).branches.is_none());
    app.answers(&[("list_branches", branches("next", 0))]);
    let tx = &mut Tx::default();
    NewTask.event_from("box", SERVER_CONNECTED, &Value::Null, &mut app, tx);
    assert!(start(&app).branches.is_none(), "not another server's");
    NewTask.event_from(LOCAL, SERVER_CONNECTED, &Value::Null, &mut app, tx);
    assert_eq!(start(&app).branch.as_deref(), Some("next"));
}
