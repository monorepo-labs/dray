//! `WorktreeDialog.tsx`, and the deletion it confirms.
//!
//! One step, not two: the counts are the warning. And it does not wait for git,
//! which can be slow over a large tree. The press closes the dialog, and only a
//! refusal comes back, as a notice.

use rune::{Span, Tx, text};
use ui_base::kit::{Button, Dialog, Size, Variant};
use ui_base::store::Origin;
use ui_base::store::worktree::{Disposition, worktree_cost};
use ui_base::{App, json, type_};

#[derive(Default)]
pub struct Worktrees {
    pub prompt: Option<Prompt>,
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
                return app.chats(|store| store.remove_worktree(&session, Origin::Asked));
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
                app.chats(|store| store.remove_worktree(&session, Origin::Asked));
            }),
        ]);
    app.float(|layer| dialog.build(look, layer, close));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Heard, app};
    use ui_base::{Action, Value, fixture};

    fn asked(answers: &[(&str, Value)]) -> App {
        let mut app = app();
        fixture::world(&mut app);
        let done = app.store.sessions.iter_mut().find(|i| i.session_id == "done");
        done.unwrap().worktree_name = Some("calm-navy-beacon".into());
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

    /// The cards `presses` raise, each refused.
    fn cards(presses: &[bool]) -> usize {
        let mut rt = ui_base::offscreen(asked(&[]));
        for quiet in presses {
            press(&mut rt.state, false, *quiet);
            rt.frame(0.1);
        }
        let heard = &rt.state.part_mut::<Heard>().0;
        heard.iter().filter(|a| matches!(a, Action::Raise(_))).count()
    }

    #[test]
    fn a_refusal_is_a_card_unless_the_app_asked_and_can_be_tried_again() {
        assert_eq!(cards(&[false, false]), 2);
        assert_eq!(cards(&[true]), 0);
    }
}
