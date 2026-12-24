//! `./snap issues`

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ui_base::rune::Tx;
use ui_base::snapshot::Scene;
use ui_base::{Action, App, Page, Part, Place, Reply, Value, fixture, json, kit::At, rune, snapshot, type_};

const ISSUES: &str = include_str!("../fixtures/issues.json");
const PAGE: (f32, f32) = (900.0, 640.0);

type Answer = Arc<dyn Fn(&Value) -> Reply + Send + Sync>;

fn data() -> Value {
    serde_json::from_str(ISSUES).expect("the fixture parses")
}

fn always(v: Value) -> Answer {
    Arc::new(move |_| Ok(v.clone()))
}

/// Says where another part's own drawing goes: `tracker-settings`' two.
struct Neighbours;

impl Part for Neighbours {
    fn id(&self) -> &'static str {
        "neighbours"
    }

    fn draw(&self, place: Place, app: &App) -> Option<rune::El> {
        let name = match place {
            Place::TrackerSwitch => {
                let id = ui_issues::page_tracker(app)?.id;
                ui_issues::data(app).plugins().name(id)
            }
            Place::FirstTracker => "The first tracker",
            _ => return None,
        };
        let font = type_::medium(rune::TextStyle {
            size: 14.0,
            line_height: 20.0,
            ..type_::UI
        });
        Some(rune::text(name).font(font).color(app.look().c.foreground).py(6.0))
    }
}

/// Linear's rows as a plugin would answer them, whose identifiers carry its name.
fn jira(linear: &Value) -> Value {
    let mut rows = linear.clone();
    for half in ["open", "settled"] {
        for row in rows[half].as_array_mut().expect("a list") {
            let number = row["identifier"].as_str().expect("one").replace("DRA", "WEB");
            row["identifier"] = json!(format!("jira:{number}"));
            row["tracker"] = json!("jira");
        }
    }
    rows
}

/// The world with the fixture's issues in it, reading the trackers `on`.
fn open(app: &mut App, on: &str, tracker: &str, change: impl FnOnce(&mut HashMap<String, Answer>)) {
    app.use_parts(&[&ui_issues::IssueData, &part_issues::Issues, &Neighbours]);
    fixture::world(app);
    let all = data();
    for item in &mut app.store.sessions {
        if let Some([tracker, id, identifier]) = all["links"][&item.session_id].as_array().map(Vec::as_slice) {
            let link = json!({ "tracker": tracker, "id": id, "identifier": identifier, "title": "", "url": "" });
            item.issues = vec![serde_json::from_value(link).expect("a link")];
        }
    }
    // One issue's repository is attached, the rest are cloned as they start.
    app.store.projects[1].remote = Some("github.com/ada/site".into());
    let (mut rows, filters) = (all["rows"].clone(), all["filters"].clone());
    rows["jira"] = jira(&rows["linear"]);
    let page = move |args: &Value| {
        let q = &args["query"];
        let tracker = q["tracker"].as_str().unwrap_or_default();
        let half = if q["settled"] == true { "settled" } else { "open" };
        Ok(json!({ "issues": rows[tracker][half].as_array().cloned().unwrap_or_default(), "next": null }))
    };
    let filters = move |args: &Value| Ok(filters[args["tracker"].as_str().unwrap_or_default()].clone());
    let models = json!([
        { "id": "sonnet", "label": "Sonnet 5", "efforts": ["low", "medium", "high"], "defaultEffort": "high", "arg": "sonnet" },
        { "id": "haiku", "label": "Haiku 4.5", "efforts": [], "defaultEffort": null, "arg": "haiku" },
    ]);
    let mut answers: HashMap<String, Answer> = HashMap::from([
        ("get_integrations".into(), always(all["integrations"][on].clone())),
        ("list_issues_page".into(), Arc::new(page) as Answer),
        ("list_issue_filters".into(), Arc::new(filters) as Answer),
        ("list_models".into(), always(models)),
        ("get_issue".into(), always(Value::Null)),
        ("list_session_index_items".into(), always(json!([]))),
        ("send_issue_to_bot".into(), always(Value::Null)),
        ("send_msg".into(), always(json!({}))),
    ]);
    change(&mut answers);
    let commands: Vec<String> = answers.keys().cloned().collect();
    let commands: Vec<&str> = commands.iter().map(String::as_str).collect();
    app.answer_with(&commands, move |cmd, args| answers[cmd](args));
    app.prefs.set("ade.issueTracker", tracker);
    app.nav.page = Page::Issues;
    ui_issues::IssueData.connected(app);
    app.stage(PAGE, page_view);
}

fn page_view(app: &App) -> rune::El {
    let page = app.draw(Place::Page(Page::Issues)).unwrap_or_else(rune::el);
    rune::col().w_full().h_full().fill(app.look().sheet()).child(page)
}

