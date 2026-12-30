//! The page: a column of posts, or the faces of the bots with nothing to say.

use std::borrow::Cow;

use rune::growth::edge::NO_MASK;
use rune::{
    Anim, Cursor, Curve, Easing, El, GrowthSpec, ScrollPos, ScrollSpec, Span, Spring, TextDecoration, TextStyle,
    Transition, Tx, col, icon, row, text,
};
use ui_base::dray_core::events::{AgentEventPayload as P, Question};
use ui_base::dray_core::github::PrMark;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::faces::{Avatar, Face};
use ui_base::kit::{Button, STRAY, Size, Variant, animate_in, focus_ring, truncated};
use ui_base::store::time;
use ui_base::theme::ScrollBar;
use ui_base::{Action, App, PanelTab, Place, fade, icons, type_};
use ui_markdown::{Markdown, Paths};
use ui_prs::{counts, pr_for, session_branch};

use crate::gather::{About, Body};
use crate::items::{self, Item, LEAVES};
use crate::{State, acts, glyphs, media, reply, state};

/// The page's scroller, by its key.
pub const LIST: &str = "feed/list";
/// The width of a post's words, and of the post.
pub const WIDE: f32 = 520.0;
pub const POST: f32 = 600.0;
/// Between two posts, which goes with the one above.
const APART: f32 = 48.0;
/// About what a post takes, until it has been drawn.
const TALL: f32 = 150.0;

/// A post's key on the page.
pub fn post_key(key: &str) -> String {
    format!("feed/post/{key}")
}

/// The Feed: its posts, or that there are none.
pub fn page(app: &App) -> El {
    let state = state(app);
    let page = col().key("feed").w_full().h_full().min_h(0.0);
    if state.items.is_empty() {
        return page.child(empty(app));
    }
    // A post held in place needs as much under it as came in over it.
    let room = match state.pushed {
        Some(_) => rune::memo::layout_with(LIST, |r| r[3]).unwrap_or(0.0),
        None => 0.0,
    };
    // Rows are drawn after the window has gathered what floats, so the microphone's
    // tooltip goes up from here.
    if let Some(item) = items::typing(&state.items) {
        reply::microphone(app, &item.post.key);
    }
    // Rows take their height at once, as a page does.
    let growth = GrowthSpec {
        spring: Spring::NONE,
        edge: NO_MASK,
    };
    let posts = col()
        .key("feed/posts")
        .w_full()
        .max_w(POST)
        .growth(growth)
        // At the very top a new post pushes the rest down, as in a plain column.
        .scroll_anchor_off_top()
        .virtual_rows(
            state.items.len(),
            TALL,
            |app: &App, i| Cow::Owned(post_key(&crate::state(app).items[i].post.key)),
            |app: &App, i| {
                let post = leaving(app, &crate::state(app).items[i]);
                // What it floated comes too late, and would show at the next draw.
                app.take_layer();
                post
            },
        )
        .on_visible_rows(|app: &mut App, rows| {
            app.part_mut::<State>().in_view = rows;
            items::show(app);
            false
        })
        .on_hover_change(|app: &mut App, on: bool, tx: &mut Tx| {
            if on || crate::state(app).pushed.is_none() {
                return tx.live_only();
            }
            items::let_go(app, tx);
        });
    let scrolled = state.scrolled.clone();
    let list = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_anchor()
        .on_scroll_offset(move |at| scrolled.set(at.offset[1]))
        .on_scroll_offset_state(move |app: &mut App, at: ScrollPos, tx: &mut Tx| {
            tx.live_only();
            items::settle_push(app, at.offset[1]);
        })
        .key(LIST)
        // Round the posts and not on the list, which can't be shorter than its padding.
        .child(
            col()
                .w_full()
                .shrink_by(0.0)
                .items_center()
                .pt(12.0)
                .pb(40.0 + room)
                .child(posts),
        );
    // Over the page, or the column would shift as the bar came and went.
    page.child(list.scroll_bar_styled(app.look().scroll_bar_overlay()))
}

/// Every bot's face, over the words.
fn empty(app: &App) -> El {
    let look = app.look();
    let faces = app.bots_here().into_iter().map(|bot| {
        let face = Face::new(&bot.id, Some(&Avatar::of(bot))).size(36.0).key("feed");
        face.still().el(look)
    });
    let faces: Vec<El> = faces.collect();
    let faces = (!faces.is_empty()).then(|| {
        let line = row()
            .key("faces")
            .max_w(WIDE)
            .flex_wrap()
            .justify_center()
            .gap(6.0)
            .mb(20.0);
        line.children(faces)
    });
    let words = TextStyle {
        tracking: -0.45,
        ..type_::medium(type_::LG)
    };
    col()
        .key("feed/empty")
        .grow(1.0)
        .w_full()
        .center()
        .pb(96.0)
        .children(faces)
        .child(
            text("Nothing needs you")
                .key("words")
                .font(words)
                .color(look.c.foreground),
        )
}

