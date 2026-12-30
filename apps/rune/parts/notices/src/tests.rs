//! What a notice does, start to end, over a made-up world.

use super::*;
use ui_base::store::fixture::project;
use ui_base::{Page, Sound, fixture, json};

/// What is asked of other parts: the tidying, and the sidebar's filter to follow.
struct Tidies;

#[derive(Default)]
struct Heard(Vec<String>, Vec<String>);

impl Part for Tidies {
    fn id(&self) -> &'static str {
        "tidies"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        let heard = app.part_mut::<Heard>();
        match action {
            Action::DeleteWorktree {
                session,
                ask: false,
                quiet: true,
            } => heard.0.push(session.clone()),
            Action::Follow(path) => heard.1.push(path.clone()),
            _ => {}
        }
        false
    }
}

fn app(answers: &[(&str, Value)]) -> App {
    let mut app = App::with_parts(&[&Notices, &Tidies]);
    app.answers(answers);
    fixture::world(&mut app);
    app
}

fn tx() -> Tx {
    Tx::default()
}

fn away(app: &mut App) {
    let window = app.window.get();
    app.window.set(ui_base::WindowFacts {
        focused: false,
        ..window
    });
}

fn event(app: &mut App, name: &str, payload: Value) {
    app.store.event(name, &payload);
    Notices.event(name, &payload, app, &mut tx());
}

fn finish(app: &mut App, session: &str) {
    event(
        app,
        "session_status",
        json!({ "sessionId": session, "status": "completed" }),
    );
}

fn agent(app: &mut App, session: &str, payload: Value) {
    let event_json = ui_base::store::fixture::event_json(session, "e", 20, payload);
    event(app, "agent_event", event_json);
}

fn up(app: &App) -> Vec<(String, NoticeKind)> {
    let stack = app.part::<State>().map(|s| s.stack.cards());
    stack.into_iter().flatten().map(|c| key(&c.notice)).collect()
}

fn said(app: &mut App) -> Vec<String> {
    std::mem::take(&mut app.part_mut::<Said>().0)
}

fn card(about: &str, kind: NoticeKind) -> (String, NoticeKind) {
    (about.into(), kind)
}

use NoticeKind::*;

#[test]
fn a_turn_ending_off_screen_is_a_card_and_a_sound() {
    let mut app = app(&[]);
    app.open("idle");
    finish(&mut app, "working");
    assert_eq!(up(&app), [card("working", Completed)]);
    assert_eq!(said(&mut app), ["Notification"]);
}

#[test]
fn a_turn_ending_in_a_split_pane_says_nothing() {
    let mut app = app(&[("mark_session_read", Value::Null)]);
    app.open("idle");
    app.store.set_panes(&["idle".into(), "working".into()]);
    finish(&mut app, "working");
    assert_eq!(up(&app), []);
    assert_eq!(said(&mut app), [""; 0]);
}

#[test]
fn an_ask_on_a_card_in_the_open_chat_is_a_sound_alone() {
    let ask = |of: &str| {
        let mut app = app(&[]);
        app.open(of);
        announce::announce(&mut app, "child", Asking, "Approval needed", &mut tx());
        (up(&app).len(), said(&mut app))
    };
    assert_eq!(
        ask("working"),
        (0, vec!["Notification".to_string()]),
        "its parent's chat"
    );
    assert_eq!(ask("idle"), (1, vec!["Notification".to_string()]));
}

#[test]
fn a_turn_ending_in_front_of_the_reader_is_read_and_says_nothing() {
    let mut app = app(&[("mark_session_read", Value::Null)]);
    app.open("working");
    finish(&mut app, "working");
    assert_eq!(up(&app), []);
    assert_eq!(said(&mut app), [""; 0]);
    assert_eq!(app.store.status_of("working"), SessionStatus::Idle);
}

#[test]
fn away_from_the_window_it_is_a_banner_naming_the_session_and_no_card() {
    let mut app = app(&[]);
    app.open("working");
    away(&mut app);
    finish(&mut app, "working");
    assert_eq!(up(&app), []);
    let said = said(&mut app);
    assert_eq!(said[0], "banner: Done / Port the settings page to the new wire");
    assert_eq!(said.len(), if cfg!(target_os = "linux") { 2 } else { 1 });
}

