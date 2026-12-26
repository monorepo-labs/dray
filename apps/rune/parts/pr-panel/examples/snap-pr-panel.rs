//! `./snap pr-panel`
//!
//! The confirms, the menu, an open comment and a row unfolded are a press
//! away: `./snap pr-panel ready --script parts/pr-panel/fixtures/<press>.json`.

use std::collections::HashSet;
use std::sync::LazyLock;

use ui_base::{Action, App, Page, PanelTab, Part, Place, PullBody, Reply, fixture, json, snapshot, snapshot::WAITING};

static DATA: LazyLock<serde_json::Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("../fixtures/prs.json")).expect("the fixture is JSON"));

const PARTS: &[&dyn Part] = &[&ui_prs::PrData, &part_pr_panel::PrPanel, &Ticker];
/// Holds the ticks, as the pull requests page does.
struct Ticker;

#[derive(Default)]
struct Ticks(HashSet<String>);

impl Part for Ticker {
    fn id(&self) -> &'static str {
        "ticks"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut rune::Tx) -> bool {
        let Action::PickComments(keys) = action else {
            return false;
        };
        app.part_mut::<Ticks>().0 = keys.iter().cloned().collect();
        true
    }
}

const SIZE: (f32, f32) = (512.0, 822.0);

/// The panel beside a chat whose branch answers `prs`.
fn beside(app: &mut App, prs: Reply, branch: Option<&str>) {
    app.use_parts(PARTS);
    fixture::world(app);
    app.nav.session = Some("working".into());
    app.nav.page = Page::Task;
    app.replies(&[
        ("prs_for_branch", prs),
        ("work_status", Ok(json!({ "branch": branch }))),
        ("recheck_gh", Ok(json!(false))),
        ("recheck_glab", Ok(json!(false))),
        ("merge_pr", WAITING),
        ("reopen_pr", WAITING),
        ("mark_pr_ready", WAITING),
        ("delete_branch", WAITING),
    ]);
    app.stage(SIZE, |app| {
        let e = app.draw(Place::Panel(PanelTab::Pull, "working"));
        framed(app, e)
    });
}

/// On the sheet, as the right panel draws it.
fn framed(app: &App, e: Option<rune::El>) -> rune::El {
    rune::col().w_full().h_full().fill(app.look().sheet()).children(e)
}

fn of(app: &mut App, name: &str) {
    beside(app, Ok(DATA["prs"][name].clone()), Some("settings-wire"));
}

fn refused(app: &mut App, error: serde_json::Value) {
    beside(app, Err(error), Some("settings-wire"));
}

/// The pull requests page's pane, over request `name`.
fn page(app: &mut App, name: &str, detail: Reply) {
    of(app, name);
    app.nav.page = Page::Pulls;
    app.replies(&[("prs_for_branch", Ok(DATA["prs"][name].clone())), ("pr_detail", detail)]);
    app.stage((512.0, 822.0), |app| {
        let none = Ticks::default();
        let pull = PullBody {
            cwd: fixture::DRAY,
            branch: "settings-wire",
            number: 412,
            url: "https://github.com/ada/dray/pull/412",
            updated_at: "",
            picked: &app.part::<Ticks>().unwrap_or(&none).0,
            unresolved: &["PRRC_1".into()],
        };
        let e = app.draw(Place::PullBody(&pull));
        framed(app, e)
    });
}

fn main() {
    snapshot::run(&[
        ("ready", |app| of(app, "ready")),
        ("conflict", |app| of(app, "conflict")),
        ("checks-running", |app| of(app, "checks-running")),
        ("blocked", |app| of(app, "blocked")),
        ("behind", |app| of(app, "behind")),
        ("draft", |app| of(app, "draft")),
        ("closed", |app| of(app, "closed")),
        ("merged-delete-branch", |app| of(app, "merged-delete-branch")),
        ("gitlab", |app| of(app, "gitlab")),
        ("several", |app| of(app, "several")),
        ("long", |app| of(app, "long")),
        ("hundreds", |app| of(app, "hundreds")),
        ("none", |app| beside(app, Ok(json!([])), Some("settings-wire"))),
        ("loading", |app| beside(app, WAITING, Some("settings-wire"))),
        ("no-branch", |app| beside(app, Ok(json!([])), None)),
        ("no-remote", |app| refused(app, json!({ "kind": "no_remote" }))),
        ("offline", |app| {
            refused(app, json!({ "kind": "other", "detail": "Could not reach github.com." }));
        }),
        ("no-gh", |app| refused(app, json!({ "kind": "no_cli" }))),
        ("gh-logged-out", |app| {
            refused(app, json!({ "kind": "not_authenticated" }))
        }),
        ("no-glab", |app| refused(app, json!({ "kind": "no_glab" }))),
        ("glab-logged-out", |app| {
            refused(
                app,
                json!({ "kind": "glab_not_authenticated", "detail": "git.example.com" }),
            );
        }),
        ("page", |app| page(app, "ready", Ok(DATA["detail"].clone()))),
        ("page-reading", |app| page(app, "ready", WAITING)),
        ("page-failed", |app| {
            page(app, "ready", Err(json!({ "kind": "other", "detail": "" })));
        }),
    ]);
}
