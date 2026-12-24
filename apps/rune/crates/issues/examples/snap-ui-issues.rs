//! `./snap ui-issues`: the marks, the chips and the two menus, on a plain stage.

use dray_core::issues::{IssueLabel, IssuePriority, IssueState, IssueStateKind, IssueTracker};
use rune::{El, col, row, text};
use ui_base::kit::At;
use ui_base::theme::type_;
use ui_base::{App, json, snapshot};
use ui_issues::{IssueName, PRIORITIES, label_chip, label_dot, priority_icon, priority_menu, state_icon, status_menu};

const KINDS: [IssueStateKind; 7] = [
    IssueStateKind::Triage,
    IssueStateKind::Backlog,
    IssueStateKind::Unstarted,
    IssueStateKind::Started,
    IssueStateKind::Completed,
    IssueStateKind::Canceled,
    IssueStateKind::Other,
];

/// Pale, dark, mid, and none given.
const LABELS: [(&str, &str); 7] = [
    ("bug", "#d73a4a"),
    ("wontfix", "#ffffff"),
    ("no-review", "#ededed"),
    ("good first issue", "#7057ff"),
    ("dark", "#0b1020"),
    ("yellow", "#fbca04"),
    ("plain", ""),
];

fn name() -> IssueName {
    IssueName {
        tracker: IssueTracker::Linear,
        id: "i".into(),
        identifier: "DRA-1".into(),
    }
}

fn state(name: &str, kind: IssueStateKind, color: &str) -> IssueState {
    IssueState {
        id: name.into(),
        name: name.into(),
        kind,
        color: color.into(),
    }
}

/// A team's ten, so the last has no number.
fn states() -> Vec<IssueState> {
    vec![
        state("Triage", IssueStateKind::Triage, "#fc7840"),
        state("Backlog", IssueStateKind::Backlog, "#bec2c8"),
        state("Todo", IssueStateKind::Unstarted, "#e2e2e2"),
        state("In Progress", IssueStateKind::Started, "#f2c94c"),
        state("In Review", IssueStateKind::Started, "#0f783c"),
        state("Waiting on a customer to answer", IssueStateKind::Started, "#26b5ce"),
        state("Done", IssueStateKind::Completed, "#5e6ad2"),
        state("Canceled", IssueStateKind::Canceled, "#95a2b3"),
        state("Duplicate", IssueStateKind::Canceled, "#95a2b3"),
        state("Archived", IssueStateKind::Other, "#bec2c8"),
    ]
}

/// More than the window has room for.
fn many() -> Vec<IssueState> {
    let one = |n: usize| state(&format!("Step {n}"), IssueStateKind::Started, "#26b5ce");
    (1..=40).map(one).collect()
}

fn line(gap: f32) -> El {
    row().h(20.0).gap(gap).items_center()
}

fn marks(app: &App) -> El {
    let look = app.look();
    let label = |&(name, color): &(&str, &str)| IssueLabel {
        name: name.into(),
        color: color.into(),
    };
    let labels: Vec<_> = LABELS.iter().map(label).collect();
    let (xs, ui) = (type_::XS, type_::UI);
    let rest = look.c.muted_foreground;
    col()
        .padding(16.0)
        .gap(12.0)
        .child(line(12.0).children(KINDS.map(|k| state_icon(look, k, None, None))))
        .child(
            line(12.0).children(
                states()
                    .iter()
                    .map(|s| state_icon(look, s.kind, Some(&s.color), Some(&s.name))),
            ),
        )
        .child(line(12.0).children(PRIORITIES.map(|p| priority_icon(look, p))))
        .child(line(12.0).children(labels.iter().map(|l| label_dot(look, l))))
        .child(line(6.0).children(labels.iter().map(|l| label_chip(look, l, xs, rest))))
        .child(line(6.0).children(labels.iter().map(|l| label_chip(look, l, ui, rest))))
}