/// A post in its place, or on its way out: it fades, then its room closes.
fn leaving(app: &App, item: &Item) -> El {
    let key = post_key(&item.post.key);
    let inside = format!("{key}/in");
    let own = item.post.key.clone();
    let holder = col()
        .key(key)
        .w_full()
        .on_hover_change(move |app: &mut App, on: bool, tx: &mut Tx| {
            tx.live_only();
            let hovered = &mut app.part_mut::<State>().hovered;
            if on {
                *hovered = Some(own.clone());
            } else {
                hovered.take_if(|h| *h == own);
            }
        });
    let left = item.left(state(app).clock);
    let post = post(app, item).key(inside.clone());
    if !item.is_leaving() {
        return holder.child(post);
    }
    let at = (left * LEAVES) as f32;
    let faded = Easing::EASE_OUT.eval((at / 0.18).min(1.0));
    let closed = Easing::cubic(0.3, 0.7, 0.2, 1.0).eval(((at - 0.12) / 0.3).clamp(0.0, 1.0));
    let tall = rune::memo::layout_with(&inside, |r| r[3]);
    let holder = holder.opacity(1.0 - faded).inert();
    match tall {
        Some(tall) if closed > 0.0 => holder.h(tall * (1.0 - closed)).clip_y().child(post.shrink_by(0.0)),
        _ => holder.child(post),
    }
}

/// One post, as it stands in the list.
pub fn post(app: &App, item: &Item) -> El {
    let look = app.look();
    let seed = item.who.bot.as_ref().unwrap_or(&item.who.chat);
    // Still, or ten posts breathing would keep the machine drawing.
    let face = Face::new(seed, item.who.avatar.as_ref())
        .size(40.0)
        .key(&item.post.key)
        .still()
        .el(look);
    let parts = col()
        .w_full()
        .gap(10.0)
        .children(said_by_agent(app, item))
        .children(yours(app, item))
        .children(item.mine.error.as_ref().map(|why| {
            let words = text(why.clone()).font(type_::UI).color(look.c.destructive);
            words.key("error").wrap_anywhere().selectable(true)
        }))
        .children(actions(app, item));
    let words = col().w_full().min_w(0.0).gap(2.0).child(line(app, item)).child(parts);
    row()
        .w_full()
        .pl(66.0)
        .pr(14.0)
        .pb(APART)
        .child(row().absolute(14.0, 2.0).child(face))
        .child(words)
}

/// Who posted, about which task, and when, with its pull request at the end.
fn line(app: &App, item: &Item) -> El {
    let look = app.look();
    let c = &look.c;
    let key = &item.post.key;
    let stamp = time::rfc3339(item.post.at);
    let age = TextStyle {
        features: "'tnum' 1",
        ..type_::SM
    };
    let age = text(time::relative(&stamp, app.now))
        .key("age")
        .font(age)
        .color(fade(c.muted_foreground, 0.7))
        .nowrap()
        .shrink_by(0.0);
    let (bot, chat) = (item.who.bot.clone(), item.who.chat.clone());
    let name = link(
        app,
        format!("{key}/name"),
        &item.who.name,
        c.foreground,
        move |app, tx| match &bot {
            Some(bot) => app.act(Action::OpenBot(bot.clone()), tx),
            None => app.open_following(&chat, None, tx),
        },
    );
    // A bot's name is short and stands whole. A task's is its title.
    let name = match item.who.bot {
        Some(_) => name.shrink_by(0.0),
        None => name,
    };
    let by = row()
        .grow(1.0)
        .min_w(0.0)
        .items_center()
        .gap(8.0)
        .child(name)
        .children(item.about.as_ref().map(|about| beside(app, item, about)))
        .child(age);
    row()
        .w_full()
        .min_h(20.0)
        .items_center()
        .gap(16.0)
        .child(by)
        .children(pull_request(app, item))
}

fn beside(app: &App, item: &Item, about: &About) -> El {
    let ink = app.look().c.muted_foreground;
    let Some(task) = about.task.clone() else {
        return truncated(&about.words, 1)
            .key("about")
            .font(type_::SM)
            .color(ink)
            .shrink_by(0.0);
    };
    let key = format!("{}/task", item.post.key);
    link(app, key, &about.words, ink, move |app, tx| {
        app.act(
            Action::OpenTask {
                id: task.clone(),
                alone: false,
            },
            tx,
        );
    })
}

