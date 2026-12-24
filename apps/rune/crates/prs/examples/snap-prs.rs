//! `./snap prs`

use ui_base::rune::{El, Tx, col, row, text};
use ui_base::{App, json, snapshot, type_};
use ui_prs::*;

fn pr(status: &str) -> PullRequest {
    serde_json::from_value(json!({
        "number": 7, "title": "Keep the reader's place", "url": "https://github.com/acme/app/pull/7",
        "state": "OPEN", "isDraft": false, "author": "ada", "baseRefName": "main", "headRefName": "x",
        "headRefExists": true, "isCrossRepository": false, "mergeable": "MERGEABLE",
        "mergeStateStatus": status, "reviewDecision": null, "checks": [], "comments": [],
        "additions": 12, "deletions": 3, "changedFiles": 2, "updatedAt": "2026-01-01T00:00:00Z",
    }))
    .expect("a pull request")
}

fn line(name: &str, app: &App, e: El) -> El {
    let label = text(name).font(type_::UI).color(app.look().c.muted_foreground);
    row()
        .key(format!("line {name}"))
        .h(28.0)
        .items_center()
        .justify_between()
        .child(label)
        .child(e)
}

fn sheet(app: &App) -> El {
    col()
        .w_full()
        .h_full()
        .padding(16.0)
        .gap(12.0)
        .fill(app.look().c.background)
}

fn go(_: &mut App, _: MergeMethod, _: &mut Tx) {}

/// Every way the button stands. Each scene presses what it needs with a script.
fn buttons(app: &App) -> El {
    let merging = PrActing {
        number: 7,
        action: PrAction::Merge(MergeMethod::Squash),
    };
    let other = PrActing { number: 8, ..merging };
    let panel = |key, status, acting| merge_button(app, key, &pr(status), acting, go);
    let control = |key, named| merge_control(app, key, None, named, named, go);
    sheet(app)
        .child(line("Panel, ready", app, panel("ready", "CLEAN", None)))
        .child(line("Panel, not ready", app, panel("blocked", "BLOCKED", None)))
        .child(line("Panel, merging", app, panel("merging", "CLEAN", Some(merging))))
        .child(line(
            "Panel, another merging",
            app,
            panel("other", "CLEAN", Some(other)),
        ))
        .child(line("Row", app, control("row", false)))
        .child(line("Row, failed", app, control("failed", false)))
        .child(line("Card", app, control("card", true)))
        .child(line("Card, failed", app, control("card-failed", true)))
}

fn words(app: &App) -> El {
    let look = app.look();
    let status = [
        PrStatus::Ready,
        PrStatus::NeedsReview,
        PrStatus::ChecksRunning,
        PrStatus::Conflict,
        PrStatus::Draft,
    ];
    let said = |s: PrStatus| text(s.label()).font(type_::UI).color(tone_ink(look, s.tone()));
    let sums = [
        ("Both", 128, 42),
        ("Added", 12, 0),
        ("Removed", 0, 3),
        ("Neither", 0, 0),
    ];
    sheet(app)
        .children(sums.map(|(name, added, removed)| line(name, app, counts(look, added, removed))))
        .children(status.map(|s| line(&format!("{s:?}"), app, said(s))))
}

fn main() {
    snapshot::run(&[
        ("buttons", |app| {
            for key in ["failed", "card-failed"] {
                merge_done(app, key, Err("GraphQL: Base branch was modified".into()));
            }
            app.stage((440.0, 400.0), buttons);
        }),
        ("words", |app| app.stage((300.0, 390.0), words)),
    ]);
}