/// The page with its details beside it, without the strip the panel draws over them.
fn beside(app: &App) -> rune::El {
    let pane = app.draw(Place::Detail(Page::Issues)).unwrap_or_else(rune::el);
    let side = |e: rune::El| rune::col().h_full().fill(app.look().sheet()).child(e);
    rune::row()
        .w_full()
        .h_full()
        .gap(6.0)
        .child(
            side(app.draw(Place::Page(Page::Issues)).unwrap_or_else(rune::el))
                .grow(1.0)
                .min_w(0.0),
        )
        .child(side(pane).w(400.0))
}

fn pick(app: &mut App, tracker: &str, at: usize) {
    let issue = serde_json::from_value(data()["rows"][tracker]["open"][at].clone()).expect("an issue");
    app.act(Action::OpenIssue(issue), &mut Tx::default());
    app.stage((1100.0, PAGE.1), beside);
}

fn menu(app: &mut App, id: &str) {
    app.open_menu(id, At::Key(id.into(), rune::Side::Bottom));
}

const LINEAR: fn(&mut App) = |app| open(app, "linear", "linear", |_| {});
const GITHUB: fn(&mut App) = |app| open(app, "linear", "github", |_| {});

const SCENES: &[Scene] = &[
    ("linear", LINEAR),
    ("github-all-repos", GITHUB),
    ("github-repo", |app| {
        app.prefs.set("ade.issueRepo", "monorepo-labs/dray");
        GITHUB(app);
    }),
    ("jira", |app| open(app, "linear", "jira", |_| {})),
    ("first-run", |app| open(app, "none", "linear", |_| {})),
    ("signed-out", |app| open(app, "signedOut", "github", |_| {})),
    ("no-trackers-read", |app| {
        let fails: Answer = Arc::new(|_| Err(json!("the server closed the connection before it answered")));
        open(app, "linear", "linear", |a| {
            drop(a.insert("get_integrations".into(), fails))
        });
    }),
    ("empty", |app| {
        let none = always(json!({ "issues": [], "next": null }));
        open(app, "linear", "linear", |a| {
            drop(a.insert("list_issues_page".into(), none))
        });
    }),
    // A key refused after the rows were read, which stay.
    ("refused", |app| {
        let (asked, rows) = (AtomicUsize::new(0), data()["rows"]["linear"]["open"].clone());
        let once: Answer = Arc::new(move |_| match asked.fetch_add(1, Ordering::Relaxed) {
            0 => Ok(json!({ "issues": rows, "next": null })),
            _ => Err(json!({ "kind": "unauthorized", "detail": "" })),
        });
        open(app, "linear", "linear", |a| {
            drop(a.insert("list_issues_page".into(), once))
        });
        ui_issues::IssueData.event("plugins_changed", &Value::Null, app, &mut Tx::default());
    }),
    ("offline", |app| {
        let down: Answer = Arc::new(|_| Err(json!({ "kind": "offline", "detail": "" })));
        open(app, "linear", "github", |a| {
            drop(a.insert("list_issues_page".into(), down))
        });
    }),
    // Hundreds, a page at a time, with a host that did not answer.
    ("many", |app| {
        let row = data()["rows"]["linear"]["open"][4].clone();
        let many: Answer = Arc::new(move |args| {
            let from: usize = args["after"].as_str().map_or(0, |a| a.parse().unwrap_or(0));
            let rows = (from..from + 100).map(|i| {
                let mut row = row.clone();
                row["id"] = json!(format!("m{i}"));
                row["identifier"] = json!(format!("DRA-{}", 2000 - i));
                row
            });
            Ok(json!({
                "issues": rows.collect::<Vec<_>>(), "next": (from + 100).to_string(),
                "missing": ["git.example.com did not answer."],
            }))
        });
        open(app, "linear", "linear", |a| {
            drop(a.insert("list_issues_page".into(), many))
        });
    }),
    ("narrow", |app| {
        LINEAR(app);
        app.stage((420.0, PAGE.1), page_view);
    }),
    ("several-bots", |app| {
        GITHUB(app);
        let mut bots = json!(app.store.bots);
        let mut second = bots[0].clone();
        second["id"] = json!("bot-2");
        second["name"] = json!("Release manager with a long name");
        second["avatar"] = json!({ "shape": "cloud", "hue": 20.0, "colour": "orange" });
        bots.as_array_mut().expect("a list").push(second);
        app.store.land_bots(bots);
    }),
    ("menu-filter", |app| {
        LINEAR(app);
        menu(app, "issues/filter");
    }),
    ("menu-status", |app| {
        LINEAR(app);
        menu(app, "issues/list/Open/DRA-168/status");
    }),
    ("menu-priority", |app| {
        LINEAR(app);
        menu(app, "issues/list/Open/DRA-168/priority");
    }),
    ("menu-repo", |app| {
        GITHUB(app);
        menu(app, "issues/repo");
    }),
    ("menu-label", |app| {
        app.prefs.set("ade.issueRepo", "monorepo-labs/dray");
        GITHUB(app);
        menu(app, "issues/label");
    }),
    ("pane-linear", |app| {
        LINEAR(app);
        app.prefs.set("dray.prStartMode", "task");
        pick(app, "linear", 0);
    }),
    ("pane-github", |app| {
        GITHUB(app);
        pick(app, "github", 1);
    }),
];

fn main() {
    snapshot::run(SCENES);
}
