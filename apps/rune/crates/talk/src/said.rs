//! The reader's own words as sent, or a relayed message's (`UserMessage.tsx`,
//! `ClampedBody.tsx`).

use std::rc::Rc;

use rune::{Align, Color, Cursor, El, InlineAlign, TextStyle, Transition, Tx, col, icon, row, text};
use ui_attachments::{ask_sent_files, send_progress, sent_files};
use ui_base::dray_core::events::{AgentEventPayload as P, ImageRef, MessageSender, ReplyRef};
use ui_base::dray_core::issues::IssueRef;
use ui_base::faces::{Avatar, Face, session_avatar};
use ui_base::icons::lucide;
use ui_base::kit::{self, Look};
use ui_base::store::place::{LOCAL, qualify, server_of};
use ui_base::turns::{Event, relay};
use ui_base::{Action, App, is_mod, opens, radius, type_};
use ui_markdown::{Ink, Run, Underline, Whose, file_id, follow, inline_link, inline_mark};
use ui_pictures::{Picture, Root, Side, image_row};
use ui_text::borrowed::parse_identifier;
use ui_text::file_path::absolute_path;
use ui_text::highlight::{
    Kind, Known, Segment, highlight_segments, issue_face, split_mention, with_issue_titles, with_line_breaks,
    with_paths,
};
use ui_text::mention::mention_path;

use crate::Talk;
use crate::commands::commands;
use crate::lit::lit;
use crate::reactions::reaction_badge;
use crate::reply::{Reply, quote_width, reply_quote};

/// Greptile Green. Its commands are the one brand a bubble wears (`lib/pluginBrand.ts`).
const GREPTILE: &str = "#28e99f";

const TABULAR: TextStyle = TextStyle {
    features: "'tnum' 1",
    ..type_::UI
};

/// What jumps to the message a quote came from. It gets that message's event.
pub type Jump = Rc<dyn Fn(&mut App, &str, &mut Tx)>;

/// A message on the reader's side, and all that may stand round it.
#[derive(Clone)]
pub struct Said<'a> {
    /// Whose chat it is in, whose folder its files are read against.
    pub session: &'a str,
    /// Its event.
    pub id: &'a str,
    pub text: &'a str,
    pub images: &'a [ImageRef],
    /// What it was tagged with. A tag's link comes from here and never from the text.
    pub issues: &'a [IssueRef],
    /// The session that relayed it, named above it.
    pub from: Option<&'a MessageSender>,
    /// The folder it was written in, where that is not the session's own.
    pub cwd: Option<&'a str>,
    /// A bot's emoji on it.
    pub reaction: Option<&'a str>,
    pub reply_to: Option<&'a ReplyRef>,
    /// Lines shown before "Show more".
    pub lines: usize,
    /// The reading column's width, of which it takes 85%.
    pub column: f32,
    pub jump: Option<Jump>,
    /// The scroller its pictures are read near to.
    pub root: Option<&'a Root>,
}

impl<'a> Said<'a> {
    /// What `event` says. `None` where it is no message.
    pub fn of(event: &'a Event, session: &'a str, column: f32) -> Option<Said<'a>> {
        let P::UserMessage {
            text,
            images,
            issues,
            from,
            cwd,
            reply_to,
            ..
        } = &event.payload
        else {
            return None;
        };
        Some(Said {
            session,
            id: &event.id,
            text,
            images,
            issues,
            from: from.as_ref(),
            cwd: cwd.as_deref(),
            reaction: None,
            reply_to: reply_to.as_ref(),
            lines: relay::clamp_lines(from.as_ref()),
            column,
            jump: None,
            root: None,
        })
    }

    /// The same, for a chat that names who sent it on a line of its own.
    pub fn unnamed(mut self) -> Self {
        if let Some(from) = self.from.take() {
            self.text = relay::strip_sender(self.text, Some(from));
        }
        self
    }

    fn cwd(&self, app: &App) -> Option<String> {
        let own = || app.store.session(self.session).map(|s| s.cwd.clone());
        // A fork's copied prompts name their folder as its server does.
        let there = |cwd| qualify(cwd, app.store.server_of(self.session));
        self.cwd.map(there).or_else(own).filter(|cwd| !cwd.is_empty())
    }
}

/// The brand a prompt's command belongs to: `/greptile`, `/greptile:review` and its skills.
fn brand(body: &str) -> Option<&'static str> {
    let name = body.strip_prefix('/')?.split(char::is_whitespace).next()?;
    let name = name.to_lowercase();
    let plugin = name.split(':').next()?;
    matches!(plugin, "greptile" | "greploop" | "cli-review" | "check-pr").then_some(GREPTILE)
}

