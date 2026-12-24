//! `./snap attach-project`

use part_attach_project::attach::{self, Refused};
use part_attach_project::gh::Missing;
use part_attach_project::servers::{Remote, Remotes};
use rune::{Side, TextEdit, Tx, col, el, row};
use ui_base::kit::{Button, Size, Variant};
use ui_base::{Action, App, Value, fixture, json, snapshot};

const SIZE: (f32, f32) = (1200.0, 800.0);

fn repos() -> Value {
    serde_json::from_str(include_str!("../fixtures/repos.json")).unwrap()
}

fn world(app: &mut App) {
    app.use_parts(&[&part_attach_project::AttachProject]);
    fixture::world(app);
    app.answers(&[
        ("github_repos", repos()),
        ("checkout_branch", json!({})),
        (
            "worktree_disposition",
            json!({ "exists": true, "changedFiles": 2, "unpushedCommits": 3, "lockedBy": null }),
        ),
    ]);
    // What an app under a dialog looks like: something to be dimmed.
    app.stage(SIZE, |app| el().w_full().h_full().fill(app.look().sheet()));
}

fn act(app: &mut App, action: Action) {
    app.act(action, &mut Tx::default());
}

fn list(app: &mut App) {
    world(app);
    act(app, Action::AttachProject(None));
}

fn remote(app: &mut App) {
    world(app);
    let one = |id: &str, name: &str, kind: &str| Remote {
        id: id.into(),
        name: name.into(),
        kind: kind.into(),
    };
    app.part_mut::<Remotes>().0 = vec![one("vps", "Hetzner", "server"), one("mini", "Mac mini", "mac")];
    act(app, Action::AttachProject(Some("vps".into())));
}

fn worktree(app: &mut App, files: u32, commits: u32) {
    world(app);
    let disposition = json!({ "exists": true, "changedFiles": files, "unpushedCommits": commits, "unchecked": false, "lockedBy": null });
    app.answers(&[("worktree_disposition", disposition)]);
    app.store.sessions[1].worktree_name = Some("calm-navy-beacon".into());
    let session = app.store.sessions[1].session_id.clone();
    act(
        app,
        Action::DeleteWorktree {
            session,
            ask: true,
            quiet: false,
        },
    );
}

fn switch(app: &mut App, branch: &str, dirty: u32) {
    world(app);
    app.stage((480.0, 460.0), |app| {
        let picker = Button::new("branch")
            .label("main")
            .variant(Variant::Ghost)
            .size(Size::Sm)
            .muted()
            .build(app.look());
        col()
            .w_full()
            .h_full()
            .padding(24.0)
            .fill(app.look().sheet())
            .child(ui_base::kit::grow())
            .child(row().child(picker))
    });
    let action = Action::AskSwitch {
        branch: branch.into(),
        dirty,
        over: "branch".into(),
    };
    act(app, action);
}

fn main() {
    snapshot::run(&[
        ("list", list),
        ("picked", |app| {
            list(app);
            attach::pick(app, "ada/engine");
        }),
        ("search", |app| {
            list(app);
            attach::edit(app).query = TextEdit::new("loom");
            attach::pick(app, "lovelace-labs/looms");
        }),
        ("no-match", |app| {
            list(app);
            attach::edit(app).query = TextEdit::new("zzz");
        }),
        ("none", |app| {
            list(app);
            attach::edit(app).repos = Some(Vec::new());
        }),
        ("loading", |app| {
            list(app);
            let a = attach::edit(app);
            a.repos = None;
            a.loading = true;
        }),
        ("failed-read", |app| {
            list(app);
            let why = "HTTP 502: Bad Gateway (https://api.github.com/user/repos?per_page=100)";
            attach::edit(app).refused = Some(Refused::Said(why.into()));
        }),
        ("cloning", |app| {
            list(app);
            attach::pick(app, "babbage/difference");
            attach::edit(app).cloning = Some("babbage/difference".into());
            let line = json!({ "slug": "babbage/difference", "line": "Receiving objects:  42% (1204/2866), 3.1 MiB | 1.4 MiB/s" });
            attach::progress(app, &line);
        }),
        ("path", |app| {
            list(app);
            attach::edit(app).typing = true;
        }),
        ("path-failed", |app| {
            list(app);
            let a = attach::edit(app);
            a.typing = true;
            a.path = TextEdit::new("~/code/nothing");
            a.failure = Some("could not resolve /home/ada/code/nothing\nNo such file or directory (os error 2)".into());
        }),
        ("gh-missing", |app| {
            list(app);
            let a = attach::edit(app);
            a.refused = Some(Refused::Gh(Missing::NoCli));
            a.gh.still_missing = true;
        }),
        ("gh-logged-out", |app| {
            list(app);
            attach::edit(app).refused = Some(Refused::Gh(Missing::LoggedOut));
        }),
        ("remote", remote),
        ("remote-menu", |app| {
            remote(app);
            let id = "attach-project/server";
            app.open_menu(id, ui_base::kit::At::Key(id.into(), Side::Bottom));
        }),
        ("remote-path", |app| {
            remote(app);
            attach::edit(app).typing = true;
        }),
        ("remote-gh-missing", |app| {
            remote(app);
            attach::edit(app).refused = Some(Refused::Gh(Missing::NoCli));
        }),
        ("switch", |app| switch(app, "fix/login-race", 3)),
        ("switch-long", |app| {
            switch(app, "worktree-calm-navy-beacon-with-a-name-that-runs-on-and-on", 1)
        }),
        ("worktree-cost", |app| worktree(app, 2, 3)),
        ("worktree-clean", |app| worktree(app, 0, 0)),
    ]);
}