#[test]
fn the_island_takes_the_banners_place_while_it_is_up() {
    let mut on = app(&[("island_running", json!(true)), ("island_done", Value::Null)]);
    away(&mut on);
    finish(&mut on, "working");
    agent(
        &mut on,
        "idle",
        json!({ "type": "questions_asked", "requestId": "q", "toolUseId": "t", "questions": [] }),
    );
    assert_eq!(said(&mut on), [""; 0]);

    let mut refused = app(&[("island_running", json!(true))]);
    away(&mut refused);
    finish(&mut refused, "working");
    assert!(said(&mut refused)[0].starts_with("banner: Done"));

    let mut off = app(&[("island_running", json!(true)), ("island_done", Value::Null)]);
    off.prefs.set("ade.islandEnabled", false);
    away(&mut off);
    finish(&mut off, "working");
    assert!(said(&mut off)[0].starts_with("banner: Done"));
}

#[test]
fn a_chat_open_on_the_phone_keeps_its_card_and_loses_its_sound_and_banner() {
    let mut app = app(&[("viewed_elsewhere", json!(true))]);
    finish(&mut app, "working");
    assert_eq!(up(&app), [card("working", Completed)]);
    away(&mut app);
    finish(&mut app, "site");
    assert_eq!(up(&app).len(), 1);
    assert_eq!(said(&mut app), [""; 0]);
}

#[test]
fn each_way_of_asking_has_its_own_words() {
    let label = |payload: Value| {
        let mut app = app(&[]);
        agent(&mut app, "idle", payload);
        let stack = &app.part::<State>()?.stack;
        stack.cards().first().map(|c| c.notice.label.clone())
    };
    let says = |payload, want: &str| assert_eq!(label(payload).as_deref(), Some(want));
    says(json!({ "type": "permission_requested" }), "Needs permission");
    says(json!({ "type": "questions_asked" }), "Needs an answer");
    says(json!({ "type": "secret_requested" }), "Needs a secret");
    says(json!({ "type": "vault_unlock_requested" }), "Vault locked");
    assert_eq!(label(json!({ "type": "secret_requested", "bot": "developer" })), None);
}

#[test]
fn an_answer_takes_the_card_down() {
    let mut app = app(&[]);
    let ask = Notice::new("idle", Asking, "Needs permission");
    push(&mut app, ask.clone(), &mut tx());
    agent(
        &mut app,
        "idle",
        json!({ "type": "permission_decided", "requestId": "r" }),
    );
    assert_eq!(up(&app), []);
    push(&mut app, ask, &mut tx());
    agent(&mut app, "idle", json!({ "type": "secret_answered", "requestId": "r" }));
    assert_eq!(up(&app), []);
    // Another card is still open on this one.
    push(&mut app, Notice::new("asking", Asking, "Needs permission"), &mut tx());
    agent(
        &mut app,
        "asking",
        json!({ "type": "secret_answered", "requestId": "r" }),
    );
    assert_eq!(up(&app), [card("asking", Asking)]);
}

#[test]
fn a_reconnect_drops_the_cards_answered_meanwhile() {
    let mut app = app(&[]);
    for (about, kind) in [("asking", Asking), ("idle", Pr)] {
        push(&mut app, Notice::new(about, kind, "x"), &mut tx());
    }
    event(&mut app, "projects_changed", json!({}));
    event(&mut app, "live_state", json!({ "asks": [] }));
    assert_eq!(up(&app), [card("idle", Pr)]);
    // One whose turn is over was not waiting, and runs out its own bar.
    push(&mut app, Notice::new("idle", Asking, "x"), &mut tx());
    event(&mut app, "live_state", json!({ "asks": [] }));
    assert_eq!(up(&app), [card("idle", Pr), card("idle", Asking)]);
}

#[test]
fn a_deleted_sessions_cards_all_go() {
    let mut app = app(&[]);
    for (about, kind) in [("idle", Completed), ("idle", Pr), ("site", Pr)] {
        push(&mut app, Notice::new(about, kind, "x"), &mut tx());
    }
    event(&mut app, "session_deleted", json!({ "sessionId": "idle" }));
    assert_eq!(up(&app), [card("site", Pr)]);
    // Its child dying is the last thing it says, and nobody is told.
    finish(&mut app, "idle");
    assert_eq!((up(&app), said(&mut app)), (vec![card("site", Pr)], vec![]));
}

