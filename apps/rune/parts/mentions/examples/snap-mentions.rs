//! `./snap mentions`

use part_mentions::Mentions;
use rune::{El, col, el, row, text};
use ui_base::shell::COLUMN;
use ui_base::store::fixture::session_json;
use ui_base::{App, Part, Place, Value, fixture, json, snapshot, type_};

#[path = "../fixtures/composer.rs"]
mod composer;
use composer::Composer;

const BOT: &str = "/home/ada/.dray/bots/developer";

fn account(tracker: &str) -> Value {
    json!({ "tracker": tracker, "userId": "ada", "userName": "Ada", "orgName": "" })
}

fn issue(tracker: &str, id: &str, title: &str, state: (&str, &str, &str), priority: &str) -> Value {
    json!({
        "tracker": tracker, "id": id, "identifier": id, "title": title, "url": "", "priority": priority,
        "state": { "id": state.1, "name": state.0, "kind": state.1, "color": state.2 },
        "assignee": null, "labels": [], "team": null, "project": null, "updatedAt": "2026-01-01T09:00:00Z",
    })
}

fn pr(number: u64, title: &str, updated: &str, draft: bool, checks: &str) -> Value {
    json!({
        "number": number, "url": format!("https://github.com/ada/dray/pull/{number}"),
        "headRefName": format!("fix-{number}"), "isDraft": draft, "state": "OPEN", "checksState": checks,
        "mergeable": null, "mergeStateStatus": null, "reviewDecision": null,
        "listing": {
            "title": title, "author": "ada", "authorAvatar": null, "updatedAt": updated,
            "additions": 1, "deletions": 1, "commentCount": 0, "isCrossRepository": false, "viewerDidAuthor": true, "reviewRequested": false,
        },
    })
}

fn command(name: &str, hint: &str, description: &str) -> Value {
    json!({ "name": name, "argumentHint": hint, "description": description, "aliases": [] })
}

fn answers() -> Vec<(&'static str, Value)> {
    let file = |path: &str| {
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        json!({ "path": path, "name": name, "dir": dir })
    };
    vec![
        ("warm_file_index", Value::Null),
        (
            "search_files",
            json!([
                file("README.md"),
                file("src/components/composer/PickerMenu.tsx"),
                file("src/components/composer/SlashCommandMenu.tsx"),
                file("src/lib/slash.ts"),
                file(
                    "src-tauri/src/harness/claude_code/fixtures/a/folder/deep/enough/that/its/path/has/to/be/cut/short/parser.rs"
                ),
                file("package.json"),
                file("src/App.tsx"),
                file("src/main.tsx"),
                file("vite.config.ts"),
            ]),
        ),
        (
            "list_slash_commands",
            json!([
                command(
                    "compact",
                    "<optional instructions>",
                    "Clear the conversation history but keep a summary in context"
                ),
                command("context", "", "Show how much of the context window is in use"),
                command("review", "[pr]", "Review a pull request"),
                command("init", "", "Write a CLAUDE.md for this codebase"),
                command(
                    "caveman-commit",
                    "",
                    "Write a Conventional Commits message compressed to intent only. (user)"
                ),
                command(
                    "greploop",
                    "",
                    "Improve a pull request until its review is clean. (project)"
                ),
                command("vercel:deploy", "[prod]", "(vercel) Deploy this project"),
            ]),
        ),
        ("github_repo", json!("ada/dray")),
        (
            "get_integrations",
            json!({
                "linear": account("linear"), "github": account("github"), "gitlab": null,
                "gitlabReading": false, "off": [], "on": [], "plugins": [],
            }),
        ),
        (
            "list_issues_page",
            json!({ "next": null, "missing": [], "issues": [
                issue("linear", "DRA-53", "Issue tracker integration", ("In Progress", "started", "#f2c94c"), "urgent"),
                issue("linear", "DRA-60", "Triage what came in over the holidays", ("Triage", "triage", "#e2a336"), "high"),
                issue("linear", "DRA-7", "The composer loses its caret after a pick made with the pointer while the window is behind another one, on Linux", ("Todo", "unstarted", "#e2e2e2"), "medium"),
                issue("linear", "DRA-104", "Quiet the build log", ("Backlog", "backlog", "#bec2c8"), "low"),
                issue("linear", "DRA-41", "Ship it", ("Done", "completed", "#5e6ad2"), "none"),
                issue("linear", "DRA-12", "Not this one", ("Canceled", "canceled", "#95a2b3"), "none"),
            ] }),
        ),
        (
            "list_issue_filters",
            json!({ "teams": [
                { "id": "ada/dray", "name": "ada/dray" }, { "id": "ada/site", "name": "ada/site" },
                { "id": "ada/a-repository-with-a-very-long-name-indeed", "name": "" },
            ] }),
        ),
        (
            "pr_marks",
            json!([
                pr(1349, "Pull requests page", "2026-01-01T11:00:00Z", false, "CLEAR"),
                pr(
                    1290,
                    "Fix the sidebar jumping when a pull request merges",
                    "2026-01-01T10:00:00Z",
                    false,
                    "FAILING"
                ),
                pr(1312, "Port the settings page", "2026-01-01T09:00:00Z", true, "RUNNING"),
            ]),
        ),
    ]
}

fn world(app: &mut App) {
    app.use_parts(&[&Mentions, &Composer]);
    app.answers(&answers());
    fixture::world(app);
}

fn type_in(app: &mut App, session: Option<&str>, cwd: &str, prompt: &str) {
    Mentions.connected(app);
    composer::type_in(app, session, cwd, prompt);
    app.stage((COLUMN + 48.0, 460.0), stage);
}

