//! What a card's buttons do: merge its pull request and tidy the task away, or
//! ask the task to mend a conflict. The green button itself is [`ui_prs`]'s.

use rune::{El, TextStyle, Tx, row, text};
use ui_base::dray_core::store::{SessionIndexItem, SessionStatus};
use ui_base::kit::{Button, Size, Variant};
use ui_base::to_task::fix_conflicts_prompt;
use ui_base::{Action, App, Value, error_text, json, type_};
use ui_prs::{MergeMethod, PrMark, merge_control, merge_done, session_branch};

use crate::card::Card;
use crate::{State, state, visit};

/// Fix conflicts, from asked to answered.
pub enum Fix {
    Sending,
    Sent,
    Failed(String),
}

/// What the green button of the card posted by event `id` goes by.
pub fn key(id: &str) -> String {
    format!("merge/{id}")
}

/// `named` spells the method out on the button, where there is room for it.
/// `settle` is a bot's chat, whose landed task is settled and its worktree
/// deleted.
pub fn merge(app: &App, card: &Card, pr: &PrMark, named: bool, settle: bool) -> El {
    let of = card.clone();
    merge_control(
        app,
        &key(&card.id),
        pr.squash_on_merge,
        true,
        named,
        move |app, method, tx| start(app, of.clone(), method, settle, tx),
    )
}

/// A card's conflict, handed over.
pub struct Asked {
    pub card: Card,
    pub how: Fix,
}

/// The task a card names: the list's, else the server's, since the settled side
/// may not be loaded.
fn find_task(
    app: &mut App,
    id: &str,
    tx: &mut Tx,
    land: impl FnOnce(&mut App, Result<Option<SessionIndexItem>, String>, &mut Tx) + Send + 'static,
) {
    if let Some(task) = app.store.session(id).cloned() {
        return land(app, Ok(Some(task)), tx);
    }
    app.call(
        "session_index_item",
        json!({ "sessionId": id }),
        move |app, reply, tx| {
            let task = reply
                .map_err(|e| error_text(&e))
                .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()));
            land(app, task, tx);
        },
    );
}

fn start(app: &mut App, card: Card, method: MergeMethod, settle: bool, tx: &mut Tx) {
    if !settle {
        return merge_pr(app, card, method, None);
    }
    find_task(app, &card.task.clone(), tx, move |app, task, _| {
        let landed = task.ok().flatten().filter(|task| lands(app, task, &card));
        merge_pr(app, card, method, landed);
    });
}

/// Whether merging `card` ends `task`. One moved off the card's branch holds
/// work this merge doesn't land, and settling one mid-turn would kill it.
fn lands(app: &App, task: &SessionIndexItem, card: &Card) -> bool {
    !task.archived
        && session_branch(task, None).as_ref() == Some(&card.branch)
        && app.store.status(task) != SessionStatus::InProgress
}

fn merge_pr(app: &mut App, card: Card, method: MergeMethod, task: Option<SessionIndexItem>) {
    // From the repo root: the task's worktree may already be gone.
    let repo = card.repo.clone();
    ui_prs::merge(app, &repo, card.number, method, move |app, merged, _| {
        let landed = merged.is_ok();
        merge_done(app, &key(&card.id), merged);
        if let Some(task) = task.filter(|_| landed) {
            tidy(app, task);
        }
    });
}

/// Settles a landed task, then deletes its worktree. Whatever the tree still
/// holds is left over, so nothing asks.
fn tidy(app: &mut App, task: SessionIndexItem) {
    let id = task.session_id.clone();
    let args = json!({ "sessionId": id, "archived": true });
    let at = (app.nav.page, app.nav.session.clone());
    app.call("set_session_flags", args, move |app, reply, tx| match reply {
        // No such session: a write that did not happen.
        Ok(Value::Null) => {}
        Ok(_) if task.worktree_name.is_some() && !task.worktree_removed => remove_worktree(app, task),
        Ok(_) => {}
        // `failUnlessLeft`: said only while the reader is still where they pressed.
        Err(e) if at == (app.nav.page, app.nav.session.clone()) => app.act(Action::Notice(error_text(&e)), tx),
        Err(e) => log::warn!("could not settle {id}: {}", error_text(&e)),
    });
}

fn remove_worktree(app: &mut App, task: SessionIndexItem) {
    let args = json!({ "sessionId": task.session_id });
    app.call("remove_session_worktree", args, move |app, reply, tx| match reply {
        // The server tells nobody else where the task went.
        Ok(moved) => app.chats(|store| store.event("session_changed", &moved)),
        Err(e) => {
            let why = format!("Worktree cleanup failed: {}. {}", task.title, error_text(&e));
            app.act(Action::Notice(why), tx);
        }
    });
}

