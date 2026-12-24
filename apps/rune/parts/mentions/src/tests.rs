//! The rules `ChatInput.tsx` keeps for its menus, which no React test covers.

use dray_core::harness::Harness;
use rune::{Key, KeyEvent, Mods, Tx};
use ui_base::store::fixture::session_json;
use ui_base::{Action, App, Page, Part, Typing, Value, fixture as world, json};

use crate::menu::{self, Rows};
use crate::{Composer, Held, Mentions, keys, listing};

mod pointer;

fn app(more: &[(&str, Value)]) -> App {
    let mut app = App::with_parts(&[&Mentions]);
    answer(&mut app, more);
    world::world(&mut app);
    app.nav.page = Page::Task;
    app.nav.session = Some("idle".into());
    Mentions.connected(&mut app);
    app
}

/// A server that knows a few of everything, but for `more`.
fn answer(app: &mut App, more: &[(&str, Value)]) {
    let account = |t: &str| json!({ "tracker": t, "userId": "u", "userName": "Ada", "orgName": "" });
    let issue = |id: &str, title: &str| {
        json!({
            "tracker": "linear", "id": id, "identifier": id, "title": title, "url": "", "priority": "none",
            "state": { "id": "s", "name": "Todo", "kind": "unstarted", "color": "" },
            "assignee": null, "labels": [], "team": null, "project": null, "updatedAt": "",
        })
    };
    let command = |name: &str| json!({ "name": name, "description": "", "argumentHint": "", "aliases": [] });
    let mut answers = vec![
        ("warm_file_index", Value::Null),
        (
            "list_slash_commands",
            json!([command("review"), command("compact"), command("context")]),
        ),
        (
            "search_files",
            json!([{ "path": "src/a.rs", "name": "a.rs", "dir": "src" }, { "path": "b.rs", "name": "b.rs", "dir": "" }]),
        ),
        ("github_repo", json!("ada/dray")),
        (
            "get_integrations",
            json!({ "linear": account("linear"), "github": account("github") }),
        ),
        (
            "list_issues_page",
            json!({ "issues": [issue("DRA-1", "One"), issue("DRA-2", "Two")] }),
        ),
        (
            "list_issue_filters",
            json!({ "teams": [{ "id": "ada/dray" }, { "id": "ada/site" }] }),
        ),
        (
            "pr_marks",
            json!([
                crate::fixture::pr(12, "Fix it", "fix", "OPEN", false),
                crate::fixture::pr(9, "Merged", "m", "MERGED", false)
            ]),
        ),
    ];
    answers.retain(|(cmd, _)| !more.iter().any(|(c, _)| c == cmd));
    answers.extend(more.iter().cloned());
    app.answers(&answers);
}

fn at(id: &str) -> Composer {
    Some(id.into())
}

/// Types `prompt`, its caret at the `|` or the end, and answers the composer.
fn type_as(app: &mut App, session: &str, cwd: &str, prompt: &str) -> Composer {
    app.nav.session = at(session);
    let typing = Typing {
        session: at(session),
        caret: prompt.find('|').unwrap_or(prompt.len()),
        text: prompt.replacen('|', "", 1),
        cwd: Some(cwd.into()),
        harness: Some(Harness::ClaudeCode),
    };
    app.act(Action::Typed(typing), &mut Tx::default());
    at(session)
}

fn type_in(app: &mut App, prompt: &str) -> Composer {
    type_as(app, "idle", world::DRAY, prompt)
}

const BOT: &str = "/home/ada/.dray/bots/developer";

fn press(app: &mut App, key: Key) -> bool {
    press_with(app, key, Mods::NONE)
}

fn press_with(app: &mut App, key: Key, mods: Mods) -> bool {
    let session = app.nav.session.clone();
    let (key, tx) = (KeyEvent { key, mods }, &mut Tx::default());
    // As the window has it, the prompt focused.
    keys::in_issues(app, &session, &key, tx) || app.typing_key(session.as_deref(), &key, tx)
}

fn escape(app: &mut App) -> bool {
    let key = KeyEvent {
        key: Key::Escape,
        mods: Mods::NONE,
    };
    keys::escape(app, &key, &mut Tx::default())
}

fn text(app: &App, at: &Composer) -> (String, usize) {
    let typing = &app.part::<Held>().unwrap().at(at).unwrap().typing;
    (typing.text.clone(), typing.caret)
}