/// The message, its pictures over it and who sent it over both.
pub fn said(app: &App, of: &Said) -> El {
    let look = app.look();
    let body = with_line_breaks(relay::strip_sender(of.text, of.from));
    let widest = of.column * 0.85;
    let server = app.store.server_of(of.session);
    let pictures = of.images.iter().filter_map(Picture::of).map(|p| p.on(server));
    let pictures: Vec<Picture> = pictures.collect();
    let missing = of.images.len() - pictures.len();
    let badge = |left: f32| {
        of.reaction
            .map(|emoji| reaction_badge(app, emoji, false).pin(Some(left), Some(0.0), None, None))
    };
    let alone = body.is_empty();
    let row_id = format!("{}/pictures", of.id);
    let sent = image_row(app, &row_id, of.root, &pictures, Side::Sent).map(|sent| {
        // Further onto a picture, which can fill the column and has no text to cover.
        row().max_w_full().child(sent).children(badge(-12.0).filter(|_| alone))
    });
    // In the row only where no picture draws either.
    let loose = of.reaction.filter(|_| alone && sent.is_none());
    let loose = loose.map(|emoji| reaction_badge(app, emoji, false));
    let uploading = send_progress(app, of.id);
    let bubble = (!alone).then(|| {
        let paint = Paint::new(look, &body);
        let whose = Whose {
            session: Some(of.session.into()),
            cwd: of.cwd(app),
            local: true,
            open: None,
        };
        let issues = of.issues.to_vec();
        let links = move |app: &mut App, id: &str, tx: &mut Tx| press(app, &whose, &issues, id, tx);
        let quote = of.reply_to.map(|reply| {
            let jump = of.jump.clone().zip(reply.event_id.clone());
            let jump = jump.map(|(jump, to)| Rc::new(move |app: &mut App, tx: &mut Tx| jump(app, &to, tx)) as Reply);
            (reply_quote(app, reply, paint.ink(), jump), quote_width(reply))
        });
        let holds = Bubble {
            id: of.id,
            lines: of.lines,
            widest,
            raised: true,
            quote,
            links: Some(Rc::new(links)),
        };
        let bubble = bubble(app, holds, words(app, of, &body, &paint), &paint);
        // Out to the side of its top corner, inside its own height, so a
        // reaction lands without moving anything.
        lit(app, of.id, radius::XL, bubble).children(badge(-24.0))
    });
    let gone = (0..missing).map(|_| {
        let c = look.c.muted_foreground;
        let word = text("image").font(type_::CHAT).color(c).truncate();
        let mark = icon(&lucide::IMAGE, 14.0).color(c);
        row().gap(6.0).items_center().child(mark).child(word)
    });
    let progress = uploading.map(|share| {
        text(format!("Uploading {}%", (share * 100.0).floor()))
            .font(TABULAR)
            .color(look.c.muted_foreground)
            .mr(4.0)
    });
    let (words, cwd) = (body.clone(), of.cwd(app));
    let e = col()
        .key(of.id.to_string())
        .w_full()
        .items_end()
        .gap(6.0)
        .children(of.from.map(|from| sender(app, from, widest)))
        .children(loose)
        .children(sent)
        .children(bubble)
        .children(gone)
        .children(progress)
        .on_mount(move |app: &mut App, tx: &mut Tx| {
            let server = cwd.as_deref().map_or(LOCAL, server_of).to_string();
            ask_sent_files(app, &words, cwd.as_deref(), &server, tx);
        });
    if uploading.is_some() { e.layer_opacity(0.55) } else { e }
}

/// Who relayed it. A press opens their chat.
fn sender(app: &App, from: &MessageSender, widest: f32) -> El {
    let look = app.look();
    let bot = from.bot_id.as_ref();
    let bot = bot.and_then(|id| app.store.bots.iter().find(|b| b.id == *id));
    // A bot wears its own face, the one its sidebar row and chat draw.
    let face = match bot {
        Some(bot) => {
            let face = Face::new(bot.id.clone(), Some(&Avatar::of(bot)));
            face.size(16.0).still().key("face").el(look)
        }
        None => session_avatar(look, &from.session_id),
    };
    let title = match &from.machine {
        Some(machine) => format!("{} on {machine}", from.title),
        None => from.title.clone(),
    };
    let session = from.session_id.clone();
    let e = row()
        .key("from")
        .role("button")
        .label(title.clone())
        .hover_group_pointer()
        .cursor(Cursor::Pointer)
        .click_slop(kit::STRAY)
        .max_w(widest)
        .gap(4.0)
        .items_center()
        .child(face)
        .child(
            kit::swept(text(title))
                .cursor(Cursor::Pointer)
                .font(type_::UI)
                .color(look.c.muted_foreground)
                .group_color(look.c.foreground)
                .group_motion(kit::TRANSITION, kit::TRANSITION)
                .truncate()
                .shrink(),
        )
        .on_press(move |app: &mut App, tx: &mut Tx| open_task(app, session.clone(), tx));
    kit::focus_ring(look, e)
}

