//! `./snap issue-panel`

use base64::Engine;
use part_issue_panel::{IssuePanel, scene};
use ui_base::dray_core::issues::{IssueRef, IssueTracker};
use ui_base::kit::At;
use ui_base::rune::{self, Side, Tx, col, el};
use ui_base::{Action, App, PanelTab, Place, Value, fixture, json, snapshot};

const PANE: (f32, f32) = (420.0, 800.0);
const WINDOW: (f32, f32) = (1200.0, 800.0);

fn saved(file: &str, name: &str) -> Value {
    let all: Value = serde_json::from_str(file).expect("a fixture is JSON");
    all[name].clone()
}

fn issue(name: &str) -> Value {
    saved(include_str!("../fixtures/issues.json"), name)
}

fn tracker(name: &str) -> Value {
    saved(include_str!("../fixtures/trackers.json"), name)
}

fn link(detail: &Value) -> Value {
    json!({
        "tracker": detail["tracker"], "id": detail["id"], "identifier": detail["identifier"],
        "title": detail["title"], "url": detail["url"],
    })
}

/// The world with `links` on one session, and every read answered with `detail`.
fn start(app: &mut App, links: &[Value], detail: Option<&Value>) {
    app.use_parts(&[&IssuePanel, &ui_issues::IssueData]);
    fixture::world(app);
    let png = base64::engine::general_purpose::STANDARD.encode(include_bytes!("../fixtures/shot.png"));
    let mut answers = vec![
        ("get_integrations", tracker("integrations")),
        ("list_issue_filters", tracker("filters")),
        (
            "fetch_issue_asset",
            json!({ "mime": "image/png", "dataUrl": format!("data:image/png;base64,{png}"), "bytes": 48_200 }),
        ),
    ];
    answers.extend(detail.map(|d| ("get_issue", d.clone())));
    app.answers(&answers);
    ui_issues::read_trackers(app);
    link_to(app, "working", links);
}

fn link_to(app: &mut App, session: &str, links: &[Value]) {
    let links: Vec<IssueRef> = links
        .iter()
        .map(|l| serde_json::from_value(l.clone()).unwrap())
        .collect();
    let held = app.store.sessions.iter_mut().find(|i| i.session_id == session);
    held.expect("in the world").issues = links;
}

fn pane(app: &mut App) {
    app.stage(PANE, |app| {
        let panel = app.draw(Place::Panel(PanelTab::Issue, "working"));
        col().w_full().h_full().fill(app.look().c.background).children(panel)
    });
}

/// One Linear issue with all it can have.
fn full(app: &mut App) {
    let detail = issue("full");
    start(app, &[link(&detail)], Some(&detail));
    pane(app);
}

/// Pictures off the web, which stand bare, and uploads.
fn pictures(app: &mut App, description: &str) {
    let mut detail = issue("full");
    detail["description"] = json!(description);
    start(app, &[link(&detail)], Some(&detail));
    ui_pictures::supply(app, "https://x.test/shot.png", include_bytes!("../fixtures/shot.png"));
    ui_pictures::supply(app, "https://x.test/gone.png", b"");
    pane(app);
}

/// One GitHub issue, short enough to see all of its comment field.
fn short(app: &mut App) {
    let detail = issue("github");
    start(app, &[link(&detail)], Some(&detail));
    pane(app);
}

/// A panel wide enough for a menu to open over it.
fn with_menu(app: &mut App, menu: &str) {
    full(app);
    app.open_menu(menu, At::Key(menu.into(), Side::Bottom));
}

fn others() -> [Value; 3] {
    let more = |id: &str, identifier: &str, title: &str| json!({ "tracker": "linear", "id": id, "identifier": identifier, "title": title, "url": "https://linear.app" });
    [
        link(&issue("full")),
        more("u61", "DRA-61", "Hold the scroll offset while a row leaves"),
        more(
            "u70",
            "acme/web#1204",
            "The yearly toggle resets on a narrow window and nothing on the page says why it did",
        ),
    ]
}

fn form(app: &mut App, tracker: IssueTracker, place: Option<&str>) {
    start(app, &[], None);
    let mut tx = Tx::default();
    app.act(Action::NewIssue(Some((tracker, place.map(str::to_string)))), &mut tx);
    app.stage(WINDOW, |app| {
        el().size(WINDOW.0, WINDOW.1).fill(app.look().c.background)
    });
}