/// Hands the conflict to the task's own agent, which holds the branch.
pub fn fix_conflicts(app: &App, card: &Card, compact: bool) -> El {
    let fix = state(app)
        .fixes
        .get(&(visit(app, &card.id), compact))
        .map(|asked| &asked.how);
    let said = match fix {
        Some(Fix::Sent) => "Asked the task",
        Some(Fix::Sending) => "Sending…",
        Some(Fix::Failed(_)) | None => "Fix conflicts",
    };
    let of = card.clone();
    let button = Button::new(format!("fix/{}", card.id))
        .label(said)
        .variant(Variant::Outline)
        .size(Size::Xs)
        .disabled(matches!(fix, Some(Fix::Sent | Fix::Sending)));
    // On the one line it takes the ink of the words around it.
    let button = if compact { button.muted() } else { button };
    let button = button
        .build(app.look())
        .on_press(move |app: &mut App, tx: &mut Tx| ask(app, of.clone(), compact, tx));
    let failed = match fix {
        Some(Fix::Failed(why)) => Some(
            text("Failed")
                .key(format!("fix/{}/failed", card.id))
                .font(TextStyle {
                    line_height: type_::UI.line_height,
                    ..type_::XS
                })
                .color(app.look().c.destructive)
                .help(why.clone()),
        ),
        _ => None,
    };
    row()
        .key(format!("fix/{}/control", card.id))
        .gap(6.0)
        .items_center()
        .children(failed)
        .child(button)
}

