//! `./snap new-task`

use part_new_task::{Account, Login, NewTask, Server, Size, Sizes, machines};
use ui_base::kit::At;
use ui_base::rune::{El, Side, Tx, col};
use ui_base::{Action, App, Part, Place, Value, fixture, json, snapshot, type_};

/// Stands where the composer does, which is another part: only its toolbar row.
struct Box_;

impl Part for Box_ {
    fn id(&self) -> &'static str {
        "box"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let Place::Composer(None) = place else { return None };
        let look = app.look();
        let prompt = ui_base::rune::text("Describe a task…")
            .font(type_::PROMPT)
            .color(look.c.muted_foreground);
        let card = col()
            .w_full()
            .max_w(ui_base::shell::COLUMN)
            .padding(8.0)
            .gap(24.0)
            .radius(ui_base::radius::XL)
            .border(1.0, look.c.border)
            .fill(look.c.composer)
            .child(prompt)
            .children(app.draw_all(Place::ComposerTools(None)));
        Some(ui_base::rune::row().w_full().justify_center().px(16.0).child(card))
    }
}

const REMOTE: &str = "github.com/ada/dray";
const LONG: &str = "/home/ada/a-project-with-quite-a-long-folder-name";

fn list(dirty: u32, more: &[&str]) -> Value {
    let mut branches = vec!["main", "feature/login", "worktree-calm-owl"];
    branches.extend(more);
    json!({
        "current": "main", "branches": branches, "dirty": dirty, "defaultBase": "origin/main",
        "remoteBranches": ["main", "release/2.0", "fix-login"],
    })
}

const MANY: &[&str] = &[
    "fix/sidebar-jumps",
    "feat/rune-new-task-page-with-every-picker-and-the-drafts-that-go-with-it",
    "chore/bump",
    "spike/gpui",
    "docs/readme",
    "worktree-bold-fox",
];

fn project(path: &str, remote: Option<&str>, last: &str) -> Value {
    let name = path.rsplit('/').next();
    json!({ "path": path, "name": name, "space": null, "remote": remote, "lastSelected": last })
}

/// The world, connected, with `projects` attached and `branches` read.
fn begin(app: &mut App, projects: Value, branches: Value) {
    app.use_parts(&[&NewTask, &Box_]);
    fixture::world(app);
    app.answers(&[
        ("list_projects", projects),
        ("list_branches", branches),
        ("list_drafts", json!([])),
        ("set_last_selected_project", Value::Null),
        ("sandbox_accounts", json!([])),
        ("sandbox_plugins", json!([])),
    ]);
    NewTask.connected(app);
    app.stage((860.0, 480.0), |app| {
        col()
            .w_full()
            .h_full()
            .fill(app.look().sheet())
            .children(app.draw(Place::Page(ui_base::Page::NewTask)))
    });
}

fn two() -> Value {
    json!([
        project(fixture::DRAY, Some(REMOTE), "2026-01-01T11:00:00Z"),
        project(fixture::SITE, None, "2026-01-01T10:00:00Z"),
    ])
}

fn act(app: &mut App, action: Action) {
    app.act(action, &mut Tx::default());
}

fn open(app: &mut App, id: &str) {
    app.open_menu(id, At::Key(id.into(), Side::Bottom));
}

fn worktree(app: &mut App) {
    app.prefs.set("ade.composerPrefs", json!({ "useWorktree": true }));
    act(app, Action::Go(ui_base::Page::NewTask));
}

/// Two servers, one of them down, and a project on this machine and one of them.
fn servers(app: &mut App) {
    let there = |server: &str| project(&format!("dray://{server}/srv/dray"), Some(REMOTE), "");
    begin(
        app,
        json!([
            project(fixture::DRAY, Some(REMOTE), "2026-01-01T11:00:00Z"),
            there("devbox"),
            there("rack"),
            project("dray://rack/srv/infra", None, ""),
        ]),
        list(0, &[]),
    );
    let server = |id: &str, connected| Server {
        id: id.into(),
        name: id.into(),
        connected,
        ..Server::default()
    };
    machines(app).servers = vec![server("devbox", true), server("rack", false), server("mini", true)];
}

