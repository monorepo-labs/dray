//! The comment field under an issue's last comment (`CommentBox.tsx`).

use std::collections::HashMap;

use ui_base::dray_core::issues::IssueTracker;
use ui_base::kit::{Button, Size, spinner};
use ui_base::rune::{El, Key, KeyEvent, TextEdit, TextStyle, Tx, col, row, text, text_input};
use ui_base::{App, radius, type_};
use ui_issues::{IssueName, IssueUnavailable, Plugins};

use crate::new_issue;

#[derive(Default)]
pub struct Draft {
    pub edit: TextEdit,
    pub posting: bool,
    pub failed: Option<String>,
}

/// The comment on each issue, kept while the reader looks at another. The post
/// itself is kept too, or coming back mid-post offers the same comment again.
#[derive(Default)]
pub struct Comments(HashMap<String, Draft>);

impl Comments {
    pub fn at(&mut self, key: &str) -> &mut Draft {
        self.0.entry(key.into()).or_default()
    }

    #[cfg(test)]
    fn text(&self, key: &str) -> &str {
        self.0.get(key).map_or("", |d| &d.edit.text)
    }

    /// Takes what is written on `key` to post it. `None` while it is blank or already going.
    fn begin(&mut self, key: &str) -> Option<String> {
        let draft = self.at(key);
        let body = draft.edit.text.trim().to_string();
        if draft.posting || body.is_empty() {
            return None;
        }
        draft.posting = true;
        draft.failed = None;
        Some(body)
    }

    fn land(&mut self, key: &str, plugins: &Plugins, tracker: IssueTracker, answer: Result<(), IssueUnavailable>) {
        let draft = self.at(key);
        draft.posting = false;
        let Err(e) = answer else {
            // Emptied in place: a new `TextEdit` would drop the caret out of it.
            draft.edit.set_selection(0, draft.edit.text.len());
            draft.edit.insert("");
            return;
        };
        let why = new_issue::unanswered(plugins, &e, tracker, "posted");
        draft.failed = Some(why.unwrap_or_else(|| plugins.error_text(&e, tracker)));
    }
}

/// Posts what is written on `issue`.
fn post(app: &mut App, issue: &IssueName, tracker: IssueTracker) {
    let key = issue.key();
    let Some(body) = app.part_mut::<Comments>().begin(&key) else {
        return;
    };
    let done = move |app: &mut App, answer, _: &mut Tx| {
        let plugins = ui_issues::data(app).plugins().clone();
        app.part_mut::<Comments>().land(&key, &plugins, tracker, answer);
    };
    ui_issues::comment_issue(app, issue.clone(), &body, done);
}

const LINE: TextStyle = TextStyle {
    line_height: 20.0,
    ..type_::UI
};

pub fn draw(app: &App, issue: &IssueName, tracker: IssueTracker) -> El {
    let look = app.look();
    let c = &look.c;
    let key = issue.key();
    let empty = Draft::default();
    let draft = app.part::<Comments>().and_then(|d| d.0.get(&key)).unwrap_or(&empty);
    let post = {
        let issue = issue.clone();
        move |app: &mut App, _: &mut Tx| post(app, &issue, tracker)
    };

    let by_key = post.clone();
    let edit = key.clone();
    let mut field = text_input(&draft.edit, LINE)
        .key(format!("comment/{key}"))
        .label("Comment")
        .wrap_anywhere()
        .color(c.foreground)
        .placeholder("Add a comment", c.muted_foreground)
        .w_full()
        .min_h(LINE.line_height)
        .max_h(240.0)
        .no_focus_ring()
        .return_inserts_newline(true)
        .on_edit(move |app: &mut App| &mut app.part_mut::<Comments>().at(&edit).edit);
    if draft.posting {
        // Not `disabled`, which would take the caret out of it.
        field = field.read_only(true).dim(0.6);
    }

    let mut card = col()
        .gap(8.0)
        .padding(10.0)
        .radius(radius::LG)
        .fill(c.veil_raised)
        // Not the field's own submit, which on a Mac takes ⌘ and not ⌃.
        .on_key_preview(move |app: &mut App, key: &KeyEvent, tx: &mut Tx| {
            let send = key.key == Key::Enter && (key.mods.cmd || key.mods.ctrl);
            if send {
                by_key(app, tx);
            }
            send
        })
        .child(field);
    if !draft.edit.text.is_empty() {
        let mut button = Button::new(format!("comment/{key}/post"))
            .label(if draft.posting { "Posting…" } else { "Comment" })
            .size(Size::Sm)
            .disabled(draft.posting || draft.edit.text.trim().is_empty());
        if draft.posting {
            button = button.leading(spinner(12.0, c.button_primary_foreground));
        }
        card = card.child(row().justify_end().child(button.build(look).on_press(post)));
    }
    let failed = draft.failed.as_ref();
    col()
        .key("comment-box")
        .gap(8.0)
        .child(card)
        .children(failed.map(|why| text(why.clone()).font(type_::UI).color(c.destructive).wrap_anywhere()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const JIRA: IssueTracker = IssueTracker::Plugin("jira");

    fn land(drafts: &mut Comments, key: &str, answer: Result<(), IssueUnavailable>) {
        drafts.land(key, &Plugins::default(), JIRA, answer);
    }

    /// Writes "Hello" on `key` and posts it, its answer still out.
    fn post(key: &str) -> Comments {
        let mut drafts = Comments::default();
        drafts.at(key).edit = TextEdit::new(" Hello ");
        assert_eq!(drafts.begin(key).as_deref(), Some("Hello"));
        drafts
    }

    #[test]
    fn a_comment_still_being_posted_cant_be_posted_again_by_leaving_and_coming_back() {
        let mut drafts = post("jira:A-1");
        assert!(drafts.at("jira:A-1").posting);
        assert_eq!(drafts.begin("jira:A-1"), None);

        land(&mut drafts, "jira:A-1", Ok(()));
        assert_eq!(drafts.text("jira:A-1"), "");
        assert!(!drafts.at("jira:A-1").posting);
    }

    #[test]
    fn a_comment_that_failed_while_the_reader_was_away_keeps_its_text_and_says_why() {
        let mut drafts = post("jira:A-2");
        land(&mut drafts, "jira:A-2", Err(IssueUnavailable::Other("No.".into())));
        assert_eq!(drafts.text("jira:A-2"), " Hello ");
        let draft = drafts.at("jira:A-2");
        assert_eq!((draft.posting, draft.failed.as_deref()), (false, Some("No.")));
    }

    #[test]
    fn another_trackers_issue_with_the_same_id_has_its_own_box() {
        let drafts = &mut post("jira:1");
        assert_eq!(drafts.text("trello:1"), "");
        assert!(!drafts.at("trello:1").posting);
        land(drafts, "jira:1", Ok(()));
    }
}