fn ask(app: &mut App, card: Card, compact: bool, tx: &mut Tx) {
    let of = (visit(app, &card.id), compact);
    let asked = Asked {
        card: card.clone(),
        how: Fix::Sending,
    };
    app.part_mut::<State>().fixes.insert(of.clone(), asked);
    let done = move |app: &mut App, reply: Result<(), String>| {
        // Gone with the button, once the conflict is.
        if let Some(asked) = app.part_mut::<State>().fixes.get_mut(&of) {
            asked.how = reply.map_or_else(Fix::Failed, |()| Fix::Sent);
        }
    };
    find_task(app, &card.task, tx, move |app, task, tx| match task {
        Ok(Some(task)) => {
            let prompt = fix_conflicts_prompt(card.number);
            app.send_to_task(&task, prompt, tx, move |app, reply, _| done(app, reply));
        }
        Ok(None) => done(app, Err("Error: This task is gone.".into())),
        Err(e) => done(app, Err(e)),
    });
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use ui_base::store::fixture::session_json;
    use ui_prs::PrData;

    use super::*;

    type Calls = Arc<Mutex<Vec<(String, Value)>>>;

    fn card() -> Card {
        Card {
            id: "e0".into(),
            task: "task".into(),
            title: "Fix".into(),
            repo: "/repo".into(),
            branch: "b".into(),
            number: 7,
            url: "u".into(),
        }
    }

    /// One task on `task`'s fields, and every call made about it.
    fn app(task: Value, refuses: &'static str) -> (App, Calls) {
        let mut app = App::with_parts(&[&PrData, &crate::BotCards]);
        let calls = Calls::default();
        let log = calls.clone();
        let cmds = [
            "merge_pr",
            "set_session_flags",
            "remove_session_worktree",
            "send_msg",
            "session_index_item",
        ];
        app.answer_with(&cmds, move |cmd, args| {
            log.lock().unwrap().push((cmd.into(), args.clone()));
            let gone = cmd == "remove_session_worktree";
            match cmd {
                _ if cmd == refuses => Err(json!("No.")),
                "set_session_flags" | "remove_session_worktree" => {
                    let more = json!({ "archived": true, "worktreeRemoved": gone });
                    Ok(session_json("task", "Fix", "2026-01-01T00:00:00Z", more))
                }
                _ => Ok(Value::Null),
            }
        });
        app.store
            .land_sessions(json!([session_json("task", "Fix", "2026-01-01T00:00:00Z", task)]));
        (app, calls)
    }

    fn merged(task: Value, settle: bool, refuses: &'static str) -> Vec<String> {
        let (mut app, calls) = app(task, refuses);
        start(&mut app, card(), MergeMethod::Squash, settle, &mut Tx::default());
        let calls = calls.lock().unwrap();
        calls.iter().map(|(cmd, _)| cmd.clone()).collect()
    }

    fn task(more: Value) -> Value {
        let mut task = json!({ "branch": "b", "worktreeName": "w", "projectPath": "/repo" });
        if let (Some(task), Value::Object(more)) = (task.as_object_mut(), more) {
            task.extend(more);
        }
        task
    }

    #[test]
    fn a_merge_in_a_bots_chat_settles_the_task_and_deletes_its_worktree() {
        let all = ["merge_pr", "set_session_flags", "remove_session_worktree"];
        assert_eq!(merged(task(json!({})), true, ""), all);
        // Anywhere else the task is the reader's own to settle.
        assert_eq!(merged(task(json!({})), false, ""), all[..1]);
        for gone in [json!({ "worktreeRemoved": true }), json!({ "worktreeName": null })] {
            assert_eq!(merged(task(gone), true, ""), all[..2]);
        }
    }

    #[test]
    fn a_task_still_working_settled_or_on_another_branch_is_left_alone() {
        for held in [
            json!({ "status": "in_progress" }),
            json!({ "archived": true }),
            json!({ "branch": "other" }),
        ] {
            assert_eq!(merged(task(held.clone()), true, ""), ["merge_pr"], "{held}");
        }
    }

    #[test]
    fn nothing_is_tidied_after_a_refusal() {
        assert_eq!(merged(task(json!({})), true, "merge_pr"), ["merge_pr"]);
        let all = ["merge_pr", "set_session_flags"];
        assert_eq!(merged(task(json!({})), true, "set_session_flags"), all);
    }

    fn fix(app: &App) -> &'static str {
        let how = state(app).fixes.get(&(visit(app, "e0"), false)).map(|asked| &asked.how);
        match how {
            None => "idle",
            Some(Fix::Sending) => "sending",
            Some(Fix::Sent) => "sent",
            Some(Fix::Failed(why)) if why == "Error: This task is gone." => "gone",
            Some(Fix::Failed(_)) => "failed",
        }
    }

    #[test]
    fn a_conflict_is_handed_to_the_tasks_own_agent() {
        let (mut app, calls) = app(task(json!({})), "");
        ask(&mut app, card(), false, &mut Tx::default());
        assert_eq!(fix(&app), "sent");
        let (cmd, args) = calls.lock().unwrap()[0].clone();
        assert_eq!((cmd.as_str(), &args["sessionId"]), ("send_msg", &json!("task")));
        assert_eq!(
            args["prompt"],
            "PR #7 has merge conflicts with its base branch. Fix them and push."
        );
    }

    #[test]
    fn a_task_that_cannot_be_asked_says_why() {
        let ask = |task, id: &str, refuses| {
            let (mut app, _) = app(task, refuses);
            let card = Card {
                task: id.into(),
                ..card()
            };
            ask(&mut app, card, false, &mut Tx::default());
            fix(&app)
        };
        assert_eq!(ask(task(json!({})), "task", "send_msg"), "failed");
        assert_eq!(ask(task(json!({ "archived": true })), "task", ""), "failed");
        assert_eq!(ask(task(json!({})), "another", ""), "gone");
    }

    #[test]
    fn the_task_is_drawn_without_its_worktree_once_it_is_deleted() {
        let (mut app, _) = app(task(json!({})), "");
        app.store.settled = Some(Vec::new());
        start(&mut app, card(), MergeMethod::Squash, true, &mut Tx::default());
        let settled = app.store.settled.as_ref().expect("loaded");
        assert!(settled.iter().any(|t| t.session_id == "task" && t.worktree_removed));
    }

    #[test]
    fn a_fix_asked_for_is_forgotten_once_the_chat_is_left() {
        let (mut app, _) = app(task(json!({})), "");
        app.open("chat");
        ask(&mut app, card(), false, &mut Tx::default());
        app.open("chat");
        assert_eq!(fix(&app), "sent");
        app.nav.page = ui_base::Page::NewTask;
        app.open("chat");
        assert_eq!(fix(&app), "idle");
    }

    #[test]
    fn a_fix_asked_for_stands_until_the_conflict_is_read_gone() {
        let (mut app, _) = app(task(json!({})), "");
        ask(&mut app, card(), false, &mut Tx::default());
        let mut read = |merge: &str| {
            app.answers(&[(
                "pr_marks",
                json!([{
                    "number": 7, "url": "u", "headRefName": "b", "isDraft": false, "state": "OPEN",
                    "checksState": "CLEAR", "mergeable": merge, "mergeStateStatus": "CLEAN", "reviewDecision": null,
                }]),
            )]);
            // Read before the card's own repository.
            ui_prs::refresh_repos(&mut app, vec!["/another".into()]);
            let before = fix(&app);
            ui_prs::refresh_repos(&mut app, vec!["/repo".into()]);
            (before, fix(&app))
        };
        assert_eq!(read("CONFLICTING"), ("sent", "sent"));
        assert_eq!(read("MERGEABLE"), ("sent", "idle"));
    }
}