fn stage(app: &App) -> El {
    let session = app.nav.session.as_deref();
    let composer = app.draw(Place::Composer(session)).unwrap_or_else(el);
    let prose = "The transcript goes on behind the menu, which is what its own surface has to hide. ";
    let behind = text(prose.repeat(14))
        .font(type_::CHAT)
        .color(app.look().c.foreground)
        .wrap()
        .w_full();
    let page = col().w_full().h_full().padding(24.0).fill(app.look().sheet());
    match session {
        Some(_) => page
            .justify_end()
            .child(row().absolute(24.0, 24.0).w(COLUMN).child(behind))
            .child(composer),
        None => page.child(composer),
    }
}

fn task(app: &mut App, prompt: &str) {
    world(app);
    type_in(app, Some("idle"), fixture::DRAY, prompt);
}

fn in_bot(app: &mut App, prompt: &str) {
    type_in(app, Some("bot-chat"), BOT, prompt);
}

fn main() {
    snapshot::run(&[
        ("slash", |app| {
            world(app);
            app.prefs
                .set("ade.recentCommands", json!(["review", "caveman-commit", "compact"]));
            type_in(app, Some("idle"), fixture::DRAY, "/");
        }),
        ("slash-search", |app| task(app, "/co")),
        ("slash-mid", |app| task(app, "Then run /ca| and push")),
        ("slash-none", |app| {
            world(app);
            let mut all = answers();
            all.retain(|(cmd, _)| *cmd != "list_slash_commands");
            all.push(("list_slash_commands", json!([])));
            app.answers(&all);
            type_in(app, Some("idle"), fixture::DRAY, "/");
        }),
        ("slash-new", |app| {
            world(app);
            type_in(app, None, fixture::DRAY, "/co");
        }),
        ("files", |app| task(app, "Look at @")),
        ("files-new", |app| {
            world(app);
            type_in(app, None, fixture::DRAY, "Look at @");
        }),
        ("bots", |app| {
            world(app);
            let bot = |id: &str, name: &str, shape: &str, colour: &str| {
                json!({
                    "id": id, "name": name, "path": format!("/home/ada/.dray/bots/{id}"), "created": "2025-12-01T09:00:00Z",
                    "avatar": { "shape": shape, "hue": 250.0, "colour": colour },
                })
            };
            app.store.land_bots(json!([
                bot("developer", "Developer", "cloud", "blue"),
                bot("writer", "Writer", "ghost", "pink"),
                bot("ops", "Ops", "clover", "green"),
            ]));
            in_bot(app, "Ask @");
        }),
        ("bots-none", |app| {
            world(app);
            in_bot(app, "Ask @");
        }),
        ("tasks", |app| {
            world(app);
            let twin = |id: &str, at: &str, branch: &str| {
                let more = json!({ "projectPath": fixture::DRAY, "cwd": fixture::DRAY, "branch": branch });
                serde_json::from_value(session_json(id, "Fix the flaky login test", at, more)).unwrap()
            };
            app.store
                .sessions
                .push(twin("twin", "2026-01-01T11:45:00Z", "worktree-quiet-river"));
            app.store.sessions.push(twin("twin-2", "2026-01-01T11:20:00Z", "main"));
            type_in(app, Some("idle"), fixture::DRAY, "Ask &");
        }),
        ("tasks-crew", |app| {
            world(app);
            for (id, parent, title) in [
                ("one", "bot-chat", "Port the mentions menus"),
                ("two", "one", "Compare them with React"),
                ("three", "bot-chat", "Write the release notes"),
            ] {
                let more = json!({ "parentSessionId": parent, "hidden": true });
                let item = session_json(id, title, "2026-01-01T11:00:00Z", more);
                app.store.sessions.push(serde_json::from_value(item).unwrap());
            }
            in_bot(app, "How is &");
        }),
        ("tasks-none", |app| {
            world(app);
            app.store.sessions.retain(|s| s.session_id == "idle");
            type_in(app, Some("idle"), fixture::DRAY, "Ask &");
        }),
        ("issues", |app| task(app, "Fix #")),
        ("issues-tagged", |app| task(app, "Fix #DRA-53 and #")),
        ("issues-new", |app| {
            world(app);
            type_in(app, None, fixture::DRAY, "Fix #");
        }),
        ("issues-empty", |app| {
            world(app);
            let mut all = answers();
            all.retain(|(cmd, _)| *cmd != "list_issues_page");
            all.push(("list_issues_page", json!({ "issues": [], "next": null, "missing": [] })));
            app.answers(&all);
            type_in(app, Some("idle"), fixture::DRAY, "Fix #");
        }),
        // Every answer here is immediate, so this is the list nobody asked for yet.
        ("loading", |app| {
            task(app, "Fix #");
            app.prefs.set("ade.mentionKind", "prs");
        }),
        ("pulls", |app| {
            world(app);
            app.prefs.set("ade.mentionKind", "prs");
            in_bot(app, "Merge #");
        }),
        ("pulls-new", |app| {
            world(app);
            app.prefs.set("ade.mentionKind", "prs");
            type_in(app, None, fixture::DRAY, "Merge #");
        }),
        ("pulls-failed", |app| {
            world(app);
            app.prefs.set("ade.mentionKind", "prs");
            let mut all = answers();
            all.retain(|(cmd, _)| *cmd != "pr_marks");
            app.answers(&all);
            type_in(app, Some("idle"), fixture::DRAY, "Merge #");
        }),
    ]);
}