/// The open menu as a reader sees it: what leads each row, and which is lit.
fn seen(app: &App, at: &Composer) -> Option<(Vec<String>, usize, Option<&'static str>)> {
    let menu = menu::open(app, at)?;
    let rows = match menu.rows {
        Rows::Commands(groups) => groups.iter().flat_map(|g| &g.items).map(|c| c.name.clone()).collect(),
        Rows::Files(rows) => rows.iter().map(|f| f.path.clone()).collect(),
        Rows::Bots(rows) => rows.iter().map(|b| b.name.clone()).collect(),
        Rows::Tasks { rows, .. } => rows.iter().map(|s| s.session_id.clone()).collect(),
        Rows::Issues(rows) => rows.iter().map(|i| i.identifier.clone()).collect(),
        Rows::Prs(rows) => rows.iter().map(|(_, id)| id.clone()).collect(),
    };
    Some((rows, menu.active, menu.note))
}

fn rows(app: &App, at: &Composer) -> Vec<String> {
    seen(app, at).map(|(rows, ..)| rows).unwrap_or_default()
}

#[test]
fn the_arrows_go_round_and_a_new_query_starts_at_the_top() {
    let mut app = app(&[]);
    let at = type_in(&mut app, "/");
    assert_eq!(rows(&app, &at).len(), 3);
    assert!(press(&mut app, Key::Up));
    assert_eq!(seen(&app, &at).unwrap().1, 2);
    assert!(press(&mut app, Key::Down));
    assert_eq!(seen(&app, &at).unwrap().1, 0);
    press(&mut app, Key::Down);
    // The caret moving inside the same query leaves the row alone.
    type_in(&mut app, "|/");
    type_in(&mut app, "/c");
    assert_eq!(seen(&app, &at).unwrap().1, 0);
}

#[test]
fn enter_and_tab_pick_and_a_modified_enter_is_left_to_its_chord() {
    let command = Mods {
        cmd: true,
        ..Mods::NONE
    };
    for key in [Key::Enter, Key::Tab] {
        let mut app = app(&[]);
        let at = type_in(&mut app, "/rev");
        assert!(!press_with(&mut app, Key::Enter, command));
        assert!(press(&mut app, key));
        assert_eq!(text(&app, &at), ("/review ".into(), 8));
        assert!(menu::open(&app, &at).is_none(), "a pick shuts it");
        assert!(!press(&mut app, Key::Enter), "and gives the keys back");
    }
}

#[test]
fn return_is_held_only_on_a_bare_hash_whose_list_is_empty() {
    let mut app = app(&[("list_issues_page", json!({ "issues": [] }))]);
    let at = type_in(&mut app, "fix #");
    assert_eq!(menu::open(&app, &at).expect("a list, saying why").rows.len(), 0);
    assert!(press(&mut app, Key::Enter));
    type_in(&mut app, "border #ff0000");
    assert!(!press(&mut app, Key::Enter));
    type_in(&mut app, "fix #");
    press(&mut app, Key::Escape);
    assert!(!press(&mut app, Key::Enter), "put away, Return sends again");
}

#[test]
fn escape_shuts_the_menu_until_the_caret_leaves_the_token() {
    let mut app = app(&[]);
    let at = type_in(&mut app, "/re");
    assert!(escape(&mut app));
    assert!(menu::open(&app, &at).is_none());
    assert!(!escape(&mut app), "the next one is the turn's");
    type_in(&mut app, "/rev");
    assert!(menu::open(&app, &at).is_none());
    type_in(&mut app, "/rev x");
    type_in(&mut app, "/rev| x");
    assert!(menu::open(&app, &at).is_some());
}

#[test]
fn escape_on_one_command_does_not_shut_the_next() {
    let skill = json!([{ "name": "ship", "description": "Ship it (user)" }]);
    let mut app = app(&[("list_slash_commands", skill)]);
    type_in(&mut app, "/sh| and /sh");
    assert!(escape(&mut app));
    let at = type_in(&mut app, "/sh and /sh");
    assert_eq!(rows(&app, &at), ["ship"]);
}

#[test]
fn an_agent_with_no_commands_says_so_and_a_failed_read_says_nothing() {
    let mut none = app(&[("list_slash_commands", json!([]))]);
    let at = type_in(&mut none, "/");
    assert_eq!(
        seen(&none, &at).unwrap().2,
        Some("This agent publishes no slash commands")
    );
    let at = type_in(&mut none, "and then /");
    assert!(menu::open(&none, &at).is_none(), "not in the middle of a sentence");

    let mut failed = app(&[("list_slash_commands", json!("nonsense"))]);
    let at = type_in(&mut failed, "/");
    assert!(menu::open(&failed, &at).is_none());
}