/// Opens a task a message names. ⌘ asks for nothing more here, as it does on a
/// line about one.
fn open_task(app: &mut App, id: String, tx: &mut Tx) {
    app.act(Action::OpenTask { id, alone: false }, tx);
}

/// What a bubble is painted with: the palette's own, and a brand's over it.
pub(crate) struct Paint<'a> {
    pub look: &'a Look,
    brand: Option<&'static str>,
}

impl<'a> Paint<'a> {
    pub fn new(look: &'a Look, body: &str) -> Paint<'a> {
        Paint {
            look,
            brand: brand(body),
        }
    }

    pub fn ink(&self) -> Color {
        self.own("color").unwrap_or_else(|| self.look.var("--card-foreground"))
    }

    fn own(&self, property: &str) -> Option<Color> {
        match self.brand {
            Some(brand) => self.look.branded_bubble(brand, property),
            None => self.look.bubble(property),
        }
    }

    pub fn token(&self, name: &str) -> Color {
        self.own(name).unwrap_or_else(|| self.look.var(name))
    }
}

/// What a bubble holds beside its words, and whose it is.
pub(crate) struct Bubble<'a> {
    pub id: &'a str,
    /// Lines shown before "Show more".
    pub lines: usize,
    pub widest: f32,
    /// A held prompt lies flat till it is sent.
    pub raised: bool,
    /// What it answers, and the width that asks for.
    pub quote: Option<(El, f32)>,
    pub links: Option<OnLink>,
}

type OnLink = Rc<dyn Fn(&mut App, &str, &mut Tx)>;

/// The bubble, its words cut to so many lines until the reader opens it.
pub(crate) fn bubble(app: &App, of: Bubble, run: Run, paint: &Paint) -> El {
    const PAD: f32 = 12.0;
    let look = paint.look;
    let (filled, ink) = (paint.own("background"), paint.ink());
    let height = run.height(type_::CHAT, of.widest - 2.0 * PAD);
    // As CSS sizes one: text that wraps takes all the width there is.
    let asks = run
        .natural_width(type_::CHAT)
        .max(of.quote.as_ref().map_or(0.0, |(_, w)| *w));
    let least = ((asks + 0.5).ceil() + 2.0 * PAD).min(of.widest);
    let clipped = height > type_::CHAT.line_height * (of.lines as f32 + 0.5);
    let open = app.part::<Talk>().is_some_and(|t| t.opened.contains(of.id));
    let words = if open || !clipped {
        run.build(type_::CHAT, ink, Align::Start, look)
    } else {
        run.build_clamped(type_::CHAT, ink, (of.lines, of.widest - 2.0 * PAD), look)
    };
    let words = match filled {
        Some(_) => words.selection_color(Run::selected_on(ink)),
        None => words,
    };
    let words = match of.links {
        Some(links) => words.on_link(move |app: &mut App, id: &str, tx: &mut Tx| links(app, id, tx)),
        None => words,
    };
    let more = clipped.then(|| {
        let (label, id) = (if open { "Show less" } else { "Show more" }, of.id.to_string());
        let word = kit::swept(text(label))
            .cursor(Cursor::Pointer)
            .font(type_::UI)
            .color(ink)
            .group_opacity(0.7, 1.0)
            .group_motion(kit::TRANSITION, kit::TRANSITION);
        let e = row()
            .key("more")
            .child(word)
            .role("button")
            .label(label)
            .expanded(open)
            .cursor(Cursor::Pointer)
            .click_slop(kit::STRAY)
            .self_start()
            .mt(4.0)
            .hover_group_pointer()
            .on_press(move |app: &mut App, tx: &mut Tx| {
                let opened = &mut app.part_mut::<Talk>().opened;
                if !opened.remove(&id) {
                    opened.insert(id.clone());
                }
                opens(app, tx);
            });
        kit::focus_ring(look, e)
    });
    // Every palette that fills the bubble itself takes its shadow off too.
    let shadow = match filled {
        None if of.raised => look.shadow("--shadow-card"),
        _ => Vec::new(),
    };
    kit::shadows(col(), shadow)
        .key("bubble")
        .min_w(least)
        .max_w(of.widest)
        .px(PAD)
        .py(8.0)
        .radius(radius::XL)
        .fill(filled.unwrap_or(look.c.card))
        .transition(Transition::none())
        .children(of.quote.map(|(quote, _)| quote))
        .child(words)
        .children(more)
}