#[test]
fn a_hidden_tasks_finish_is_its_parents_to_report_and_read_at_once() {
    let mut app = app(&[("mark_session_read", Value::Null)]);
    app.store
        .sessions
        .iter_mut()
        .find(|i| i.session_id == "child")
        .unwrap()
        .hidden = true;
    finish(&mut app, "child");
    assert_eq!(up(&app), []);
    assert_eq!(said(&mut app), [""; 0]);
    assert_eq!(app.store.status_of("child"), SessionStatus::Idle);
    agent(&mut app, "child", json!({ "type": "permission_requested" }));
    assert_eq!(up(&app), [card("child", Asking)]);
}

#[test]
fn a_task_in_a_pane_beside_the_open_one_is_read_there() {
    let mut app = app(&[("mark_session_read", Value::Null)]);
    app.open("done");
    app.chats(|store| store.set_panes(&["site".into()]));
    finish(&mut app, "site");
    agent(&mut app, "site", json!({ "type": "permission_requested" }));
    assert_eq!((up(&app), said(&mut app)), (vec![], vec![]));
    assert_eq!(app.store.status_of("site"), SessionStatus::Idle);
}

#[test]
fn a_subtasks_ask_is_carded_only_where_the_open_chat_draws_none() {
    let mut app = app(&[("mark_session_read", Value::Null)]);
    app.open("working");
    app.nav.page = Page::Task;
    agent(&mut app, "child", json!({ "type": "permission_requested" }));
    // It is over the composer already. The sound still says so.
    assert_eq!(up(&app), []);
    for hide in [
        |app: &mut App| app.nav.page = Page::Issues,
        |app: &mut App| (app.nav.page, app.nav.settings) = (Page::Task, Some(Default::default())),
        |app: &mut App| (app.nav.settings, app.nav.view) = (None, ui_base::View::Browser),
        |app: &mut App| (app.nav.view, app.nav.group) = (ui_base::View::Chat, Some("split".into())),
    ] {
        hide(&mut app);
        agent(&mut app, "child", json!({ "type": "permission_requested" }));
        assert_eq!(up(&app), [card("child", Asking)]);
        dismiss(&mut app, "child", None);
    }
    app.nav.group = None;
    finish(&mut app, "child");
    assert_eq!(up(&app), [card("child", Completed)]);
}

#[test]
fn another_space_is_silent_and_entering_one_drops_its_cards() {
    let mut app = app(&[]);
    let mut work = project(fixture::SITE);
    work.space = Some("Work".into());
    app.store.projects[1] = work;
    for (about, kind) in [("idle", Completed), ("site", Completed), ("d1", DraftSaved)] {
        push(&mut app, Notice::new(about, kind, "x"), &mut tx());
    }
    app.prefs.set("ade.space", "Work");
    assert!(Notices.frame(0.0, &mut app, &mut tx()) && !Notices.frame(0.0, &mut app, &mut tx()));
    assert_eq!(up(&app), [card("site", Completed)]);
    finish(&mut app, "working");
    assert_eq!(up(&app), [card("site", Completed)]);
    assert_eq!(app.store.status_of("working"), SessionStatus::Completed);
    assert_eq!(said(&mut app), [""; 0]);
}

#[test]
fn a_bot_filed_elsewhere_is_silent_with_its_tasks_and_one_filed_here_is_not() {
    let mut app = app(&[]);
    app.prefs.set("ade.spaces", json!(["Work", "Home"]));
    app.prefs.set("ade.space", "Work");
    let bot = app.store.bots[0].path.clone();
    // A task handed to the bot.
    let task = app.store.sessions.iter_mut().find(|i| i.session_id == "idle").unwrap();
    task.parent_session_id = Some("bot-chat".into());
    let file = |app: &mut App, space: Option<&str>| {
        let one = json!([{ "id": "b", "name": "B", "path": bot, "created": "2026-01-01T00:00:00Z", "space": space, "takesSpace": true }]);
        app.store.land_bots(one);
    };
    // The task's project is in the space that is up, its bot is not.
    app.store
        .projects
        .iter_mut()
        .for_each(|p| p.space = Some("Work".into()));
    for elsewhere in [Some("Home"), None] {
        file(&mut app, elsewhere);
        finish(&mut app, "idle");
        finish(&mut app, "bot-chat");
        agent(&mut app, "idle", json!({ "type": "permission_requested" }));
        assert_eq!((up(&app), said(&mut app)), (vec![], vec![]));
    }
    file(&mut app, Some("Work"));
    finish(&mut app, "idle");
    assert_eq!(up(&app), [card("idle", Completed)]);
}

