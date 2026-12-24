//! What a prompt says, each file, issue, task, bot and address in its colour and
//! opening what it names (`UserMessage.tsx`'s segments).

use rune::{Color, Cursor, El, InlineAlign, Tx, col, el};
use ui_base::dray_core::issues::IssueRef;
use ui_base::theme::fade;
use ui_base::{Action, App, faces, known_slash_commands, type_};
use ui_issues::Issues;
use ui_markdown::{Ink, Run, Underline, Whose, file_id, follow, inline_mark, url_id};
use ui_text::file_path::absolute_path;
use ui_text::highlight::{
    Kind, Known, Segment, highlight_segments, issue_face, split_mention, with_issue_titles, with_paths,
};
use ui_text::mention::mention_path;
use ui_text::slash::inline_names;

/// `size-4 mr-0.5`, a face standing in the line ahead of its name.
const FACE: f32 = 16.0;

/// Whose words these are, and what they were sent with.
pub struct Said<'a> {
    pub session: &'a str,
    /// The folder they were written in, which is a fork's parent's where it is one.
    pub cwd: Option<&'a str>,
    pub issues: &'a [IssueRef],
    /// Still waiting its turn: nothing in it opens yet.
    pub held: bool,
}

impl Said<'_> {
    /// `body` in its runs. The composer reads a draft the same way, so a word
    /// coloured while typed is still coloured once sent.
    pub fn segments(&self, app: &App, body: &str) -> Vec<Segment> {
        let commands = app.store.session(self.session).and_then(|s| {
            let list = known_slash_commands(app, s.harness, &s.cwd)?;
            Some(inline_names(list, Some(s.harness)))
        });
        let claims = match self.held {
            true => Vec::new(),
            false => ui_attachments::sent_files(app, body, self.cwd, app.store.server_of(self.session)),
        };
        let issues = app.part::<Issues>();
        let known = Known {
            commands: commands.as_ref(),
            claims: &claims,
            bot: &|id| app.store.bots.iter().any(|b| b.id == id),
            tracker: &|id| issues.is_some_and(|i| i.plugins().installed(id)),
        };
        let runs = highlight_segments(body, &known);
        if self.held {
            return runs;
        }
        let title = |id: &str| Some(self.issue(app, id)?.title.clone()).filter(|t| !t.is_empty());
        with_paths(with_issue_titles(runs, title))
    }

    fn bots_own(&self, app: &App) -> bool {
        let of = app.store.session(self.session);
        of.is_some_and(|s| app.store.bot_at(&s.cwd).is_some())
    }

    /// The issue it was sent with that a tag names. Never read out of the words,
    /// where an address would be a guess.
    fn issue(&self, app: &App, identifier: &str) -> Option<&IssueRef> {
        app.part::<Issues>()?.plugins().tagged_issue(self.issues, identifier)
    }

    /// `segments` as one text in `ink`. `tint` gives a kind's own colour.
    pub fn run(&self, app: &App, segments: &[Segment], ink: Color, tint: impl Fn(&str) -> Color) -> Run {
        let look = app.look();
        let mut run = Run::default();
        let plain = Ink {
            keeps: true,
            ..Ink::new(type_::CHAT, ink)
        };
        for segment in segments {
            if inline_mark(&mut run, segment, &plain, look) {
                continue;
            }
            let color = segment.kind.color().map_or(ink, &tint);
            let ink = Ink { color, ..plain };
            if self.held {
                held(&mut run, segment, &ink);
                continue;
            }
            let start = run.at();
            let hover = Underline::OnHover(color);
            match segment.kind {
                Kind::Mention | Kind::Path => {
                    let (written, name) = match segment.kind {
                        Kind::Mention => (mention_path(&segment.text), split_mention(&segment.text).1),
                        _ => {
                            let file = segment.inner.as_deref().unwrap_or(&segment.text);
                            let name = file.rsplit('/').next().unwrap_or(file);
                            // `@a.ts:12` is one reference, its line inside the link.
                            (file.to_string(), format!("{name}{}", &segment.text[file.len()..]))
                        }
                    };
                    run.push(&segment.text, &ink);
                    run.face(start, format!("@{name}"));
                    if let Some(path) = absolute_path(&written, self.cwd) {
                        let help = match segment.kind {
                            Kind::Mention => written,
                            _ => segment.text.clone(),
                        };
                        run.link(start, file_id(&path, segment.line), Some(help), hover);
                    }
                }
                Kind::Issue => {
                    run.push(&issue_face(segment), &ink);
                    let read = app.part::<Issues>().map(Issues::plugins);
                    let id = read.and_then(|p| p.parse_identifier(&segment.text[1..]));
                    // Inert where the tag never resolved.
                    if let Some(issue) = id.and_then(|id| self.issue(app, &id)) {
                        run.link(start, format!("issue:{}", issue.identifier), None, hover);
                    }
                }
                Kind::Session | Kind::Bot => {
                    let Some((inner, id)) = segment.inner.as_ref().zip(segment.id.as_ref()) else {
                        run.push(&segment.text, &ink);
                        continue;
                    };
                    let bot = app.store.bots.iter().find(|b| b.id == *id);
                    let (face, to) = match segment.kind {
                        Kind::Session => (Some(faces::session_avatar(look, id)), format!("task:{id}")),
                        // Pressed in a bot's own chat alone, as in React: a task's names it bare.
                        _ => {
                            let bot = bot.filter(|_| self.bots_own(app));
                            (bot.map(|b| crate::said::face(app, b)), format!("bot:{id}"))
                        }
                    };
                    let known = face.is_some();
                    if let Some(face) = face {
                        let to = to.clone();
                        let face = col()
                            .size(FACE, FACE)
                            .cursor(Cursor::Pointer)
                            .on_press(move |app: &mut App, tx: &mut Tx| {
                                go(app, &to, &[], tx);
                            })
                            .child(face);
                        run.slot((FACE + 2.0, FACE), InlineAlign::TextBottom, el().child(face));
                    }
                    // Its name as it is now: a rename leaves the old one in the words.
                    run.push(bot.map_or(&inner[1..], |b| &b.name), &ink);
                    if known {
                        run.link(start, to, None, hover);
                    }
                }
                Kind::Url => {
                    let href = segment.href.as_deref().unwrap_or(&segment.text);
                    let ink = Ink {
                        weight: 500.0,
                        breaks: true,
                        ..ink
                    };
                    // Not `inline_link`, whose tooltip a prompt's address has none of.
                    run.push(&segment.text, &ink);
                    run.link(start, url_id(href), None, Underline::Always(fade(ink.color, 0.6)));
                }
                _ => run.push(&segment.text, &ink),
            }
        }
        run
    }

    /// Has what `e` names open when pressed.
    pub fn opens(&self, e: El) -> El {
        let (session, issues) = (self.session.to_string(), self.issues.to_vec());
        let cwd = self.cwd.map(String::from);
        e.on_link::<App>(move |app, id, tx| {
            let whose = Whose {
                session: Some(session.clone()),
                cwd: cwd.clone(),
                local: true,
                open: None,
            };
            if !go(app, id, &issues, tx) {
                follow(app, &whose, id, tx);
            }
        })
    }
}