/// `body` with its marks drawn and its tags as links. The runs come from what
/// colours the composer, so a word coloured while typed still is once sent.
fn words(app: &App, of: &Said, body: &str, paint: &Paint) -> Run {
    let ink = paint.ink();
    let issues = ui_issues::data(app).plugins();
    let cwd = of.cwd(app);
    let server = cwd.as_deref().map_or(LOCAL, server_of);
    let claims = sent_files(app, body, cwd.as_deref(), server);
    let is_bot = |id: &str| app.store.bots.iter().any(|b| b.id == id);
    let is_tracker = |id: &str| issues.all().iter().any(|p| p.id == id);
    let known = Known {
        commands: commands(app, of.session),
        claims: &claims,
        bot: &is_bot,
        tracker: &is_tracker,
    };
    let title = |tag: &str| issues.tagged_issue(of.issues, tag).map(|i| i.title.clone());
    let segments = with_paths(with_issue_titles(highlight_segments(body, &known), title));
    let look = paint.look;
    let mut run = Run::default();
    let plain = Ink {
        keeps: true,
        ..Ink::new(type_::CHAT, ink)
    };
    for segment in &segments {
        if inline_mark(&mut run, segment, &plain, look) {
            continue;
        }
        let tint = segment.kind.color().map_or(ink, |name| paint.token(name));
        let inked = Ink { color: tint, ..plain };
        match segment.kind {
            Kind::Mention => {
                let raw = mention_path(&segment.text);
                let name = split_mention(&segment.text).1;
                file(&mut run, segment, &raw, None, &name, &raw, cwd.as_deref(), &inked);
            }
            Kind::Path => {
                let path = segment.inner.as_deref().unwrap_or(&segment.text);
                let base = path.rfind('/').map_or(0, |at| at + 1);
                // A locator stays on the name: `@a.ts:12` is one reference.
                let name = format!("{}{}", &path[base..], segment.text.get(path.len()..).unwrap_or(""));
                let line = segment.line;
                file(
                    &mut run,
                    segment,
                    path,
                    line,
                    &name,
                    &segment.text,
                    cwd.as_deref(),
                    &inked,
                );
            }
            Kind::Issue => {
                let start = run.at();
                run.push(&issue_face(segment), &inked);
                let tag = parse_identifier(segment.text.get(1..).unwrap_or_default(), &is_tracker);
                let linked = tag.and_then(|tag| issues.tagged_issue(of.issues, &tag));
                let at = linked.and_then(|linked| of.issues.iter().position(|i| std::ptr::eq(i, linked)));
                if let Some(at) = at {
                    run.link(start, format!("issue:{at}"), None, Underline::OnHover(tint));
                }
            }
            Kind::Session if segment.inner.is_some() => {
                let id = segment.id.as_deref();
                if let Some(id) = id {
                    face(&mut run, session_avatar(look, id), format!("session:{id}"), of);
                }
                named(&mut run, segment, id.map(|id| format!("session:{id}")), None, &inked);
            }
            Kind::Bot if segment.inner.is_some() => {
                let bot = app.store.bots.iter().find(|b| Some(&b.id) == segment.id.as_ref());
                if let Some(bot) = bot {
                    let avatar = Face::new(bot.id.clone(), Some(&Avatar::of(bot)));
                    let avatar = avatar.size(16.0).still().key(bot.id.clone()).el(look);
                    face(&mut run, avatar, format!("bot:{}", bot.id), of);
                }
                // Its name now, since a rename leaves the old one in the text.
                let name = bot.map(|b| b.name.as_str());
                named(&mut run, segment, bot.map(|b| format!("bot:{}", b.id)), name, &inked);
            }
            Kind::Url => {
                let href = segment.href.as_deref().unwrap_or(&segment.text);
                let ink = Ink {
                    weight: 500.0,
                    breaks: true,
                    ..inked
                };
                inline_link(&mut run, href, &segment.text, &ink);
            }
            _ => run.push(&segment.text, &inked),
        }
    }
    run
}