#[test]
fn coming_back_to_the_window_reads_what_finished_in_it() {
    let mut app = app(&[("mark_session_read", Value::Null)]);
    app.open("done");
    app.window.get_mut().focused = false;
    let ended = json!({ "sessionId": "done", "status": "completed" });
    app.chats(|store| store.event("session_status", &ended));
    push(&mut app, Notice::new("done", Completed, "Done"), &mut tx());
    push(&mut app, Notice::new("done", Pr, "Ready to merge"), &mut tx());
    Notices.focus(false, &mut app, &mut tx());
    assert_eq!(up(&app).len(), 2);
    app.window.get_mut().focused = true;
    Notices.focus(true, &mut app, &mut tx());
    assert_eq!(up(&app), [card("done", Pr)]);
}

#[test]
fn taking_a_card_opens_its_session_and_a_pull_requests_its_pane() {
    let mut app = app(&[]);
    let pr = Notice::new("site", Pr, "Ready to merge");
    push(&mut app, pr.clone(), &mut tx());
    take(&mut app, &pr, &mut tx());
    assert_eq!(app.on_screen(), Some("site"));
    assert_eq!(app.nav.panel, Some(PanelTab::Pull));
    assert_eq!(up(&app), []);
}

#[test]
fn taking_a_hidden_tasks_card_opens_the_parent_it_is_drawn_beside() {
    let mut app = app(&[]);
    app.store
        .sessions
        .iter_mut()
        .find(|i| i.session_id == "child")
        .unwrap()
        .hidden = true;
    take(&mut app, &Notice::new("child", Asking, "Needs permission"), &mut tx());
    assert_eq!(app.on_screen(), Some("working"));
    // A parent nobody has any more leaves the task itself.
    app.store.sessions.retain(|i| i.session_id != "working");
    take(&mut app, &Notice::new("child", Asking, "Needs permission"), &mut tx());
    assert_eq!(app.on_screen(), Some("child"));
}

/// A click on a banner about `id`, and what it leaves on screen.
fn click(app: &mut App, id: &str) -> Option<String> {
    app.emit("notification_activated", json!(id), &mut tx());
    app.on_screen().map(str::to_string)
}

#[test]
fn a_banners_click_opens_its_session_or_where_a_hidden_one_is_drawn() {
    let mut app = app(&[]);
    assert_eq!(click(&mut app, "idle").as_deref(), Some("idle"));
    let at = app.store.sessions.iter().position(|i| i.session_id == "child").unwrap();
    app.store.sessions[at].hidden = true;
    assert_eq!(click(&mut app, "child").as_deref(), Some("working"));
    // Its parent settled or was deleted, and another session took it in.
    app.store.sessions[at].adopted_by = Some("site".into());
    assert_eq!(click(&mut app, "child").as_deref(), Some("site"));

    // One no list holds is asked for.
    let child = app.store.sessions.remove(at);
    app.answers(&[("session_index_item", json!(child))]);
    app.open("idle");
    assert_eq!(click(&mut app, "child").as_deref(), Some("site"));
}

#[test]
fn taking_a_card_closes_the_page_over_the_task() {
    let mut app = app(&[]);
    app.open("site");
    app.nav.page = Page::Issues;
    // A turn ending under the page is still the open task's own.
    finish(&mut app, "site");
    assert_eq!((up(&app), said(&mut app)), (vec![], vec![]));
    take(&mut app, &Notice::new("idle", Completed, "Done"), &mut tx());
    assert_eq!((app.nav.page, app.on_screen()), (Page::Task, Some("idle")));
}