/// Words that open something, underlined under the pointer.
fn link(app: &App, key: String, words: &str, ink: rune::Color, open: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let look = app.look();
    let lit = state(app).lit.as_ref() == Some(&key);
    let own = key.clone();
    let e = truncated(words, 1).font(type_::SM).color(ink);
    let e = match lit {
        true => e.text_decoration(TextDecoration::underline(0..words.len()).color(ink)),
        false => e,
    };
    focus_ring(look, e)
        .key(format!("feed/link/{key}"))
        .min_w(0.0)
        .shrink()
        .radius(4.0)
        .role("button")
        .label(words)
        .cursor(Cursor::Pointer)
        .click_slop(STRAY)
        .on_hover_change(move |app: &mut App, on: bool, _: &mut Tx| {
            let lit = &mut app.part_mut::<State>().lit;
            if on {
                *lit = Some(own.clone());
            } else {
                lit.take_if(|l| *l == own);
            }
        })
        .on_press(open)
}

/// The task whose pull request a post of finished work shows: the one it is
/// about, or the one that posted it.
pub fn pr_session<'a>(app: &'a App, item: &Item) -> Option<&'a SessionIndexItem> {
    if !matches!(item.body, Body::Said { .. }) {
        return None;
    }
    let task = item.about.as_ref().and_then(|a| a.task.as_deref());
    let own = item.who.bot.is_none().then_some(item.session.as_str());
    app.store.session(task.or(own)?)
}

fn pull_request(app: &App, item: &Item) -> Option<El> {
    let look = app.look();
    let task = pr_session(app, item)?;
    let branch = session_branch(task, None);
    let pr: &PrMark = pr_for(app, &task.project_path, branch.as_deref())?;
    let (id, url, bot) = (task.session_id.clone(), pr.url.clone(), item.who.bot.is_some());
    let number = format!("#{}", pr.number);
    // A merged one's are not read.
    let changed = pr.listing.as_ref();
    let key = format!("{}/pr", item.post.key);
    let number = link(app, key, &number, look.c.muted_foreground, move |app, tx| match bot {
        // A bot's task is in the bot's row, which has no such panel.
        true => app.act(Action::OpenUrl(url.clone()), tx),
        false => app.open_following(&id, Some(PanelTab::Pull), tx),
    });
    let font = TextStyle {
        features: "'tnum' 1",
        ..type_::UI
    };
    Some(
        row()
            .key("pr")
            .shrink_by(0.0)
            .items_center()
            .gap(6.0)
            .child(icons::PrMark::of(pr).icon(look, 14.0, 1.5))
            .child(number.font(font))
            .children(changed.map(|l| {
                row()
                    .key("changed")
                    .ml(4.0)
                    .child(counts(look, l.additions, l.deletions))
            })),
    )
}

fn markdown(app: &App, item: &Item, key: &str, words: &str, cut: bool) -> El {
    Markdown::new(format!("feed/{}/{key}", item.post.key), words)
        .font(type_::BASE)
        .width(WIDE)
        .session(app, &item.session)
        .paths(Paths::Found)
        .words()
        .streaming(cut)
        .render(app)
}

/// What was said or asked, with its card or its pictures.
fn said_by_agent(app: &App, item: &Item) -> Vec<El> {
    match &item.body {
        Body::Ask(ask) => {
            // Answered, only what was asked stays over the answer.
            if let (Some(_), P::QuestionsAsked { questions, .. }) = (&item.mine.answer, &ask.payload) {
                let words = |(i, q): (usize, &Question)| {
                    let e = text(q.question.clone())
                        .font(type_::BASE)
                        .color(app.look().c.foreground);
                    e.key(format!("asked/{i}")).wrap_anywhere().selectable(true)
                };
                return questions.iter().enumerate().map(words).collect();
            }
            app.draw(Place::PostAsk(ask)).into_iter().collect()
        }
        Body::Said {
            words, unsaid, media, ..
        } => {
            let mut all = Vec::new();
            if !words.text.is_empty() {
                let e = markdown(app, item, "words", &words.text, words.cut);
                all.push(match words.cut {
                    true => opens_chat(e.key("words"), item),
                    false => e.key("words"),
                });
            }
            let asked = unsaid.iter().enumerate();
            all.extend(asked.map(|(i, q)| {
                let key = format!("question/{i}");
                markdown(app, item, &key, q, false).key(key)
            }));
            all.extend(media::draw(app, &item.post.key, media));
            all
        }
    }
}

/// `words`, which are not all there is: a press shows the rest in its chat.
fn opens_chat(words: El, item: &Item) -> El {
    let session = item.session.clone();
    words
        .cursor(Cursor::Pointer)
        .click_slop(STRAY)
        .on_press(move |app: &mut App, tx: &mut Tx| app.open_following(&session, None, tx))
}