fn filled(app: &mut App) {
    form(app, IssueTracker::Github, Some("acme/web"));
    scene::write(
        app,
        "The yearly toggle resets on a narrow window",
        "Steps:\n\n1. Open the pricing page\n2. Pick Yearly\n3. Make the window narrow",
    );
}

fn main() {
    snapshot::run(&[
        ("pane-open", full),
        ("pictures", |app| {
            let said = "Before:\n\n![Before](https://x.test/shot.png)\n\n\
                Beside words ![small](https://x.test/shot.png) and after, then ![not there](https://x.test/gone.png) too.";
            pictures(app, said);
        }),
        ("pictures-in-blocks", |app| {
            let said = "- An item with [the log](https://uploads.linear.app/a/log) in it\n- Another\n\n\
                | Was | Is |\n|---|---|\n| ![was](https://uploads.linear.app/a/1.png) | ![is](https://x.test/shot.png) |\n\n\
                ![Uploaded](https://uploads.linear.app/a/shot.png)\n\nThe end.";
            pictures(app, said);
        }),
        ("many", |app| {
            let detail = issue("github");
            start(app, &others(), Some(&detail));
            pane(app);
        }),
        ("github", short),
        ("reading", |app| {
            start(app, &others(), None);
            app.replies(&[("get_issue", snapshot::WAITING)]);
            pane(app);
        }),
        ("unread", |app| {
            start(app, &others()[..1], None);
            pane(app);
        }),
        ("none", |app| {
            start(app, &[], None);
            pane(app);
        }),
        ("status-menu", |app| with_menu(app, "issue/u53/status")),
        ("long-menu", |app| {
            let mut detail = issue("full");
            let states = (1..=40).map(|n| json!({ "id": format!("n{n}"), "name": format!("State {n}"), "kind": "started", "color": "#f2c94c" }));
            detail["states"] = states.collect();
            start(app, &[link(&detail)], Some(&detail));
            pane(app);
            app.open_menu("issue/u53/status", At::Key("issue/u53/status".into(), Side::Bottom));
        }),
        ("priority-menu", |app| with_menu(app, "issue/u53/priority")),
        ("comment-written", |app| {
            short(app);
            scene::comment(
                app,
                "github:I_1",
                "Does it still jump\nwith the list at rest?",
                false,
                None,
            );
        }),
        ("comment-posting", |app| {
            short(app);
            scene::comment(app, "github:I_1", "Does it still jump?", true, None);
        }),
        ("comment-failed", |app| {
            short(app);
            let why = "No answer came back, so this may have been posted. Look in GitHub before you try again.";
            scene::comment(app, "github:I_1", "Does it still jump?", false, Some(why));
        }),
        ("card-issue", |app| {
            let detail = issue("github");
            start(app, &others()[..1], Some(&detail));
            let mut picked = link(&detail);
            picked["id"] = json!("");
            let issue = serde_json::from_value(picked).unwrap();
            let session = "working".to_string();
            app.act(Action::ShowIssue { session, issue }, &mut Tx::default());
            pane(app);
        }),
        ("bot-refresh", |app| {
            let detail = issue("github");
            start(app, &[], Some(&detail));
            link_to(app, "bot-chat", &[link(&detail)]);
            app.stage(PANE, |app| {
                app.draw(Place::Panel(PanelTab::Issue, "bot-chat"))
                    .unwrap_or_else(rune::el)
            });
        }),
        ("new", |app| form(app, IssueTracker::Linear, None)),
        ("new-filled", filled),
        ("new-failed", |app| {
            filled(app);
            let why = "GitHub didn't answer, so this may have been created. Look there before you try again.";
            scene::filing(app, false, Some(why));
        }),
        ("new-creating", |app| {
            filled(app);
            scene::filing(app, true, None);
        }),
        ("new-places", |app| {
            filled(app);
            app.open_menu(
                "new-issue/repository",
                At::Key("new-issue/repository".into(), Side::Bottom),
            );
        }),
        ("new-labels", |app| {
            filled(app);
            app.open_menu("new-issue/Labels", At::Key("new-issue/Labels".into(), Side::Bottom));
        }),
    ]);
}