#[test]
fn a_card_takes_the_project_filter_to_its_task() {
    let mut app = app(&[]);
    app.act(Action::OpenSettings("about"), &mut tx());
    take(&mut app, &Notice::new("site", Completed, "Done"), &mut tx());
    assert!(!app.nav.settings_open());
    take(&mut app, &Notice::new("idle", Pr, "Ready to merge"), &mut tx());
    assert_eq!(app.nav.panel, Some(PanelTab::Pull));
    assert_eq!(app.part_mut::<Heard>().1, [fixture::SITE, fixture::DRAY]);
}

#[test]
fn a_refused_issue_write_is_one_card_with_the_trackers_words() {
    let mut app = app(&[]);
    for why in ["No access", "The key was refused"] {
        let (identifier, why) = ("ENG-7".into(), why.into());
        app.act(Action::IssueFailed { identifier, why }, &mut tx());
    }
    assert_eq!(up(&app), [card("ENG-7", IssueFailed)]);
    let held = &app.part::<State>().unwrap().stack.cards()[0].notice;
    assert_eq!(held.subject.as_deref(), Some("ENG-7"));
    assert_eq!(held.detail.as_deref(), Some("The key was refused"));
}

#[test]
fn a_worktree_or_failure_card_goes_nowhere() {
    let mut app = app(&[]);
    for kind in [Worktree, IssueFailed] {
        let notice = Notice::new("site", kind, "x");
        push(&mut app, notice.clone(), &mut tx());
        take(&mut app, &notice, &mut tx());
        assert_eq!((up(&app), app.on_screen()), (vec![], None));
    }
}

/// Reads one mark for "idle"'s branch, as the sidebar's poll does.
fn marks(app: &mut App, state: &str) {
    app.store
        .sessions
        .iter_mut()
        .find(|i| i.session_id == "idle")
        .unwrap()
        .branch = Some("fix".into());
    let mark = json!({
        "number": 7, "url": "https://github.com/acme/dray/pull/7", "headRefName": "fix", "isDraft": false,
        "state": "OPEN", "checksState": "CLEAR", "mergeable": "MERGEABLE", "mergeStateStatus": state,
        "reviewDecision": null,
    });
    app.answers(&[("pr_marks", json!([mark]))]);
    // What is held is fresh, so each read is asked for outright.
    ui_prs::refresh_repos(app, vec![fixture::DRAY.into()]);
}

/// A session of `world`'s with a tree of its own.
fn with_tree(app: &mut App, session: &str) {
    let item = app.store.sessions.iter_mut().find(|i| i.session_id == session);
    item.unwrap().worktree_name = Some("calm-navy-beacon".into());
}

fn settled(session: &str) -> Value {
    let more = json!({ "archived": true, "projectPath": fixture::DRAY, "cwd": fixture::DRAY });
    ui_base::store::fixture::session_json(session, "x", "2026-01-01T12:00:00Z", more)
}

#[test]
fn settling_celebrates_then_offers_the_worktree_by_its_cost() {
    let tree = json!({ "exists": true, "changedFiles": 2, "unpushedCommits": 0, "lockedBy": null });
    let mut app = app(&[("set_session_flags", settled("idle")), ("worktree_disposition", tree)]);
    // In a space too, though the settled list was never opened to hold it.
    let dray = app.store.projects.iter_mut().find(|p| p.path == fixture::DRAY);
    dray.unwrap().space = Some("Work".into());
    app.prefs.set("ade.space", "Work");
    app.open("idle");
    with_tree(&mut app, "idle");
    app.act(Action::Settle("idle".into()), &mut tx());
    assert_eq!(said(&mut app), ["Celebration"]);
    let stack = &app.part::<State>().unwrap().stack;
    let notice = &stack.cards()[0].notice;
    assert_eq!(notice.label, "Delete worktree?");
    assert_eq!(
        notice.detail.as_deref(),
        Some("2 uncommitted files would go with it. The chat stays either way.")
    );
    assert_eq!(app.nav.page, Page::NewTask);
}

#[test]
fn a_settle_that_moved_nothing_says_nothing() {
    let mut app = app(&[("set_session_flags", Value::Null)]);
    with_tree(&mut app, "idle");
    app.act(Action::Settle("idle".into()), &mut tx());
    assert_eq!((up(&app), said(&mut app)), (vec![], vec![]));
}