/// The reader's side, "You: …", their messages before their answer.
fn yours(app: &App, item: &Item) -> Option<El> {
    let c = &app.look().c;
    let lines: Vec<&String> = item.mine.said.iter().chain(&item.mine.answer).collect();
    let line = |(i, said): (usize, &&String)| {
        text(format!("You: {said}"))
            .key(format!("you/{i}"))
            .font(type_::BASE)
            .color(c.foreground)
            .spans(vec![Span::new(0, 4).color(c.muted_foreground)])
            .wrap_anywhere()
            .selectable(true)
    };
    let all = col().key("you").w_full().gap(8.0);
    (!lines.is_empty()).then(|| all.children(lines.iter().enumerate().map(line)))
}

fn actions(app: &App, item: &Item) -> Option<El> {
    let line = row().key("actions").w_full().gap(6.0);
    let written = reply::draw(app, item);
    if let Body::Ask(ask) = &item.body {
        let buttons = app.draw(Place::PostAnswers(ask)).filter(|_| item.mine.answer.is_none());
        let buttons = buttons.map(|b| {
            row()
                .key("buttons")
                .w_full()
                .items_center()
                .gap(6.0)
                .child(b)
                .child(reply_icon(app, item))
        });
        let written = written.map(|w| row().key("written").w_full().child(w));
        let any = buttons.is_some() || written.is_some();
        return any.then(|| {
            let all = col().key("actions").w_full().gap(10.0);
            all.children(buttons).children(written)
        });
    }
    if item.asks_words() {
        // Answered, only the answer is left.
        return match written {
            Some(written) => Some(line.child(written)),
            None => (!item.done).then(|| {
                line.child(reply_button(app, item).ml(-10.0))
                    .child(read_button(app, item))
            }),
        };
    }
    let writes = written.is_some();
    let line = line.child(like_button(app, item, writes)).children(written);
    Some(match writes {
        true => line,
        false => line.child(reply_button(app, item)).child(read_button(app, item)),
    })
}

fn wide(app: &App, key: &'static str, label: &str, glyph: El) -> El {
    let button = Button::new(key)
        .label(label)
        .leading(glyph)
        .variant(Variant::Ghost)
        .size(Size::Post);
    button.build(app.look()).pl(10.0)
}

/// Its heart lines up with the words, its padding hanging out over their edge.
fn like_button(app: &App, item: &Item, folded: bool) -> El {
    let look = app.look();
    let (liked, key) = (item.mine.liked, item.post.key.clone());
    let heart = icon(&glyphs::HEART, 16.0);
    let heart = match liked {
        true => animate_in(heart, Transition::scale(0.5))
            .key("liked")
            .color(look.c.destructive)
            .transition_motion(Anim::new(Curve::tween(0.3, Easing::EASE)), Anim::INSTANT),
        false => heart.key("like").color(look.c.muted_foreground),
    };
    let button = match folded {
        true => Button::new("like")
            .name("Like")
            .trailing(heart)
            .variant(Variant::Ghost)
            .size(Size::IconPost)
            .build(look)
            .size(36.0, 36.0),
        false => wide(app, "like", "Like", heart),
    };
    button
        .shrink_by(0.0)
        .ml(-10.0)
        .checked(liked)
        .on_press(move |app: &mut App, tx: &mut Tx| acts::like(app, &key, tx))
}

fn reply_button(app: &App, item: &Item) -> El {
    let look = app.look();
    let key = item.post.key.clone();
    let glyph = icon(&glyphs::REPLY, 16.0).color(look.c.muted_foreground);
    wide(app, "reply", "Reply", glyph).on_press(move |app: &mut App, tx: &mut Tx| reply::toggle(app, &key, tx))
}

/// Beside a permission's answers there is room for its icon alone.
fn reply_icon(app: &App, item: &Item) -> El {
    let key = item.post.key.clone();
    Button::new(reply::button_key(&key))
        .name("Reply")
        .icon(&glyphs::REPLY)
        .variant(Variant::Ghost)
        .size(Size::IconPost)
        .muted()
        .menu_open(item.mine.replying)
        .build(app.look())
        .shrink_by(0.0)
        .help("Reply")
        .on_press(move |app: &mut App, tx: &mut Tx| reply::toggle(app, &key, tx))
}

fn read_button(app: &App, item: &Item) -> El {
    let look = app.look();
    let key = item.post.key.clone();
    let glyph = icon(&glyphs::READ, 16.0).color(look.c.muted_foreground);
    wide(app, "read", "Mark as read", glyph).on_press(move |app: &mut App, tx: &mut Tx| acts::mark_read(app, &key, tx))
}
