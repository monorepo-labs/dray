//! `./snap changes`

use part_changes::{Pose, SubTab, pose};
use serde_json::{Value, json};
use ui_base::store::fixture::event_json;
use ui_base::{App, Page, PanelTab, Place, Reply, View, fixture, snapshot};

const ID: &str = "working";
const COMMANDS: &[&str] = &[
    "changes_since",
    "file_change",
    "head_tree",
    "log_commits",
    "log_branch_commits",
    "get_session_page",
];

fn data() -> Value {
    serde_json::from_str(include_str!("../fixtures/repo.json")).expect("the fixture")
}

/// A repository with work in it: `fixtures/repo.json`.
fn repo(cmd: &str, args: &Value) -> Reply {
    let data = data();
    Ok(match cmd {
        "head_tree" => json!("aaaa"),
        "changes_since" if args["head"].is_null() => data["working"].clone(),
        "changes_since" => {
            let mut set = data["commit"].clone();
            set["base"] = args["baseline"].clone();
            set["head"] = args["head"].clone();
            set
        }
        "file_change" => {
            let path = args["path"].as_str().unwrap_or_default();
            let nothing = json!({ "oldText": null, "newText": null, "unreadable": "too_large" });
            data["files"].get(path).cloned().unwrap_or(nothing)
        }
        "log_commits" | "log_branch_commits" => {
            let skip = args["skip"].as_u64().unwrap_or(0) as usize;
            let log = data["log"].as_array().cloned().unwrap_or_default();
            let of = if cmd == "log_commits" { log.len() } else { 2 };
            json!(log.into_iter().take(of).skip(skip).collect::<Vec<_>>())
        }
        _ => json!({ "events": [], "olderBefore": null }),
    })
}

fn clean(cmd: &str, args: &Value) -> Reply {
    match cmd {
        "changes_since" => Ok(json!({ "base": "aaaa", "head": "aaaa", "files": [], "added": 0, "removed": 0 })),
        "log_commits" | "log_branch_commits" => Ok(json!([])),
        _ => repo(cmd, args),
    }
}

fn no_repo(cmd: &str, _: &Value) -> Reply {
    match cmd {
        "head_tree" => Ok(Value::Null),
        _ => Err(json!("not a git repository")),
    }
}

fn failing(cmd: &str, args: &Value) -> Reply {
    match cmd {
        "changes_since" if args["head"].is_null() => Err(json!(
            "this turn's snapshot is gone: git pruned it, so there is nothing to compare against"
        )),
        "file_change" => Err(json!("could not read the file from git")),
        "log_commits" => Err(json!("fatal: your current branch appears to be broken")),
        _ => repo(cmd, args),
    }
}

/// Three hundred files, and a full page of commits.
fn many(cmd: &str, args: &Value) -> Reply {
    match cmd {
        "changes_since" => {
            let files: Vec<_> = (0..300)
                .map(|i| {
                    json!({ "path": format!("crates/part-{}/src/generated/file_{i}.rs", i / 9), "oldPath": null,
                        "status": "modified", "added": i % 40, "removed": i % 7, "binary": false })
                })
                .collect();
            Ok(json!({ "base": "aaaa", "head": "bbbb", "files": files, "added": 5850, "removed": 897 }))
        }
        "log_commits" => {
            let commits: Vec<_> = (0..50)
                .map(|i| {
                    json!({ "sha": format!("{i:040x}"), "parent": "aaaa", "subject": format!("Commit number {i}"),
                        "body": "", "author": "Ada", "authorEmail": "", "authoredAt": "2025-12-30T10:00:00Z" })
                })
                .collect();
            Ok(json!(commits))
        }
        _ => repo(cmd, args),
    }
}

fn start(app: &mut App, answer: fn(&str, &Value) -> Reply) {
    app.use_parts(&[&part_changes::Changes]);
    fixture::world(app);
    app.answer_with(COMMANDS, answer);
    app.nav.session = Some(ID.into());
}