#[test]
fn a_query_no_command_matches_shuts_quietly() {
    let mut app = app(&[]);
    let at = type_in(&mut app, "/xyzzy");
    assert!(menu::open(&app, &at).is_none());
}

#[test]
fn sending_records_the_commands_used() {
    let ship = json!([{ "name": "ship", "description": "Ship it (user)" }]);
    let mut app = app(&[("list_slash_commands", ship)]);
    let at = type_in(&mut app, "/compact then /ship it");
    let sent = Action::Sent {
        session: at,
        text: "/compact then /ship it".into(),
    };
    app.act(sent.clone(), &mut Tx::default());
    assert_eq!(crate::recent::list(&app), ["ship", "compact"]);
    app.act(sent, &mut Tx::default());
    assert_eq!(crate::recent::list(&app).len(), 2);
}

#[test]
fn a_file_pick_writes_its_path() {
    let mut app = app(&[]);
    let at = type_in(&mut app, "read @a| now");
    assert_eq!(rows(&app, &at), ["src/a.rs", "b.rs"]);
    press(&mut app, Key::Enter);
    assert_eq!(text(&app, &at).0, "read @src/a.rs now");
}

#[test]
fn a_bots_at_offers_the_other_bots_and_reads_no_files() {
    let mut app = app(&[("search_files", Value::Null)]);
    let at = type_as(&mut app, "bot-chat", BOT, "ask @");
    assert_eq!(seen(&app, &at).unwrap(), (vec![], 0, Some("No other bots")));
    let mut bots = serde_json::to_value(&app.store.bots).unwrap();
    bots.as_array_mut().unwrap().push(json!({
        "id": "w", "name": "Writer", "path": "/home/ada/.dray/bots/writer", "created": "2025-12-01T09:00:00Z",
    }));
    app.store.land_bots(bots);
    let at = type_as(&mut app, "bot-chat", BOT, "ask @WRI");
    assert_eq!(rows(&app, &at), ["Writer"]);
    press(&mut app, Key::Enter);
    assert_eq!(text(&app, &at).0, "ask @Writer (w) ");
}

#[test]
fn a_task_menu_lists_the_projects_other_tasks_in_the_indexs_order() {
    let mut app = app(&[]);
    let at = type_in(&mut app, "ask &");
    let found = rows(&app, &at);
    assert!(!found.iter().any(|id| id == "idle" || id == "site"), "{found:?}");
    let index = app.store.sessions.iter().map(|s| &s.session_id);
    let order: Vec<_> = index.filter(|id| found.contains(id)).collect();
    assert_eq!(found.iter().collect::<Vec<_>>(), order);
    let at = type_in(&mut app, "ask &flaky");
    assert_eq!(rows(&app, &at), ["done"]);
    let at = type_in(&mut app, "ask &nothing-like-it");
    assert!(menu::open(&app, &at).is_none());
    let at = type_as(&mut app, "site", world::SITE, "ask &");
    assert_eq!(seen(&app, &at).unwrap().2, Some("No other tasks in this project"));
}

#[test]
fn a_space_hides_the_tasks_of_the_others() {
    let mut app = app(&[]);
    app.prefs.set("ade.space", "work");
    let at = type_in(&mut app, "ask &");
    assert!(!rows(&app, &at).is_empty(), "no such space is every project");
    app.prefs.set("ade.spaces", json!(["work"]));
    assert!(rows(&app, &at).is_empty());
    app.store.projects[0].space = Some("work".into());
    assert!(!rows(&app, &at).is_empty());
}

#[test]
fn a_bots_tasks_are_its_own_at_any_depth() {
    let mut app = app(&[]);
    let mut add = |id: &str, at: &str, more: Value| {
        let mut item = session_json(id, id, "2026-01-01T09:00:00Z", more);
        item["created"] = json!(format!("2026-01-01T{at}:00Z"));
        app.store.sessions.push(serde_json::from_value(item).unwrap());
    };
    add("old", "09:00", json!({ "parentSessionId": "bot-chat" }));
    add("new", "10:00", json!({ "parentSessionId": "bot-chat" }));
    add("under-old", "11:00", json!({ "parentSessionId": "old" }));
    add(
        "adopted",
        "08:00",
        json!({ "parentSessionId": "gone", "adoptedBy": "bot-chat" }),
    );
    add(
        "settled",
        "12:00",
        json!({ "parentSessionId": "bot-chat", "archived": true }),
    );
    let at = type_as(&mut app, "bot-chat", BOT, "ask &");
    assert_eq!(rows(&app, &at), ["new", "old", "under-old", "adopted"]);
}