fn sandboxes(app: &mut App) {
    servers(app);
    let account = |provider: &str| Account {
        id: provider.into(),
        provider: provider.into(),
        account: Login {
            connected: true,
            ..Login::default()
        },
    };
    let size = |id: &str, vcpu, memory_gb| Size {
        id: id.into(),
        name: format!("{vcpu} vCPU · {memory_gb} GB"),
        vcpu,
        memory_gb,
    };
    let m = machines(app);
    m.accounts = ["boat", "instabox", "agent37", "e2b", "cubicle"].map(account).into();
    m.plugins.insert("cubicle".into(), "Cubicle".into());
    m.sizes.insert(
        "boat".into(),
        Sizes {
            sizes: vec![size("small", 2, 4), size("large", 4, 8), size("xlarge", 8, 16)],
            picked: "large".into(),
        },
    );
}

fn on_boat(app: &mut App) {
    app.prefs.set("dray.boatPicks", json!([REMOTE]));
    act(app, Action::Picked);
}

fn main() {
    snapshot::run(&[
        ("default", |app| begin(app, two(), list(0, &[]))),
        ("worktree", |app| {
            begin(app, two(), list(0, &[]));
            worktree(app);
        }),
        ("empty", |app| begin(app, json!([]), Value::Null)),
        ("no-project", |app| {
            begin(app, two(), list(0, &[]));
            act(app, Action::PickProject(Some("/:no-project".into())));
        }),
        ("long-names", |app| {
            let mut all = list(0, MANY);
            all["current"] = MANY[1].into();
            begin(app, json!([project(LONG, None, "2026-01-01T11:00:00Z")]), all);
        }),
        ("detached", |app| {
            let mut all = list(0, &[]);
            all["current"] = Value::Null;
            begin(app, two(), all);
        }),
        ("projects", |app| {
            servers(app);
            open(app, "new-task/project");
        }),
        ("projects-long", |app| {
            begin(
                app,
                json!([project(LONG, None, ""), project(fixture::SITE, None, "2026")]),
                list(0, &[]),
            );
            open(app, "new-task/project");
        }),
        ("branches", |app| {
            begin(app, two(), list(3, &[]));
            open(app, "new-task/branch");
        }),
        ("branches-many", |app| {
            let names: Vec<String> = (0..60).map(|n| format!("{}-{n}", MANY[1])).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            begin(app, two(), list(0, &names));
            open(app, "new-task/branch");
        }),
        ("bases", |app| {
            begin(app, two(), list(0, &[]));
            worktree(app);
            open(app, "new-task/base");
        }),
        ("bases-many", |app| {
            begin(app, two(), list(0, MANY));
            worktree(app);
            open(app, "new-task/base");
        }),
        ("machines", |app| {
            servers(app);
            open(app, "new-task/machine");
        }),
        ("one-server", |app| {
            begin(app, json!([project("dray://devbox/srv/site", None, "")]), list(0, &[]));
            machines(app).servers = vec![Server {
                id: "devbox".into(),
                name: "devbox".into(),
                connected: true,
                ..Server::default()
            }];
        }),
        ("checkouts", |app| {
            let all = json!([
                project(fixture::DRAY, Some(REMOTE), "2026-01-01T11:00:00Z"),
                project("/srv/copies/dray", Some(REMOTE), "2026-01-01T10:00:00Z"),
                project("dray://devbox/srv/dray", Some(REMOTE), ""),
            ]);
            begin(app, all, list(0, &[]));
            machines(app).servers = vec![Server {
                id: "devbox".into(),
                name: "devbox".into(),
                connected: true,
                ..Server::default()
            }];
            open(app, "new-task/machine");
        }),
        ("not-here-yet", |app| {
            servers(app);
            act(app, Action::PickProject(Some(format!("dray://mini/:attach/{REMOTE}"))));
        }),
        ("sandboxes", |app| {
            sandboxes(app);
            open(app, "new-task/machine");
        }),
        ("sandbox-sizes", |app| {
            sandboxes(app);
            on_boat(app);
            open(app, "new-task/machine");
            app.menu.as_mut().expect("just opened").sub = Some("Boat".into());
        }),
        ("sandbox", |app| {
            sandboxes(app);
            on_boat(app);
        }),
    ]);
}