/// The transcript the panel reads its two trees out of.
fn transcript(app: &mut App, baseline: Option<&str>) {
    let prompt = json!({ "type": "user_message", "text": "Port it", "baseline": baseline });
    let mut tail = serde_json::to_value(app.store.session(ID)).expect("an entry");
    tail["events"] = json!([event_json(ID, "p1", 1, prompt)]);
    tail["olderBefore"] = Value::Null;
    app.store
        .open(ID)
        .land(serde_json::from_value(tail).expect("a transcript"));
    app.nav.panel = Some(PanelTab::Changes);
}

fn panel(app: &mut App, answer: fn(&str, &Value) -> Reply, baseline: Option<&str>, rows: &'static [&'static str]) {
    start(app, answer);
    transcript(app, baseline);
    pose(
        app,
        ID,
        Pose {
            rows,
            ..Pose::default()
        },
    );
    app.stage((512.0, 760.0), |app| {
        app.draw(Place::Panel(PanelTab::Changes, ID)).unwrap_or_else(rune::el)
    });
}

fn view(app: &mut App, answer: fn(&str, &Value) -> Reply, at: Pose) {
    start(app, answer);
    (app.nav.page, app.nav.view) = (Page::Task, View::Changes);
    pose(app, ID, at);
    app.stage((1100.0, 700.0), |app| {
        app.draw(Place::View(View::Changes, ID)).unwrap_or_else(rune::el)
    });
}

fn on(tab: SubTab) -> Pose {
    Pose {
        tab: Some(tab),
        ..Pose::default()
    }
}

fn picked(file: &'static str) -> Pose {
    Pose {
        file: Some(file),
        ..on(SubTab::Uncommitted)
    }
}

fn opened(message: bool) -> Pose {
    Pose {
        commit: Some(data()["log"][2].clone()),
        message,
        ..on(SubTab::History)
    }
}

fn main() {
    snapshot::run(&[
        ("changes-list", |app| {
            panel(app, repo, Some("aaaa"), &["src/lib/greeting.ts"])
        }),
        ("changes-notes", |app| {
            panel(
                app,
                repo,
                Some("aaaa"),
                &["data/huge.csv", "docs/latin1.txt", "src/new.rs"],
            )
        }),
        ("changes-empty", |app| panel(app, clean, Some("aaaa"), &[])),
        ("changes-no-repo", |app| panel(app, repo, None, &[])),
        ("changes-failed", |app| panel(app, failing, Some("aaaa"), &[])),
        ("changes-many", |app| panel(app, many, Some("aaaa"), &[])),
        ("diff-view-uncommitted-split", |app| view(app, repo, Pose::default())),
        ("diff-view-unified", |app| {
            view(app, repo, Pose::default());
            app.prefs.set("ade.diffStyle", "unified");
        }),
        ("diff-view-new-file", |app| view(app, repo, picked("src/new.rs"))),
        ("diff-view-deleted", |app| view(app, repo, picked("src/old.rs"))),
        ("diff-view-binary", |app| view(app, repo, picked("assets/logo.png"))),
        ("diff-too-large", |app| view(app, repo, picked("data/huge.csv"))),
        ("diff-view-file-failed", |app| {
            view(app, failing, Pose { ..on(SubTab::Branch) })
        }),
        ("diff-view-branch", |app| view(app, repo, on(SubTab::Branch))),
        ("diff-view-history", |app| view(app, repo, opened(false))),
        ("diff-view-history-message", |app| view(app, repo, opened(true))),
        ("diff-view-history-shut", |app| view(app, repo, on(SubTab::History))),
        ("diff-view-history-failed", |app| {
            view(app, failing, on(SubTab::History))
        }),
        ("diff-view-history-empty", |app| view(app, clean, on(SubTab::History))),
        ("diff-view-branch-empty", |app| view(app, clean, on(SubTab::Branch))),
        ("diff-view-clean", |app| view(app, clean, on(SubTab::Uncommitted))),
        ("diff-view-no-repo", |app| view(app, no_repo, Pose::default())),
        ("diff-view-many", |app| view(app, many, Pose::default())),
        ("diff-view-many-commits", |app| view(app, many, on(SubTab::History))),
    ]);
}
