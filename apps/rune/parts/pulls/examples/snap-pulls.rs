//! `./snap pulls`

use ui_base::kit::At;
use ui_base::rune::Side;
use ui_base::rune::{Tx, col, el, row};
use ui_base::store::fixture::{project, session_json};
use ui_base::{Action, App, Page, Place, Value, fixture, json, snapshot};

fn search() -> Value {
    serde_json::from_str(include_str!("../fixtures/search.json")).expect("valid JSON")
}

fn marks() -> Value {
    let found = search();
    let all = found["prs"].as_array().expect("a list").iter();
    all.map(|p| p["mark"].clone()).collect()
}

/// A project as the server lists it.
fn listed(path: &str, remote: Option<&str>) -> Value {
    let mut project = serde_json::to_value(project(path)).expect("a project");
    project["remote"] = json!(remote);
    project
}

/// Every project with a GitHub remote, and a server that answers everything.
fn setup(app: &mut App) {
    app.use_parts(&[&part_pulls::Pulls]);
    fixture::world(app);
    app.nav.page = Page::Pulls;
    app.store.land_projects(json!([
        listed(fixture::DRAY, Some("github.com/acme/dray")),
        listed(fixture::SITE, Some("github.com/acme/site")),
    ]));
    app.prefs.set("ade.pullsScope", "all");
    answer(app, &[]);
    app.stage((860.0, 640.0), page);
}

/// The page, and its details beside it without the strip the panel draws over them.
fn page(app: &App) -> ui_base::rune::El {
    let page = app.draw(Place::Page(Page::Pulls)).unwrap_or_else(el);
    let pane = app.draw(Place::Detail(Page::Pulls)).map(|pane| {
        let edge = el().w(1.0).h_full().fill(app.look().c.border);
        row().h_full().child(edge).child(col().w(512.0).h_full().child(pane))
    });
    row()
        .w_full()
        .h_full()
        .child(col().grow(1.0).min_w(0.0).h_full().child(page))
        .children(pane)
}

/// The usual answers, with `own` in place of any of them.
fn answer(app: &mut App, own: &[(&str, Value)]) {
    let branch: Value = serde_json::from_str(include_str!("../fixtures/branch.json")).expect("valid JSON");
    let task = |id: &str, title: &str, at: &str, more: Value| {
        let mut item = session_json(id, title, &format!("2026-01-01T{at}:00Z"), more);
        item["projectPath"] = fixture::DRAY.into();
        item["branch"] = "sidebar-jump".into();
        item
    };
    let settled = json!([
        task(
            "t1",
            "Keep the list still under a merge",
            "10:30",
            json!({ "parentSessionId": "bot-chat", "cwd": "/home/ada/dray" })
        ),
        task(
            "t2",
            "Find why the sidebar jumps",
            "09:00",
            json!({ "archived": true, "cwd": "/home/ada/dray" })
        ),
        task(
            "t3",
            "Read the scroll code",
            "08:00",
            json!({ "archived": true, "parentSessionId": "bot-chat", "cwd": "/home/ada/dray" })
        ),
    ]);
    let mut answers = vec![
        ("pr_search", search()),
        ("pr_marks", marks()),
        ("prs_for_branch", branch),
        (
            "repo_checkouts",
            json!({ "github.com/acme/dray": fixture::DRAY, "github.com/acme/site": fixture::SITE }),
        ),
        ("list_session_index_items", settled),
        (
            "list_models",
            json!([{ "id": "opus", "label": "Opus 5.6", "arg": "opus", "efforts": ["low", "high"], "defaultEffort": "high" }]),
        ),
    ];
    answers.retain(|(cmd, _)| !own.iter().any(|(o, _)| o == cmd));
    answers.extend(own.iter().cloned());
    app.answers(&answers);
}

fn everyone(app: &mut App) {
    setup(app);
    app.prefs.set("ade.pullsPeople", "all");
}

fn narrow(app: &mut App) {
    everyone(app);
    app.stage((370.0, 640.0), page);
}

/// The page `apps/desktop/demo/pr-inbox.html` mounts, on its own data, to set the
/// two side by side at 1200 by 800.
fn beside_react(app: &mut App) {
    everyone(app);
    let marks: Value = serde_json::from_str(include_str!("../fixtures/demo.json")).expect("valid JSON");
    let task = |id: &str, title: &str, number: u32, archived: bool| {
        let at = "2026-01-01T11:55:00Z";
        session_json(
            id,
            title,
            at,
            json!({
                "projectPath": fixture::DRAY, "cwd": fixture::DRAY,
                "branch": format!("worktree-pr-{number}"), "archived": archived,
            }),
        )
    };
    app.store
        .land_projects(json!([listed(fixture::DRAY, Some("github.com/monorepo-labs/dray"))]));
    let shop = json!([listed("dray://sandbox/home/ada/shop", None)]);
    app.store.land_projects_of("sandbox", shop);
    app.store.land_bots(json!([]));
    app.store.land_sessions(json!([
        task("s-1340", "Plan and build the pull requests page", 1340, false),
        task("s-1338", "Hover prefetch for bot chats", 1338, false),
        task("s-1338b", "Review the hover prefetch", 1338, false),
    ]));
    let branch = json!([{
        "number": 1340, "title": "", "url": "", "state": "OPEN", "headRefName": "worktree-pr-1340", "comments": [],
    }]);
    let settled = json!([task("s-1335", "dray session detach", 1335, true)]);
    answer(
        app,
        &[
            ("pr_marks", marks),
            ("prs_for_branch", branch),
            ("list_session_index_items", settled),
        ],
    );
    app.prefs.set("ade.pullsScope", "space");
    app.stage((1200.0, 750.0), page);
}

