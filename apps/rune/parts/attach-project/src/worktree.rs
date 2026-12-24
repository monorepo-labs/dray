//! `WorktreeDialog.tsx`, and the deletion it confirms.
//!
//! One step, not two: the counts are the warning. And it does not wait for git,
//! which can be slow over a large tree. The press closes the dialog, and only a
//! refusal comes back, as a notice.

use std::collections::HashSet;

use rune::{Span, Tx, text};
use ui_base::kit::{Button, Dialog, Size, Variant};
use ui_base::store::worktree::{Disposition, worktree_cost};
use ui_base::{Action, App, error_text, json, type_};

#[derive(Default)]
pub struct Worktrees {
    pub prompt: Option<Prompt>,
    /// Being deleted, or already gone. Held for good on success: the row keeps
    /// its button until the write lands, and a second press would be refused as
    /// a failure of something that worked.
    removing: HashSet<String>,
}

pub struct Prompt {
    pub session: String,
    pub name: String,
    pub disposition: Disposition,
}

/// Reads what the deletion would cost, then asks. A tree already gone is tidied
/// up without a question. One that can't be read is asked about too: a press is
/// owed an answer.
pub fn ask(app: &mut App, session: &str) {
    let session = session.to_string();
    app.call(
        "worktree_disposition",
        json!({ "sessionId": session }),
        move |app, reply, _| {
            let read = reply.ok().and_then(|r| serde_json::from_value::<Disposition>(r).ok());
            let disposition = read.unwrap_or(Disposition::UNCHECKED);
            if !disposition.exists {
                return remove(app, &session, false);
            }
            let name = app.store.session(&session).and_then(|s| s.worktree_name.clone());
            app.part_mut::<Worktrees>().prompt = Some(Prompt {
                session,
                name: name.unwrap_or_default(),
                disposition,
            });
        },
    );
}

/// Starts the deletion and returns. The relocated row and a refusal arrive on
/// their own, the refusal unsaid where `quiet`.
pub fn remove(app: &mut App, session: &str, quiet: bool) {
    if !app.part_mut::<Worktrees>().removing.insert(session.into()) {
        return;
    }
    let id = session.to_string();
    app.call(
        "remove_session_worktree",
        json!({ "sessionId": session }),
        move |app, reply, tx| match reply {
            Ok(updated) => app.chats(|store| store.event("session_changed", &updated)),
            Err(e) => {
                app.part_mut::<Worktrees>().removing.remove(&id);
                if !quiet {
                    let said = format!("Worktree cleanup failed: {}", error_text(&e));
                    app.act(Action::Notice(said), tx);
                }
            }
        },
    );
}

fn close(app: &mut App, _: &mut Tx) {
    app.part_mut::<Worktrees>().prompt = None;
}

pub fn float(app: &App) {
    let Some(prompt) = app.part::<Worktrees>().and_then(|w| w.prompt.as_ref()) else {
        return;
    };
    let look = app.look();
    let c = &look.c;
    let of = &prompt.disposition;
    let unchecked = "Couldn't check for unsaved work.";
    let warned = match of.is_unchecked() {
        true => Some(unchecked.to_string()),
        false => worktree_cost(of),
    };
    let (lead, tail) = match &warned {
        Some(_) if of.is_unchecked() => (
            format!("{unchecked} Deletes "),
            " and its branch. The task and everything it said stay.",
        ),
        Some(cost) => (
            format!("{cost} will be deleted with "),
            " and its branch. The task and everything it said stay.",
        ),
        None => (
            "Deletes ".into(),
            " and its branch. Nothing unsaved is in it. The task and everything it said stay.",
        ),
    };
    let said = format!("{lead}{}{tail}", prompt.name);
    let mut spans = vec![
        Span::new(lead.len(), lead.len() + prompt.name.len())
            .weight(500.0)
            .color(c.foreground),
    ];
    if let Some(warned) = &warned {
        spans.push(Span::new(0, warned.len()).color(c.destructive));
    }
    let shown = text(said.clone())
        .font(type_::UI)
        .color(c.muted_foreground)
        .spans(spans)
        .selectable(true)
        .wrap();
    let button = |key: &str, label: &str, variant| {
        Button::new(format!("worktree/{key}"))
            .label(label)
            .variant(variant)
            .size(Size::Sm)
            .font(type_::medium(type_::UI))
            .build(look)
    };
    let session = prompt.session.clone();
    let go = if of.holds_work() {
        "Delete anyway"
    } else {
        "Delete worktree"
    };
    let dialog = Dialog::alert("worktree", "Delete this worktree?")
        .described(said, shown)
        .footer([
            button("keep", "Keep it", Variant::Outline).autofocus().on_press(close),
            // Red whether or not anything is lost, since a directory goes either way.
            button("delete", go, Variant::Danger).on_press(move |app: &mut App, tx: &mut Tx| {
                close(app, tx);
                remove(app, &session, false);
            }),
        ]);
    app.float(|layer| dialog.build(look, layer, close));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Heard, app};
    use ui_base::{Value, fixture};

    fn asked(answers: &[(&str, Value)]) -> App {
        let mut app = app();
        fixture::world(&mut app);
        app.answers(answers);
        press(&mut app, true, false);
        app
    }

    fn press(app: &mut App, ask: bool, quiet: bool) {
        let session = "done".to_string();
        app.act(Action::DeleteWorktree { session, ask, quiet }, &mut Tx::default());
    }

    fn prompted(app: &App) -> bool {
        app.part::<Worktrees>().is_some_and(|w| w.prompt.is_some())
    }

    fn tree(exists: bool) -> Value {
        json!({ "exists": exists, "changedFiles": 1, "unpushedCommits": 0, "lockedBy": null })
    }

    fn moved(app: &mut App) -> Value {
        let mut item = serde_json::to_value(app.store.session("done").unwrap()).unwrap();
        item["cwd"] = json!("/moved");
        item
    }

    #[test]
    fn a_tree_that_exists_is_asked_about() {
        let app = asked(&[("worktree_disposition", tree(true))]);
        assert!(prompted(&app));
    }

    #[test]
    fn one_that_cannot_be_read_is_asked_about_as_unchecked() {
        let app = asked(&[]);
        let prompt = app.part::<Worktrees>().unwrap().prompt.as_ref().unwrap();
        assert_eq!(prompt.disposition, Disposition::UNCHECKED);
    }

    #[test]
    fn one_already_gone_is_tidied_up_without_a_question() {
        let mut app = App::bare();
        fixture::world(&mut app);
        let item = moved(&mut app);
        let app = asked(&[("worktree_disposition", tree(false)), ("remove_session_worktree", item)]);
        assert!(!prompted(&app));
        assert_eq!(app.store.session("done").unwrap().cwd, "/moved");
    }

    #[test]
    fn a_refusal_is_a_notice_and_can_be_tried_again() {
        let mut app = asked(&[]);
        press(&mut app, false, false);
        press(&mut app, false, false);
        assert_eq!(app.part_mut::<Heard>().0.len(), 2);
    }

    #[test]
    fn a_pass_of_the_apps_own_is_refused_in_silence() {
        let mut app = asked(&[]);
        press(&mut app, false, true);
        assert!(app.part_mut::<Heard>().0.is_empty());
    }

    #[test]
    fn a_second_press_after_it_worked_is_not_sent() {
        let mut app = asked(&[]);
        let item = moved(&mut app);
        app.answers(&[("remove_session_worktree", item)]);
        press(&mut app, false, false);
        app.answers(&[]);
        press(&mut app, false, false);
        assert!(app.part_mut::<Heard>().0.is_empty());
    }
}