#[test]
fn an_issue_picked_twice_comes_back_out() {
    let mut app = app(&[]);
    let at = type_in(&mut app, "fix #");
    press(&mut app, Key::Enter);
    assert_eq!(text(&app, &at).0, "fix #DRA-1 One ");
    let at = type_in(&mut app, "fix #DRA-1 One and #");
    assert!(menu::tagged(&app, &at).contains("dra-1"));
    press(&mut app, Key::Enter);
    assert_eq!(text(&app, &at).0, "fix and");
}

#[test]
fn a_command_enter_adds_one_and_keeps_the_list_up() {
    let mut app = app(&[]);
    let at = type_in(&mut app, "fix #");
    let command = Mods {
        cmd: true,
        ..Mods::NONE
    };
    assert!(press_with(&mut app, Key::Enter, command));
    assert_eq!(text(&app, &at).0, "fix #DRA-1 One #");
    assert_eq!(rows(&app, &at), ["DRA-1", "DRA-2"]);
    assert!(menu::tagged(&app, &at).contains("dra-1"));
}

#[test]
fn shift_tab_flips_to_pull_requests_even_with_no_rows() {
    let mut app = app(&[("list_issues_page", json!({ "issues": [] }))]);
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    let at = type_in(&mut app, "fix #");
    assert_eq!(seen(&app, &at).unwrap().2, Some("Nothing assigned to you."));
    assert!(press_with(&mut app, Key::Tab, shift));
    assert_eq!(rows(&app, &at), ["monorepo-labs/dray#12"], "open ones alone");
    assert!(press_with(&mut app, Key::Tab, shift));
    assert!(rows(&app, &at).is_empty());
    type_in(&mut app, "/re");
    let _ = press_with(&mut app, Key::Tab, shift);
    assert!(!listing::lists_prs(&app), "nowhere but in the # menu");
}

#[test]
fn a_composer_off_screen_stops_the_pull_request_reads() {
    let mut app = app(&[]);
    app.prefs.set("ade.mentionKind", "prs");
    let at = type_in(&mut app, "fix #");
    let watching = |app: &App, at| app.part::<Held>().unwrap().at(at).unwrap().watching.clone();
    assert_eq!(watching(&app, &at).as_deref(), Some("github:ada/dray"));
    app.nav.page = Page::Settings;
    ui_prs::refresh(&mut app);
    assert_eq!(watching(&app, &at), None);
    app.nav.page = Page::Task;
    let at = type_in(&mut app, "fix #");
    assert_eq!(watching(&app, &at).as_deref(), Some("github:ada/dray"));
    assert_eq!(rows(&app, &at), ["monorepo-labs/dray#12"]);
}

#[test]
fn a_failed_pull_request_read_says_why() {
    let mut app = app(&[("pr_marks", Value::Null)]);
    app.prefs.set("ade.mentionKind", "prs");
    let at = type_in(&mut app, "fix #");
    assert_eq!(seen(&app, &at).unwrap().2, Some("Couldn't read pull requests."));
}

#[test]
fn a_folder_with_no_repository_says_so() {
    let mut app = app(&[("github_repo", Value::Null)]);
    app.prefs.set("ade.issueTracker", "github");
    let at = type_in(&mut app, "fix #");
    assert_eq!(seen(&app, &at).unwrap().2, Some("No GitHub repository here."));
    app.prefs.set("ade.mentionKind", "prs");
    let at = type_in(&mut app, "fix #1");
    assert_eq!(seen(&app, &at).unwrap().2, Some("No GitHub repository here."));
}

#[test]
fn a_bots_repository_is_its_pick_then_the_issues_pages_then_the_first() {
    use crate::repo_menu::picked;
    let mut app = app(&[]);
    assert_eq!(picked(&app, BOT), None, "unread, and nothing picked");
    type_as(&mut app, "bot-chat", BOT, "merge #");
    assert_eq!(picked(&app, BOT), Some(Some("ada/dray".into())));
    app.prefs.set("ade.issueRepo", "ada/site");
    assert_eq!(picked(&app, BOT), Some(Some("ada/site".into())));
    app.prefs.set("ade.botMentionRepo", json!({ BOT: "ada/dray" }));
    assert_eq!(picked(&app, BOT), Some(Some("ada/dray".into())));
    app.prefs.set("ade.botMentionRepo", json!({ BOT: "ada/gone" }));
    assert_eq!(picked(&app, BOT), Some(Some("ada/site".into())));
}

