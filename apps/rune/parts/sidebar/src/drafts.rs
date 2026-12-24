//! Tasks saved and not started, as the drafts view lists them (`hooks/useDrafts.ts`).
//!
//! Only what a row says is read here. The picks a draft starts with are the
//! new-task page's, which is told by [`ui_base::Action::OpenDraft`].

use std::collections::HashSet;

use ui_base::{App, Value, json};

use crate::State;

#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub id: String,
    pub prompt: String,
    pub project: String,
    pub created: String,
}

#[derive(Default)]
pub struct Drafts {
    pub list: Vec<Draft>,
    /// Deleted here and not yet gone from the file, which a read already on its way still names.
    going: HashSet<String>,
}

impl Draft {
    /// The file is untyped, so a draft with a field missing is skipped rather than failing the rest.
    fn read(value: &Value) -> Option<Draft> {
        let text = |key: &str| value[key].as_str().map(str::to_string);
        Some(Draft {
            id: text("id")?,
            prompt: text("prompt").unwrap_or_default(),
            project: text("projectPath").unwrap_or_default(),
            created: text("created").unwrap_or_default(),
        })
    }

    /// Its first line, or a word for none.
    pub fn title(&self) -> &str {
        let line = self.prompt.trim().lines().next().unwrap_or_default().trim();
        if line.is_empty() { "Empty draft" } else { line }
    }
}

impl Drafts {
    pub fn land(&mut self, reply: &Value) {
        let all = reply.as_array().into_iter().flatten().filter_map(Draft::read);
        self.list = all.filter(|d| !self.going.contains(&d.id)).collect();
    }
}

/// Closes the open draft. One emptied first goes with it, since it says nothing.
/// Judged by what is saved: a send clears the composer before the task exists.
pub fn leave(app: &mut App) {
    let state = app.part_mut::<State>();
    let Some(id) = state.open_draft.take() else { return };
    if state
        .drafts
        .list
        .iter()
        .any(|d| d.id == id && d.prompt.trim().is_empty())
    {
        delete(app, &id);
    }
}

/// Reads the file as the list. An open draft that is gone from it is left.
pub fn reload(app: &mut App) {
    app.call("list_drafts", json!({}), |app, reply, tx| match reply {
        Ok(reply) => {
            let state = app.part_mut::<State>();
            state.drafts.land(&reply);
            if let Some(open) = &state.open_draft
                && !state.drafts.list.iter().any(|d| d.id == *open)
            {
                state.open_draft = None;
            }
        }
        Err(e) => app.act(ui_base::Action::Notice(ui_base::error_text(&e)), tx),
    });
}

pub fn delete(app: &mut App, id: &str) {
    let state = app.part_mut::<State>();
    state.drafts.list.retain(|d| d.id != id);
    state.drafts.going.insert(id.into());
    if state.open_draft.as_deref() == Some(id) {
        state.open_draft = None;
    }
    let gone = id.to_string();
    app.call("delete_draft", json!({ "id": id }), move |app, reply, tx| {
        app.part_mut::<State>().drafts.going.remove(&gone);
        if let Err(e) = reply {
            app.act(ui_base::Action::Notice(ui_base::error_text(&e)), tx);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drafts_title_is_its_first_line_or_a_word_for_none() {
        let title = |prompt: &str| {
            Draft::read(&json!({ "id": "d", "prompt": prompt }))
                .unwrap()
                .title()
                .to_string()
        };
        assert_eq!(title("\n  Fix the build  \nand more"), "Fix the build");
        assert_eq!(title("  \n "), "Empty draft");
    }

    #[test]
    fn a_draft_just_deleted_does_not_come_back_with_a_read_already_out() {
        let mut drafts = Drafts::default();
        drafts.going.insert("a".into());
        drafts.land(&json!([{ "id": "a" }, { "id": "b" }, { "prompt": "no id" }]));
        assert_eq!(drafts.list.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), ["b"]);
    }
}