fn picked(app: &mut App, words: &str) {
    setup(app);
    app.stage((1180.0, 720.0), page);
    part_pulls::stage(app, 412, words);
}

fn main() {
    snapshot::run(&[
        ("beside-react", beside_react),
        ("beside-react-picked", |app| {
            beside_react(app);
            part_pulls::stage(app, 1340, "");
        }),
        ("involving", setup),
        ("pulls-page-groups", |app| {
            everyone(app);
            let shop = json!([listed("dray://studio/home/ada/shop", None)]);
            app.store.land_projects_of("studio", shop);
        }),
        ("pulls-page-narrow", narrow),
        ("pull-detail-start-box", |app| {
            picked(app, "Answer both comments, then rebase.");
            app.act(Action::PickComments(vec!["c1".into(), "c2".into()]), &mut Tx::default());
        }),
        ("pull-detail-task", |app| {
            app.prefs.set("dray.prStartMode", "task");
            picked(app, "");
        }),
        ("pull-detail-long-text", |app| {
            picked(
                app,
                &"Keep the row under the pointer where it is, whatever is added above it. ".repeat(16),
            );
        }),
        ("pull-detail-fork", |app| {
            setup(app);
            app.stage((1180.0, 720.0), page);
            part_pulls::stage(app, 398, "");
        }),
        ("pull-detail-two-bots", |app| {
            picked(app, "");
            app.stage((1180.0, 790.0), page);
            let bot = |id: &str, name: &str| json!({ "id": id, "name": name, "path": format!("/b/{id}"), "created": "2025-12-01T09:00:00Z" });
            app.store
                .land_bots(json!([bot("dev", "Developer"), bot("rev", "Reviewer")]));
            app.open_menu(
                "pulls/start-bot",
                At::Key("pulls/start-bot-trigger".into(), Side::Bottom),
            );
        }),
        ("menu-earlier", |app| {
            picked(app, "");
            app.open_menu("pulls/earlier", At::Key("pulls/earlier-trigger".into(), Side::Bottom));
        }),
        ("menu-scope", |app| {
            setup(app);
            app.open_menu("pulls/scopes", At::Key("pulls/scope".into(), Side::Bottom));
        }),
        ("menu-repos", |app| {
            setup(app);
            app.prefs.set("ade.pullsRepo", "acme/dray");
            app.open_menu("pulls/repos", At::Key("pulls/repos/trigger".into(), Side::Bottom));
        }),
        ("menu-long", |app| {
            setup(app);
            let mut found = search();
            let one = found["prs"][2].clone();
            let more = (0..60).map(|n| {
                let mut pr = one.clone();
                pr["repo"] = json!(format!("acme/service-{n:02}"));
                pr["mark"]["url"] = json!(format!("https://github.com/acme/service-{n:02}/pull/1"));
                pr
            });
            found["prs"].as_array_mut().expect("a list").extend(more);
            answer(app, &[("pr_search", found)]);
            app.open_menu("pulls/repos", At::Key("pulls/repos/trigger".into(), Side::Bottom));
        }),
        ("empty", |app| {
            setup(app);
            app.prefs.set("ade.pullsPeople", "review");
            app.prefs.set("ade.pullsScope", "space");
            answer(app, &[("pr_search", json!({ "viewer": "ada", "prs": [] }))]);
        }),
        ("no-projects", |app| {
            everyone(app);
            app.store.land_projects(json!([]));
            app.store.land_sessions(json!([]));
        }),
        ("failed", |app| {
            setup(app);
            let mut found = search();
            found["failed"] = json!([{ "host": "gitlab.com", "detail": "gitlab.com did not answer in time" }]);
            answer(app, &[("pr_search", found)]);
        }),
        ("no-gh", |app| {
            setup(app);
            app.replies(&[("pr_search", Err(json!({ "kind": "no_cli" })))]);
        }),
        ("logged-out", |app| {
            setup(app);
            app.replies(&[(
                "pr_search",
                Err(json!({ "kind": "glab_not_authenticated", "detail": "git.acme.dev" })),
            )]);
        }),
        ("many", |app| {
            setup(app);
            let mut found = search();
            let one = found["prs"][2].clone();
            let more = (0..300).map(|n| {
                let mut pr = one.clone();
                pr["mark"]["number"] = json!(1000 + n);
                pr["mark"]["url"] = json!(format!("https://github.com/acme/dray/pull/{}", 1000 + n));
                pr
            });
            found["prs"].as_array_mut().expect("a list").extend(more);
            answer(app, &[("pr_search", found)]);
        }),
    ]);
}