/// A file, named by its last part. A copy gets it as it was written.
#[allow(clippy::too_many_arguments)]
fn file(
    run: &mut Run,
    segment: &Segment,
    path: &str,
    line: Option<u32>,
    name: &str,
    help: &str,
    cwd: Option<&str>,
    ink: &Ink,
) {
    let start = run.at();
    run.push(&segment.text, ink);
    if let Some(path) = absolute_path(path, cwd) {
        let underline = Underline::OnHover(ink.color);
        run.link(start, file_id(&path, line), Some(help.to_string()), underline);
    }
    run.face(start, format!("@{name}"));
}

/// A 16px face ahead of the name it belongs to, opening what that opens.
fn face(run: &mut Run, face: El, id: String, of: &Said) {
    let issues = of.issues.to_vec();
    let e = row()
        .pr(2.0)
        .cursor(Cursor::Pointer)
        .child(face)
        .on_press(move |app: &mut App, tx: &mut Tx| press(app, &Whose::default(), &issues, &id, tx));
    run.slot((18.0, 16.0), InlineAlign::TextBottom, e);
}

/// A session's or a bot's tag: the title alone, since the colour already says
/// which kind of thing it is.
fn named(run: &mut Run, segment: &Segment, id: Option<String>, name: Option<&str>, ink: &Ink) {
    let title = segment.inner.as_deref().and_then(|inner| inner.get(1..));
    let title = name.or(title).unwrap_or_default();
    let start = run.at();
    run.push(title, ink);
    if let Some(id) = id {
        run.link(start, id, None, Underline::OnHover(ink.color));
    }
}

/// Goes where a run of a message leads.
fn press(app: &mut App, whose: &Whose, issues: &[IssueRef], id: &str, tx: &mut Tx) {
    let issue = id
        .strip_prefix("issue:")
        .and_then(|at| issues.get(at.parse::<usize>().ok()?));
    if let Some(issue) = issue {
        // ⌘-click leaves for the tracker.
        if is_mod(tx.mods()) {
            return ui_markdown::open_url(app, &issue.url, true, tx);
        }
        return app.act(Action::OpenIssue(issue.clone()), tx);
    }
    if let Some(id) = id.strip_prefix("session:") {
        return open_task(app, id.into(), tx);
    }
    if let Some(id) = id.strip_prefix("bot:") {
        return app.act(Action::OpenBot(id.into()), tx);
    }
    follow(app, whose, id, tx);
}

#[cfg(test)]
mod tests {
    use ui_base::{fixture, offscreen};

    use super::*;

    #[test]
    fn only_a_plugins_own_commands_wear_its_colour() {
        for said in [
            "/greptile",
            "/greptile:review this",
            "/GREPLOOP 12",
            "/check-pr\nplease",
        ] {
            assert!(brand(said).is_some(), "{said}");
        }
        for said in ["/greptiles", "greptile", "/ greptile", "/compact", "run /greploop"] {
            assert!(brand(said).is_none(), "{said}");
        }
    }

    /// A bot's chat drew these as paths of this machine's own, which has no such file.
    #[test]
    fn a_picture_sent_to_another_machine_is_looked_for_there() {
        let keys = |server: Option<&str>| {
            let mut app = App::bare();
            fixture::world(&mut app);
            if let Some(server) = server {
                app.note_session("idle", server);
            }
            app.stage((800.0, 400.0), |app| {
                let images = [ImageRef {
                    path: Some("/data/attachments/idle/a.png".into()),
                    url: None,
                    mime_type: None,
                }];
                said(
                    app,
                    &Said {
                        session: "idle",
                        id: "m1",
                        text: "two shots",
                        images: &images,
                        issues: &[],
                        from: None,
                        cwd: None,
                        reaction: None,
                        reply_to: None,
                        lines: 5,
                        column: 700.0,
                        jump: None,
                        root: None,
                    },
                )
            });
            let mut w = offscreen(app);
            w.frame(0.0);
            let keys = w.elements().into_iter().filter_map(|e| e.key);
            keys.filter(|k| k.starts_with("picture/")).collect::<Vec<_>>()
        };
        let path = "/data/attachments/idle/a.png";
        assert_eq!(keys(None), [format!("picture/m1/pictures/0/{path}")]);
        assert_eq!(keys(Some("box")), [format!("picture/m1/pictures/0/dray://box{path}")]);
    }
}