fn menus(app: &App) -> El {
    let look = app.look();
    let started = &states()[3];
    let line = row()
        .h(52.0)
        .padding(16.0)
        .gap(8.0)
        .items_center()
        .child(priority_menu(app, "row", &name(), IssuePriority::High))
        .child(status_menu(app, "row", &name(), started, &states()))
        .child(status_menu(app, "bare", &name(), started, &[]))
        .child(text("An issue").font(type_::UI).color(look.c.foreground));
    col().child(line)
}

/// The page's own list, over a server that answers, with rows that can be pressed.
fn live(app: &mut App) {
    let issue = |n: usize, title: &str, state: &IssueState| {
        json!({
            "tracker": "linear", "id": format!("i{n}"), "identifier": format!("DRA-{n}"), "title": title,
            "url": "", "state": state, "priority": "medium", "assignee": null, "labels": [], "team": "t",
            "project": null, "updatedAt": "",
        })
    };
    let states = states();
    let account = json!({ "tracker": "linear", "userId": "u", "userName": "Maya", "orgName": "Acme" });
    let rows = [
        issue(1, "Crash on launch", &states[2]),
        issue(2, "Slow search", &states[3]),
    ];
    let mut landed = issue(1, "Crash on launch", &states[4]);
    landed["description"] = json!(null);
    landed["comments"] = json!([]);
    landed["states"] = json!(states);
    app.answers(&[
        (
            "get_integrations",
            json!({ "linear": account, "on": [], "off": [], "plugins": [] }),
        ),
        (
            "list_issues_page",
            json!({ "issues": rows, "next": null, "missing": [] }),
        ),
        (
            "list_issue_filters",
            json!({ "teams": [], "projects": [], "labels": [], "issueTypes": [], "teamStates": { "t": states } }),
        ),
        ("update_issue", landed),
    ]);
    ui_issues::read_trackers(app);
    ui_issues::show_page(app, true);
    // Hidden, so the canned list isn't read again over a pick.
    ui_issues::show_page(app, false);
    app.stage((300.0, 420.0), |app| {
        let look = app.look();
        let Some(page) = ui_issues::data(app).page() else {
            return col();
        };
        let opened = app.part::<Opened>().map_or(0, |o| o.0);
        let rows = page.list().issues().iter().map(|issue| {
            let key = format!("row/{}", issue.identifier);
            let states = page
                .filters()
                .map(|f| f.states(issue.team.as_deref()))
                .unwrap_or_default();
            row()
                .key(key.clone())
                .h(40.0)
                .px(16.0)
                .gap(8.0)
                .items_center()
                .on_press(|app: &mut App, _: &mut rune::Tx| app.part_mut::<Opened>().0 += 1)
                .child(priority_menu(app, &key, &(&**issue).into(), issue.priority))
                .child(status_menu(app, &key, &(&**issue).into(), &issue.state, states))
                .child(text(&issue.title).font(type_::UI).color(look.c.foreground))
        });
        let said = text(format!("rows opened: {opened}")).font(type_::XS);
        col().child(row().px(16.0).h(24.0).child(said)).children(rows)
    });
}

#[derive(Default)]
struct Opened(u32);

fn main() {
    snapshot::run(&[
        ("live", live),
        ("marks", |app| app.stage((520.0, 224.0), marks)),
        ("closed", |app| app.stage((260.0, 52.0), menus)),
        ("status-menu", |app| {
            app.stage((260.0, 360.0), menus);
            app.open_menu("row/status", At::Point(0.0, 0.0));
        }),
        ("long-menu", |app| {
            app.stage((260.0, 800.0), |app| {
                let line = row().h(52.0).padding(16.0);
                col().child(line.child(status_menu(app, "row", &name(), &many()[1], &many())))
            });
            app.open_menu("row/status", At::Point(0.0, 0.0));
        }),
        ("priority-menu", |app| {
            app.stage((260.0, 360.0), menus);
            app.open_menu("row/priority", At::Point(0.0, 0.0));
        }),
    ]);
}