#[test]
fn a_bot_with_no_project_on_github_says_so() {
    let mut app = app(&[("list_issue_filters", json!({ "teams": [] }))]);
    app.prefs.set("ade.mentionKind", "prs");
    let at = type_as(&mut app, "bot-chat", BOT, "merge #");
    assert_eq!(seen(&app, &at).unwrap().2, Some("No attached project is on GitHub."));
}

#[test]
fn a_project_is_every_checkout_of_it_and_no_project_is_one() {
    let mut app = app(&[]);
    let mut add = |id: &str, path: &str| {
        let more = json!({ "projectPath": path, "cwd": path });
        let item = session_json(id, id, "2026-01-01T09:00:00Z", more);
        app.store.sessions.push(serde_json::from_value(item).unwrap());
    };
    add("scratch-1", "/home/ada/.dray/scratch/2026-01-01-one-0a1b2c");
    add("scratch-2", "/home/ada/.dray/scratch/2026-01-02-two-3d4e5f");
    let at = type_as(
        &mut app,
        "scratch-1",
        "/home/ada/.dray/scratch/2026-01-01-one-0a1b2c",
        "ask &",
    );
    assert_eq!(rows(&app, &at), ["scratch-2"]);
    let mut pick = app.part::<Held>().unwrap().at(&at).unwrap().typing.clone();
    (pick.session, pick.cwd) = (None, Some("/:no-project".into()));
    app.act(Action::Typed(pick), &mut Tx::default());
    assert_eq!(rows(&app, &None), ["scratch-1", "scratch-2"]);
    let at = type_in(&mut app, "ask &");
    assert!(!rows(&app, &at).contains(&"site".into()));
    for project in &mut app.store.projects {
        project.remote = Some("github.com/ada/dray".into());
    }
    assert!(rows(&app, &at).contains(&"site".into()));
}

#[test]
fn a_bots_tasks_stand_a_loop_in_the_index() {
    let mut app = app(&[]);
    for (id, parent) in [
        ("b", "bot-chat"),
        ("c", "b"),
        ("b", "c"),
        ("own", "own"),
        ("put-away", "bot-chat"),
        ("under", "put-away"),
    ] {
        let more = json!({ "parentSessionId": parent, "archived": id == "put-away" });
        let item = session_json(id, id, "2026-01-01T09:00:00Z", more);
        app.store.sessions.push(serde_json::from_value(item).unwrap());
    }
    let at = type_as(&mut app, "bot-chat", BOT, "ask &");
    assert_eq!(rows(&app, &at), ["b", "c"]);
}

#[test]
fn coming_back_to_a_composer_starts_afresh() {
    let mut app = app(&[]);
    let at = type_in(&mut app, "read @a");
    press(&mut app, Key::Down);
    assert_eq!(seen(&app, &at).unwrap().1, 1);
    type_as(&mut app, "working", world::DRAY, "");
    let file =
        json!([{ "path": "a.new", "name": "a.new", "dir": "" }, { "path": "a.old", "name": "a.old", "dir": "" }]);
    answer(&mut app, &[("search_files", file)]);
    let at = type_in(&mut app, "read @a");
    assert_eq!(
        seen(&app, &at).unwrap(),
        (vec!["a.new".into(), "a.old".into()], 0, None)
    );
}

#[test]
fn a_failed_command_list_is_asked_for_again() {
    let mut app = app(&[]);
    app.answers(&[]);
    let at = type_as(&mut app, "idle", "/home/ada/other", "/");
    assert!(menu::open(&app, &at).is_none());
    type_as(&mut app, "working", world::DRAY, "");
    answer(&mut app, &[]);
    let at = type_as(&mut app, "idle", "/home/ada/other", "/");
    assert_eq!(rows(&app, &at).len(), 3);
}

#[test]
fn a_removed_plugins_pick_reads_as_linear() {
    let mut app = app(&[("get_integrations", json!({}))]);
    app.prefs.set("ade.issueTracker", "jira");
    let trackers = &app.part::<Held>().unwrap().trackers;
    assert_eq!(trackers.effective("jira"), "linear");
    assert_eq!(crate::owed::trackers::Integrations::default().effective("jira"), "jira");
}
