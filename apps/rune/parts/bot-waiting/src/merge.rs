//! A row's Merge: lands the pull request, settles its task and tidies the
//! worktree away (`mergeRow` and `mergeVia` in `App.tsx`).

use std::collections::BTreeSet;

use rune::{El, Tx};
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::store::place::server_of;
use ui_base::store::worktree::Disposition;
use ui_base::{Action, App, Value, error_text, json};
use ui_prs::{MergeMethod, MergeVia, PrMark, merge_control, merge_done};

use crate::stalled::{Kind, Stall, Via};
use crate::watch::shown;

/// The merge this machine runs by name for a task whose own is down.
fn down(app: &App, item: &SessionIndexItem, pr: &PrMark) -> Option<MergeVia> {
    let server = server_of(&item.cwd);
    if !app.store.offline.contains_key(server) {
        return None;
    }
    let slug = ui_prs::pr_repo_slug(&pr.url)?;
    let name = app.store.machines.get(server).map_or(server, String::as_str);
    Some(MergeVia::here(server, name, slug))
}

/// Why a ready row offers no Merge. Never for one the bot's server merges.
pub fn block(app: &App, stall: &Stall, pr: &PrMark) -> Option<String> {
    let via = down(app, &stall.task.item, pr).filter(|_| stall.via.is_none())?;
    ui_prs::merge_block(app, &via)
}

/// Keeps asked whether this machine may merge for the rows whose own is down.
pub fn watch(app: &mut App) {
    let chat = app.nav.session.clone().unwrap_or_default();
    let rows = shown(app, &chat);
    let ready = rows
        .iter()
        .filter(|s| s.kind == Kind::Ready && s.via.is_none() && !s.checking);
    let merges: BTreeSet<MergeVia> = ready.filter_map(|s| down(app, &s.task.item, s.pr.as_ref()?)).collect();
    ui_prs::watch_merges_as(app, "bot-waiting", merges);
}

/// What a press lands, as the row was when it was drawn.
#[derive(Clone)]
struct Landing {
    run: String,
    item: SessionIndexItem,
    number: u64,
    via: Option<Via>,
    down: Option<MergeVia>,
    /// At a turn when it was pressed, which settling would stop.
    busy: bool,
}

pub fn control(app: &App, stall: &Stall, pr: &PrMark) -> El {
    // Another pull request on the branch is another merge.
    let run = format!("waiting/{}#{}", stall.id(), pr.number);
    let what = Landing {
        run: run.clone(),
        item: stall.task.item.clone(),
        number: pr.number,
        via: stall.via.clone(),
        down: down(app, &stall.task.item, pr),
        busy: stall.task.busy,
    };
    merge_control(app, &run, pr.squash_on_merge, false, false, move |app, method, _| {
        start(app, what.clone(), method)
    })
}

fn start(app: &mut App, what: Landing, method: MergeMethod) {
    if let Some(via) = what.via.clone() {
        return far(app, what, via, method);
    }
    match what.down.clone() {
        None => land(app, what, method),
        // Its `gh` may be somebody else's since the button was drawn.
        Some(via) => ui_prs::confirm_merge(app, via, move |app, answer, _| match answer {
            Ok(()) => land(app, what, method),
            Err(why) => merge_done(app, &what.run, Err(why)),
        }),
    }
}

/// One this app reaches no machine for: merged by its repo through the bot's
/// server, which settles it on the task's own.
fn far(app: &mut App, what: Landing, via: Via, method: MergeMethod) {
    let args = json!({
        "cwd": ui_prs::slug_key(&via.repo), "number": what.number, "method": method,
        "settle": what.item.session_id,
    });
    app.call_to(Some(&via.server), "merge_pr", args, move |app, reply, tx| {
        if reply.is_ok() {
            app.act(Action::Merged, tx);
            ui_prs::refresh_after_write(app);
        }
        merge_done(app, &what.run, reply.map(drop).map_err(|e| error_text(&e)));
    });
}

fn land(app: &mut App, what: Landing, method: MergeMethod) {
    // From the repo's root: a task's worktree may be gone already.
    let cwd = match &what.down {
        Some(via) => ui_prs::slug_key(&via.slug),
        None => what.item.project_path.clone(),
    };
    ui_prs::merge(app, &cwd, what.number, method, move |app, answer, _| {
        // A machine that is down hears nothing.
        if answer.is_err() || what.busy || what.down.is_some() {
            return merge_done(app, &what.run, answer);
        }
        settle(app, what);
    });
}

fn settle(app: &mut App, what: Landing) {
    let args = json!({ "sessionId": what.item.session_id, "archived": true });
    let at = app.nav.visit;
    app.call("set_session_flags", args, move |app, reply, tx| {
        merge_done(app, &what.run, Ok(()));
        match reply {
            // It names no session any more, so nothing was settled.
            Ok(Value::Null) => {}
            Ok(_) if what.item.worktree_name.is_some() && !what.item.worktree_removed => {
                tidy(app, what.item.session_id);
            }
            Ok(_) => {}
            // `failUnlessLeft`: said only while the reader is still where they pressed.
            Err(e) if at == app.nav.visit => {
                app.act(Action::Notice(error_text(&e)), tx);
            }
            Err(e) => log::warn!("could not settle a merged task: {}", error_text(&e)),
        }
    });
}

/// Deletes a merged task's tree without a word, bar where unsaved work would go
/// with it, or nobody can say.
fn tidy(app: &mut App, session: String) {
    let args = json!({ "sessionId": session });
    app.call("worktree_disposition", args, move |app, reply, tx: &mut Tx| {
        let tree = reply.ok().and_then(|r| serde_json::from_value::<Disposition>(r).ok());
        let tree = tree.unwrap_or(Disposition::UNCHECKED);
        let delete = Action::DeleteWorktree {
            session,
            ask: tree.exists && tree.holds_work(),
            quiet: false,
        };
        app.act(delete, tx);
    });
}

#[cfg(test)]
mod tests {
    use ui_base::store::place::LOCAL;

    use super::*;
    use crate::testing::World;

    #[test]
    fn a_task_at_a_turn_when_pressed_is_not_settled() {
        for busy in [false, true] {
            let mut world = World::new(&[("ship", json!({}), json!({}))]);
            world.answers("merge_pr", Ok(Value::Null));
            world.answers("set_session_flags", Ok(Value::Null));
            world.wait(5);
            let what = Landing {
                run: "run".into(),
                item: world.app.store.session("ship").expect("the task").clone(),
                number: 7,
                via: None,
                down: None,
                busy,
            };
            assert_eq!(server_of(&what.item.cwd), LOCAL);
            land(&mut world.app, what, MergeMethod::Merge);
            assert_eq!(world.sent("merge_pr").len(), 1);
            assert_eq!(world.sent("set_session_flags").len(), usize::from(!busy));
        }
    }
}
