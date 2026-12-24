//! `./snap notices`

use part_notices::{Notices, boat};
use ui_base::rune::{Tx, el};
use ui_base::{Action, App, Notice, NoticeKind, Part, Value, fixture, json, snapshot};

const LONG: &str = "Why does the sidebar jump when a pull request merges while the list is scrolled";
const COST: &str = "2 uncommitted files and 3 commits on no other branch would go with it. The chat stays either way.";
const REFUSED: &str = "fatal: '/home/ada/dray/.claude/worktrees/calm-navy-beacon' contains modified or untracked files, use --force to delete it";

fn main() {
    snapshot::run(&[
        ("stack", |app| {
            raise(app, &[done(), asking(), worktree("Fix the flaky login test", COST)])
        }),
        ("done", |app| raise(app, &[done()])),
        ("asking", |app| raise(app, &[asking()])),
        ("worktree", |app| {
            raise(
                app,
                &[worktree(
                    "Fix the flaky login test",
                    "Nothing unsaved is in it, and the chat stays either way.",
                )],
            )
        }),
        ("worktree-long", |app| raise(app, &[worktree(LONG, COST)])),
        ("worktree-deleted", |app| {
            raise(app, &[worktree("Fix the flaky login test", COST), done()]);
            let gone = json!({ "sessionId": "done" });
            app.answers(&[("remove_session_worktree", gone)]);
            part_notices::delete(app, "done");
        }),
        ("worktree-failed", |app| {
            let card = Notice::new("done", NoticeKind::WorktreeFailed, "Worktree cleanup failed");
            raise(app, &[card.subject("Fix the flaky login test").detail(REFUSED)]);
        }),
        ("pr", |app| {
            raise(app, &[Notice::new("done", NoticeKind::Pr, "Ready to merge")])
        }),
        ("issue-failed", |app| {
            let card = Notice::new("DRA-128", NoticeKind::IssueFailed, "Couldn't update DRA-128");
            raise(
                app,
                &[card.detail("Linear refused: You don't have permission to edit this issue.")],
            );
        }),
        ("draft-saved", |app| {
            raise(app, &[Notice::new("d1", NoticeKind::DraftSaved, "Saved as draft")])
        }),
        ("error", |app| {
            app.use_parts(&[&Notices]);
            fixture::world(app);
            let why = "Could not settle the task: the server is offline.";
            app.act(Action::Notice(why.into()), &mut Tx::default());
            app.stage((400.0, 200.0), |_| el());
        }),
        ("boat", |app| sandboxes(app, &[("boat-dray", "12:09:12")])),
        ("boat-urgent", |app| sandboxes(app, &[("boat-dray", "12:01:35")])),
        ("boat-long", |app| {
            sandboxes(app, &[("a-sandbox-with-a-very-long-name", "12:07:00")])
        }),
        ("boat-refused", |app| {
            sandboxes(app, &[("boat-dray", "12:06:00")]);
            boat::extend(app, "boat-dray");
        }),
        ("boat-offer", |app| {
            app.answers(&[("extend_boat", Value::Null)]);
            sandboxes(app, &[("boat-dray", "12:06:00")]);
            app.answers(&[("extend_boat", Value::Null)]);
            boat::extend(app, "boat-dray");
        }),
        ("boat-rail", |app| {
            sandboxes(app, &[("boat-dray", "12:09:12"), ("boat-web", "12:04:00")]);
            app.prefs.set("ade.sidebarCollapsed", true);
            app.open_menu("boat/rail", ui_base::kit::At::Point(0.0, 0.0));
            app.stage((300.0, 320.0), |app| {
                el().w(48.0)
                    .h_full()
                    .children(boat::rail(app).map(|b| b.pin(Some(4.0), None, None, Some(8.0))))
            });
        }),
    ]);
}

fn done() -> Notice {
    Notice::new("site", NoticeKind::Completed, "Done")
}

fn asking() -> Notice {
    Notice::new("asking", NoticeKind::Asking, "Needs permission")
}

fn worktree(title: &str, detail: &str) -> Notice {
    Notice::new("done", NoticeKind::Worktree, "Delete worktree?")
        .subject(title)
        .detail(detail)
}

fn raise(app: &mut App, notices: &[Notice]) {
    app.use_parts(&[&Notices]);
    fixture::world(app);
    for notice in notices {
        app.act(Action::Raise(notice.clone()), &mut Tx::default());
    }
    app.stage((400.0, 240.0), |_| el());
}

/// Sandboxes about to stop, by name and the time they do.
fn sandboxes(app: &mut App, stopping: &[(&str, &str)]) {
    app.use_parts(&[&Notices]);
    fixture::world(app);
    let server = |(name, at): &(&str, &str)| {
        let boat = json!({ "phase": "running", "stopsAt": format!("2026-01-01T{at}Z"), "warning": true });
        json!({ "id": name, "name": name, "boat": boat })
    };
    let servers = Value::Array(stopping.iter().map(server).collect());
    Notices.event("servers_changed", &servers, app, &mut Tx::default());
    app.stage((240.0, 240.0), |app| el().children(boat::cards(app)));
}
