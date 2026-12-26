//! What was left on it. A timeline of things people did, each folded to one
//! line: a review opens onto its words and the file comments it left.

use rune::{Cursor, El, Tx, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::store::time::relative;
use ui_base::{Action, App, PullBody, faces, kit, radius, type_};
use ui_prs::{CommentKind, PrComment, PullRequest, comment_key, first_line, strip_bot_markers, thread_label};

use crate::Pane;
use crate::request::chevron;
use crate::state::{Panel, Row};

/// Hands the page its new ticks. It holds them, for the prompt it sends.
fn ticks(keys: Vec<String>) -> impl Fn(&mut App, &mut Tx) + 'static {
    move |app: &mut App, tx: &mut Tx| app.act(Action::PickComments(keys.clone()), tx)
}

impl Pane<'_> {
    pub(crate) fn comments(&self, pr: &PullRequest, state: &Row) -> El {
        let picks = self.pull;
        let count = match pr.comments.len() {
            0 => String::new(),
            n => n.to_string(),
        };
        let actions = picks.map(|p| self.pick_actions(pr, p)).unwrap_or_default();
        let head = self.section("Comments", count, actions);
        if pr.comments.is_empty() {
            return col()
                .w_full()
                .child(head)
                .child(self.nothing("Nothing left on it yet."));
        }
        let cards = pr
            .comments
            .iter()
            .enumerate()
            .map(|(i, c)| self.card(pr, state, i, c, picks));
        col()
            .w_full()
            .child(head)
            .child(col().w_full().gap(8.0).children(cards))
    }

    fn pick_actions(&self, pr: &PullRequest, picks: &PullBody) -> Vec<El> {
        let c = &self.look.c;
        let line = |s: String| text(s).font(type_::UI).color(c.muted_foreground);
        let link = |key: &str, label: &str| {
            let link = row()
                .key(self.key(&pr.url, key))
                .role("button")
                .label(label)
                .radius(radius::SM)
                .cursor(Cursor::Pointer)
                .hover_group()
                .child(line(label.into()).group_color(c.foreground));
            kit::focus_ring(self.look, link)
        };
        let n = picks.picked.len();
        if n > 0 {
            return vec![
                line(format!("{n} selected")),
                link("clear", "Clear").on_press(ticks(Vec::new())),
            ];
        }
        if picks.unresolved.is_empty() {
            return Vec::new();
        }
        vec![
            link("unresolved", "Select unresolved")
                .help("Tick every unresolved review thread, so the task gets them")
                .on_press(ticks(picks.unresolved.to_vec())),
        ]
    }

    /// The box that picks one comment, on the pull requests page.
    fn pick_box(&self, pr: &PullRequest, picks: &PullBody, comment: &PrComment) -> El {
        let c = &self.look.c;
        let key = comment_key(comment);
        let on = picks.picked.contains(&key);
        // A review whose thread is picked says so while it is folded shut.
        let partly = !on
            && comment
                .replies
                .iter()
                .any(|r| r.path.is_some() && picks.picked.contains(&comment_key(r)));
        let (glyph, name, tip) = if on {
            (Some(&lucide::CHECK), "Unpick for the agent", "Picked for the agent")
        } else {
            (
                partly.then_some(&lucide::MINUS),
                "Pick for the agent",
                "Pick for the agent",
            )
        };
        let tick = row()
            .key(self.key(&pr.url, &format!("pick/{key}")))
            .role("checkbox")
            .label(name)
            .checked(on)
            .help(tip)
            .size(14.0, 14.0)
            .center()
            .radius(radius::SM)
            .cursor(Cursor::Pointer)
            .focus_ring(2.0, 0.0, self.look.var("--sidebar-ring"));
        let tick = match glyph {
            Some(glyph) => tick
                .fill(c.primary)
                .child(icon(glyph, 10.0).icon_stroke_scale(1.5).color(c.primary_foreground)),
            None => tick.border(1.0, c.border).hover_border(c.muted_foreground),
        };
        let mut keys: Vec<_> = picks.picked.iter().filter(|k| **k != key).cloned().collect();
        if !on {
            keys.push(key);
        }
        tick.on_press(ticks(keys))
    }

    /// A row's age, as every one here ends.
    fn age(&self, comment: &PrComment) -> El {
        text(relative(&comment.created_at, self.app.now))
            .font(type_::UI)
            .shrink_by(0.0)
    }

    fn card(&self, pr: &PullRequest, state: &Row, i: usize, comment: &PrComment, picks: Option<&PullBody>) -> El {
        let c = &self.look.c;
        let key = format!("{}-{}-{i}", comment.author, comment.created_at);
        let open = state.comments.contains(&key);
        let replies = comment.replies.len();
        let body = strip_bot_markers(&comment.body);
        let has_body = !body.is_empty();
        let first = first_line(&body);
        let expandable = has_body || replies > 0;
        let preview = !open && has_body;
        let line = |s: String| text(s).font(type_::UI).color(c.muted_foreground);
        // What GitHub calls the verdict. A plain comment has none.
        let verdict = match comment.kind {
            CommentKind::Comment | CommentKind::Other => None,
            CommentKind::Approved => Some(("approved", c.accent_add)),
            CommentKind::ChangesRequested => Some(("requested changes", c.destructive)),
            CommentKind::Reviewed => Some(("reviewed", c.muted_foreground)),
        };
        let replied = (!open && replies > 0).then(|| {
            let word = if replies == 1 { "reply" } else { "replies" };
            format!("{replies} {word}")
        });
        let head = row()
            .key(self.key(&pr.url, &format!("comment/{key}")))
            .grow(1.0)
            .min_w(0.0)
            .items_center()
            .gap(6.0)
            .py(2.0)
            .child(chevron(12.0, self.faint(), open).opacity(if expandable { 1.0 } else { 0.0 }))
            .child(faces::person_photo(
                self.look,
                &comment.author,
                16.0,
                comment.avatar.as_deref(),
            ))
            .child(
                line(comment.author.clone())
                    .truncate()
                    .color(self.look.var("--sidebar-foreground")),
            )
            .children(verdict.map(|(word, ink)| line(word.into()).shrink_by(0.0).color(ink)))
            .children(comment.path.as_ref().map(|path| self.place(path, c.muted_foreground)))
            .children(
                comment
                    .resolved
                    .then(|| line("resolved".into()).shrink_by(0.0).color(self.faint())),
            )
            // Shut, the first line stands in for the body.
            .child(if preview {
                line(first.clone()).truncate().grow(1.0).min_w(0.0)
            } else {
                kit::grow()
            })
            .children(replied.clone().map(|said| line(said).shrink_by(0.0)))
            .child(self.age(comment).color(c.muted_foreground));
        let head = if expandable {
            // All the row says, as a button's own text reads in the browser.
            let mut said = vec![comment.author.clone()];
            said.extend(verdict.map(|(word, _)| word.to_string()));
            said.extend(comment.path.as_deref().map(|p| thread_label(p).to_string()));
            said.extend(comment.resolved.then(|| "resolved".to_string()));
            said.extend(preview.then_some(first));
            said.extend(replied);
            said.push(relative(&comment.created_at, self.app.now));
            let (seat, url, key) = (self.seat, pr.url.clone(), key.clone());
            head.role("button")
                .label(said.join(" "))
                .expanded(open)
                .cursor(Cursor::Pointer)
                .focus_ring(2.0, 0.0, self.look.var("--sidebar-ring"))
                .on_press(move |app: &mut App, _: &mut Tx| {
                    let Some(row) = app.part_mut::<Panel>().row_mut(seat, &url) else {
                        return;
                    };
                    if !row.comments.remove(&key) {
                        row.comments.insert(key.clone());
                    }
                })
        } else {
            head
        };
        let body = open.then(|| {
            col()
                .w_full()
                .mt(4.0)
                .mb(4.0)
                .gap(8.0)
                // Under the author's name, a box's width further in where there is one.
                .pl(if picks.is_some() { 44.0 } else { 24.0 })
                .children(self.words(pr, comment))
                .children(self.nest(pr, &comment.replies, picks))
        });
        let tick = picks.map(|p| self.pick_box(pr, p, comment));
        col()
            .key(self.key(&pr.url, &format!("card/{key}")))
            .w_full()
            .px(12.0)
            .child(row().w_full().items_center().gap(6.0).children(tick).child(head))
            .children(body)
    }

    /// Bots write tables and badges, so a body is markdown and never plain text.
    fn words(&self, pr: &PullRequest, comment: &PrComment) -> Option<El> {
        let body = strip_bot_markers(&comment.body);
        let key = self.key(&pr.url, &format!("words/{}", comment_key(comment)));
        (!body.is_empty()).then(|| self.markdown(key, &body).w_full())
    }

    /// Where a note hangs: the file and its line, the whole path under the pointer.
    fn place(&self, path: &str, ink: rune::Color) -> El {
        text(thread_label(path))
            .font(type_::UI.mono())
            .color(ink)
            .truncate()
            .help(path)
    }

    /// What is folded inside a row, hung off a rule: a review's file comments,
    /// or a file comment's replies. Nothing here folds again.
    fn nest(&self, pr: &PullRequest, comments: &[PrComment], picks: Option<&PullBody>) -> Option<El> {
        let c = &self.look.c;
        let nested = |comment: &PrComment| {
            let line = |s: String| text(s).font(type_::UI);
            // A thread is the one thing inside a review worth sending on its own.
            let thread = comment.path.as_ref();
            let tick = thread.and(picks).map(|p| self.pick_box(pr, p, comment));
            let ink = self.look.var("--sidebar-foreground");
            let head = row()
                .w_full()
                .items_center()
                .gap(6.0)
                .children(tick)
                .children(thread.map(|path| self.place(path, ink)))
                .child(faces::person_photo(
                    self.look,
                    &comment.author,
                    14.0,
                    comment.avatar.as_deref(),
                ))
                .child(line(comment.author.clone()).truncate().color(c.muted_foreground))
                .children(
                    comment
                        .resolved
                        .then(|| line("resolved".into()).shrink_by(0.0).color(self.faint())),
                )
                .child(self.age(comment).color(self.faint()));
            col()
                .w_full()
                .gap(2.0)
                .child(head)
                .children(self.words(pr, comment))
                .children(self.nest(pr, &comment.replies, picks))
        };
        (!comments.is_empty()).then(|| {
            col()
                .w_full()
                .gap(12.0)
                .border_sides([0.0, 0.0, 0.0, 1.0], c.border)
                .border_layout()
                .pl(12.0)
                .children(comments.iter().map(nested))
        })
    }
}

#[cfg(test)]
mod tests;