/// Opens a tag's issue, task or bot. False for anything else.
fn go(app: &mut App, id: &str, issues: &[IssueRef], tx: &mut Tx) -> bool {
    let Some((kind, id)) = id.split_once(':') else {
        return false;
    };
    match kind {
        "issue" => {
            let out = tx.mods().cmd || tx.mods().ctrl;
            if let Some(issue) = issues.iter().find(|i| i.identifier == id) {
                ui_issues::open_issue(app, issue, out, tx);
            }
        }
        "task" => app.act(
            Action::OpenTask {
                id: id.into(),
                alone: false,
            },
            tx,
        ),
        "bot" => app.act(Action::OpenBot(id.into()), tx),
        _ => return false,
    }
    true
}

/// A run of a prompt that is not sent yet: its colour and no more.
fn held(run: &mut Run, segment: &Segment, ink: &Ink) {
    let start = run.at();
    match segment.kind {
        Kind::Mention => {
            let (dir, name) = split_mention(&segment.text);
            let faint = Ink {
                color: fade(ink.color, 0.45),
                ..*ink
            };
            run.push(&dir, &faint);
            run.push(&name, ink);
        }
        Kind::Url => {
            run.push(&segment.text, ink);
            run.underline(start, fade(ink.color, 0.6));
        }
        _ => run.push(&segment.text, ink),
    }
}