#[test]
fn a_bots_task_is_never_asked_about() {
    let mut app = app(&[
        ("set_session_flags", settled("child")),
        ("remove_session_worktree", settled("child")),
    ]);
    app.store
        .sessions
        .iter_mut()
        .find(|i| i.session_id == "working")
        .unwrap()
        .parent_session_id = Some("bot-chat".into());
    with_tree(&mut app, "child");
    app.act(Action::Settle("child".into()), &mut tx());
    assert_eq!(up(&app), []);
}

#[test]
fn a_tree_already_gone_is_tidied_without_a_word() {
    let mut app = app(&[
        ("set_session_flags", settled("idle")),
        (
            "worktree_disposition",
            json!({ "exists": false, "changedFiles": 0, "unpushedCommits": 0 }),
        ),
    ]);
    with_tree(&mut app, "idle");
    app.act(Action::Settle("idle".into()), &mut tx());
    assert_eq!(up(&app), []);
    let heard = &app.part_mut::<Heard>().0;
    assert_eq!(heard, &["idle"], "attach-project's to do, in silence");
}

#[test]
fn a_held_settle_that_kept_its_worktree_says_so() {
    let mut app = app(&[]);
    let told = json!({ "sessionId": "idle", "title": "Fix", "error": "It has changes." });
    Notices.event(WORKTREE_KEPT, &told, &mut app, &mut tx());
    assert_eq!(up(&app), [card("idle", WorktreeFailed)]);
}

#[test]
fn a_refused_removal_is_a_card_and_can_be_tried_again() {
    let mut app = app(&[]);
    with_tree(&mut app, "idle");
    push(
        &mut app,
        Notice::new("idle", Worktree, "Delete worktree?").detail("x"),
        &mut tx(),
    );
    let mut rt = ui_base::offscreen(app);
    let mut press = |answers: &[(&str, Value)]| {
        rt.state.answers(answers);
        delete(&mut rt.state, "idle");
        rt.frame(0.1);
        up(&rt.state)
    };
    assert_eq!(press(&[]), [card("idle", Worktree), card("idle", WorktreeFailed)]);
    let gone = [("remove_session_worktree", settled("idle"))];
    assert_eq!(press(&gone), [card("idle", Worktree)]);
}

#[test]
fn a_draft_card_opens_the_sidebar() {
    let mut app = app(&[]);
    app.prefs.set("ade.sidebarCollapsed", true);
    take(&mut app, &Notice::new("d1", DraftSaved, "Saved as draft"), &mut tx());
    assert_eq!(app.prefs.bool("ade.sidebarCollapsed"), Some(false));
}

#[test]
fn a_pull_request_turning_green_is_a_card_even_on_screen() {
    let mut app = app(&[]);
    app.open("idle");
    marks(&mut app, "BLOCKED");
    assert_eq!(up(&app), []);
    // Narrowed to another project, the sidebar shows no row, and it is forgotten.
    app.prefs.set("ade.projectFilter", fixture::SITE);
    marks(&mut app, "CLEAN");
    app.prefs.set("ade.projectFilter", fixture::DRAY);
    marks(&mut app, "CLEAN");
    assert_eq!(up(&app), []);
    marks(&mut app, "BLOCKED");
    marks(&mut app, "CLEAN");
    assert_eq!(up(&app), [card("idle", Pr)]);
    assert_eq!(said(&mut app), ["Notification"]);
    app.act(Action::Open("idle".into()), &mut tx());
    assert_eq!(up(&app), [card("idle", Pr)]);
}

#[test]
fn a_hover_holds_the_card_until_it_is_answered() {
    let mut app = app(&[]);
    push(
        &mut app,
        Notice::new("idle", Worktree, "Delete worktree?").detail("x"),
        &mut tx(),
    );
    let of = card("idle", Worktree);
    hover(&mut app, &of, true);
    let left = |app: &mut App| {
        let clock = &app.part_mut::<State>().stack.card(&of).unwrap().clock;
        clock.left(Instant::now() + Duration::from_secs(60))
    };
    assert_eq!(left(&mut app), stack::stays(Worktree));
}

#[test]
fn sounds_play_for_whoever_asks() {
    let mut app = app(&[]);
    app.act(Action::Play(Sound::DictationStart), &mut tx());
    assert_eq!(said(&mut app), ["DictationStart"]);
}
