//! "Waiting on you", at the foot of a chat (`components/chat/StalledTasks.tsx`):
//! the agent's open questions, then in a bot's chat each task that waits on the
//! reader. A row clears the moment its task moves; dismissed, it stays gone
//! until the task changes and stalls again.

use std::rc::Rc;

use rune::{Anim, Color, Cursor, El, Key, KeyEvent, TextStyle, Tx, col, icon, row, text};
use ui_base::dray_core::events::ReplyRef;
use ui_base::dray_core::questions::OpenQuestion;
use ui_base::faces::{Face, face_of};
use ui_base::icons::{self, hero, lucide};
use ui_base::kit::{self, Button, Look, Size, TRANSITION, Variant, kbd, question_glyph};
use ui_base::store::one_line;
use ui_base::store::place::server_of;
use ui_base::store::questions::card_questions;
use ui_base::{Action, App, chat_scroller, fade, is_mod, prefetches, radius, type_};
use ui_markdown::{Markdown, Paths};
use ui_prs::{pr_status, tone_ink};
use ui_talk::{Reply, set_reply, swipe_reply};

use crate::merge;
use crate::reply::{self, Read};
use crate::stalled::{DISMISSED, Kind, Stall, compact_age, need_line};
use crate::watch::{keep, shown, state, state_mut};

/// Keeps a long life from filling the store with dismissed stalls.
const DISMISSED_CAP: usize = 200;

/// Rows drawn before "Show N more", so a long card doesn't push the chat off screen.
pub const ROWS_SHOWN: usize = 5;

/// How long the pointer rests before a browser shows a `title`.
const TITLE_DELAY: f64 = 0.5;

/// The width a row's words start at, past its face: `pl-[52px]`.
const PAST_FACE: f32 = 52.0;

/// The card's width over which a row says what ⌘ does with it, and over which
/// "Open task" has its words. The chat's own is its padding more: 576 and 480.
const HINT_FROM: f32 = 528.0;
const WORDS_FROM: f32 = 432.0;

const TNUM: &str = "'tnum' 1";

/// What the reader has done to the card on screen. Another chat's starts clean.
#[derive(Default)]
pub struct Card {
    of: Option<String>,
    /// The row that is open: a question's id, or a task's.
    pub open: Option<String>,
    all: bool,
    /// The row that has the focus itself, which Enter opens and Space does not.
    on_row: Option<String>,
    /// The row with the focus somewhere inside it, which shows its buttons.
    within: Option<String>,
    pub read: Option<Read>,
}

impl Card {
    /// Whether the reader has this one open.
    fn is_open(&self, id: &str) -> bool {
        self.open.as_deref() == Some(id)
    }
}

/// The one chat on screen. A split draws no card, so what was open in it is let go.
pub fn chat(app: &App) -> Option<String> {
    app.nav.session.clone().filter(|_| app.nav.group.is_none())
}

/// Keeps up with the chat on screen: a card left behind is forgotten, and the
/// open row's reply is read for as long as that row is drawn.
pub fn sync(app: &mut App, tx: &mut Tx) {
    let of = chat(app);
    if state(app).card.of != of {
        state_mut(app).card = Card { of, ..Card::default() };
    }
    reply::sync(app, tx);
}

/// The tasks this chat's card draws now, the ones past "Show N more" left out.
pub fn drawn<'a>(app: &'a App, chat: &str) -> Vec<&'a Stall> {
    let mut rows = shown(app, chat);
    if !state(app).card.all {
        rows.truncate(ROWS_SHOWN);
    }
    rows
}

/// Why a row has nothing to open: what the server said, or its machine being down.
pub fn offline(app: &App, stall: &Stall) -> Option<String> {
    let down = || app.store.offline.get(server_of(&stall.task.item.cwd)).cloned();
    stall.offline.clone().or_else(down)
}

/// `hover:bg-[var(--fill-soft, muted at half)]`.
pub fn soft(look: &Look) -> Color {
    let own = look.var("--fill-soft");
    if own.a > 0.0 { own } else { fade(look.c.muted, 0.5) }
}

/// The box both cards are: `rounded-xl border border-border/60 p-1`.
pub fn card(look: &Look, key: &str) -> El {
    // A border takes no room here, where React's takes a pixel.
    col()
        .key(key)
        .w_full()
        .radius(radius::XL)
        .border(1.0, fade(look.c.border, 0.6))
        .px(5.0)
        .py(5.0)
}

/// How many wait, beside the card's name. One needs no count.
pub fn count(look: &Look, n: usize) -> Option<El> {
    let font = TextStyle {
        features: TNUM,
        ..type_::UI
    };
    let ink = fade(look.c.muted_foreground, 0.6);
    (n > 1).then(|| text(n.to_string()).font(font).color(ink).selectable(true).ml(6.0))
}

/// "Show N more", or "Show less" once they are.
pub fn more(look: &Look, key: &str, capped: bool, total: usize, on: fn(&mut App, &mut Tx)) -> El {
    let label = match capped {
        true => format!("Show {} more", total - ROWS_SHOWN),
        false => "Show less".into(),
    };
    Button::new(key)
        .label(label)
        .variant(Variant::Ghost)
        .size(Size::Xs)
        .muted()
        .build(look)
        .w_full()
        .on_press(on)
}

pub fn draw(app: &App, chat: &str) -> Option<El> {
    let look = app.look();
    // The one on screen has it: a split's panes draw none.
    if app.nav.session.as_deref() != Some(chat) || app.nav.group.is_some() {
        return None;
    }
    let questions = card_questions(app.store.questions.of(chat), app.store.asking(chat));
    let total = shown(app, chat).len();
    if total == 0 && questions.is_empty() {
        return None;
    }
    let (to, asked): (_, Vec<String>) = (chat.to_string(), questions.iter().map(|q| q.id.clone()).collect());
    let dismiss = icon_button("waiting/dismiss", "Dismiss", &lucide::X)
        .build(look)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            let keys = shown(app, &to).iter().map(|s| s.key.clone()).collect();
            keep(app, DISMISSED, keys, DISMISSED_CAP);
            asked.iter().for_each(|id| app.dismiss_question(&to, id));
            reply::sync(app, tx);
        });
    let name = text("Waiting on you").font(type_::UI).color(look.c.muted_foreground);
    let name = name.selectable(true);
    let head = row()
        .w_full()
        .items_center()
        .py(2.0)
        .pr(2.0)
        .pl(8.0)
        .child(name)
        .children(count(look, total + questions.len()))
        .child(row().grow(1.0))
        .child(dismiss);
    let capped = !state(app).card.all && total > ROWS_SHOWN;
    let more = (total > ROWS_SHOWN).then(|| {
        more(look, "waiting/more", capped, total, |app: &mut App, tx: &mut Tx| {
            let card = &mut state_mut(app).card;
            card.all = !card.all;
            reply::sync(app, tx);
        })
    });
    Some(
        card(look, "waiting")
            .on_layout(|app: &mut App, [_, _, width, _]: [f32; 4]| state_mut(app).width = Some(width))
            .child(head)
            .children(questions.into_iter().map(|q| question(app, chat, q)))
            .children(drawn(app, chat).into_iter().map(|s| task(app, chat, s)))
            .children(more),
    )
}

fn icon_button(key: impl Into<String>, name: &str, glyph: &'static rune::Icon) -> Button {
    Button::new(key)
        .name(name)
        .icon(glyph)
        .variant(Variant::Ghost)
        .size(Size::IconXs)
        .muted()
}

/// Puts a row in the composer as what the next message replies to.
fn reply_with(chat: &str, to: ReplyRef) -> Reply {
    let chat = chat.to_string();
    Rc::new(move |app: &mut App, tx: &mut Tx| set_reply(app, &chat, to.clone(), tx))
}

fn reply_button(key: String, look: &Look, reply: Reply) -> El {
    icon_button(key, "Reply", &lucide::REPLY)
        .build(look)
        .on_press(move |app: &mut App, tx: &mut Tx| reply(app, tx))
}

/// Seen while the pointer or the focus is in the row, and held in place while
/// not, so showing it moves nothing.
fn on_hover(app: &App, id: &str, lit: f32, e: El) -> El {
    let within = state(app).card.within.as_deref() == Some(id);
    e.group_opacity(if within { lit } else { 0.0 }, lit)
}

/// A row's words, under the hand the row wears.
pub fn swept(words: El) -> El {
    kit::swept(words).cursor(Cursor::Pointer)
}

/// `text-[11px] text-muted-foreground/70`, which keeps the row's own leading.
fn age(look: &Look, at: &str, now: i64) -> El {
    let font = TextStyle {
        size: 11.0,
        features: TNUM,
        ..type_::UI
    };
    swept(text(compact_age(at, now)))
        .font(font)
        .color(fade(look.c.muted_foreground, 0.7))
}

/// The line that opens a row, and swiped right does what `reply` does.
fn line(app: &App, chat: &str, id: &str, label: &str, inside: Vec<El>, reply: Reply) -> El {
    let look = app.look();
    let (focus, within, held) = (id.to_string(), id.to_string(), id.to_string());
    let key = format!("waiting/{id}");
    let e = row()
        .key(key.clone())
        .role("button")
        .label(label)
        .expanded(state(app).card.is_open(id))
        .w_full()
        .items_center()
        .gap(10.0)
        .px(8.0)
        .py(6.0)
        .radius(radius::LG)
        .cursor(Cursor::Pointer)
        .click_slop(kit::STRAY)
        .hover_group()
        .hover_fill(soft(look))
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .focus_ring(2.0, 0.0, look.c.ring)
        .children(inside)
        .on_focus_change(move |app: &mut App, on: bool, _: &mut Tx| {
            mark(&mut state_mut(app).card.on_row, &focus, on);
        })
        .on_focus_within_change(move |app: &mut App, on: bool, _: &mut Tx| {
            mark(&mut state_mut(app).card.within, &within, on);
        })
        // Enter opens a row whatever is held with it, and Space does nothing,
        // where `on_press` has its own mind on both. On one of its buttons
        // they are the button's.
        .on_key(move |app: &mut App, key: &KeyEvent, tx: &mut Tx| {
            if state(app).card.on_row.as_ref() != Some(&held) {
                return false;
            }
            if key.key == Key::Enter {
                toggle(app, &held, tx);
                return true;
            }
            matches!(&key.key, Key::Text(t) if t == " ")
        });
    swipe_reply(app, &key, &chat_scroller(chat), e, reply)
}

/// A row: its line, and what opens under it.
fn boxed(app: &App, id: &str, line: El, below: Option<El>) -> El {
    let fill = match state(app).card.is_open(id) {
        true => fade(app.look().c.muted, 0.3),
        false => Color::TRANSPARENT,
    };
    col()
        .key(format!("waiting/{id}/row"))
        .w_full()
        .radius(radius::LG)
        .fill(fill)
        .child(line)
        .children(below.map(|e| col().w_full().pr(12.0).pb(12.0).pl(PAST_FACE).child(e)))
}

/// Sets `slot` to `id`, or clears it where it is still `id`'s.
fn mark(slot: &mut Option<String>, id: &str, on: bool) {
    if on {
        *slot = Some(id.into());
    } else if slot.as_deref() == Some(id) {
        *slot = None;
    }
}

/// Opens a row, or shuts it where it is open. One is open at a time.
pub fn toggle(app: &mut App, id: &str, tx: &mut Tx) {
    let card = &mut state_mut(app).card;
    card.open = (!card.is_open(id)).then(|| id.to_string());
    reply::sync(app, tx);
}

/// An open question: the triangle in a face's place, the question, and its age.
/// Open, the message it was asked in is under it, whole.
fn question(app: &App, chat: &str, q: &OpenQuestion) -> El {
    let look = app.look();
    let expanded = state(app).card.is_open(&q.id);
    let words = swept(text(q.text.clone()))
        .font(type_::UI)
        .color(look.c.foreground)
        .grow(1.0)
        .min_w(0.0);
    let words = if expanded {
        words.wrap()
    } else {
        words.wrap().max_lines(2)
    };
    let to = ReplyRef {
        event_id: q.event_id.clone(),
        text: q.text.clone(),
        question_id: Some(q.id.clone()),
        task_id: None,
        need: None,
    };
    let reply = reply_with(chat, to);
    let (session, id) = (chat.to_string(), q.id.clone());
    let dismiss = icon_button(format!("waiting/{id}/dismiss"), "Dismiss", &lucide::X)
        .build(look)
        .on_press(move |app: &mut App| app.dismiss_question(&session, &id));
    let buttons = row()
        .items_center()
        .gap(2.0)
        .child(reply_button(format!("waiting/{}/reply", q.id), look, reply.clone()))
        .child(dismiss);
    let context = q.context.as_deref().map(str::trim);
    let context = context.filter(|c| expanded && !c.is_empty() && *c != q.text);
    let below = context.map(|context| {
        let ink = fade(look.c.foreground, 0.8);
        said(chat, format!("waiting/{}/context", q.id), context, app)
            .ink(ink)
            .render(app)
    });
    let inside = vec![
        row()
            .size(32.0, 32.0)
            .center()
            .child(question_glyph(look, 32.0).scale(1.18)),
        words,
        on_hover(app, &q.id, 1.0, buttons),
        age(look, &q.asked_at, state(app).now),
    ];
    let id = q.id.clone();
    let line =
        line(app, chat, &q.id, &q.text, inside, reply).on_press(move |app: &mut App, tx: &mut Tx| toggle(app, &id, tx));
    boxed(app, &q.id, line, below)
}

/// What an agent wrote, at the chat's size whatever the card's own is.
pub fn said(chat: &str, key: String, text: &str, app: &App) -> Markdown {
    Markdown::new(key, text).session(app, chat).paths(Paths::Found).joined()
}

/// One task: face, title, pull request and time, and what it needs under them.
/// Open, what its bot said of its last report.
fn task(app: &App, chat: &str, stall: &Stall) -> El {
    let look = app.look();
    let c = &look.c;
    let item = &stall.task.item;
    let id = stall.id();
    let need = need_line(stall);
    let offline = offline(app, stall);
    let mergeable = stall.pr.as_ref().filter(|_| stall.kind == Kind::Ready);
    let blocked = mergeable
        .filter(|_| !stall.checking)
        .and_then(|pr| merge::block(app, stall, pr));

    let small = TextStyle {
        size: 12.0,
        features: TNUM,
        ..type_::UI
    };
    let pr = stall.pr.as_ref().map(|pr| {
        let status = pr_status(pr);
        let ink = tone_ink(look, status.tone());
        let glyph = icons::PrMark::of(pr);
        let says = format!("Pull request #{} · {}", pr.number, status.label().to_lowercase());
        row()
            .key(format!("waiting/{id}/pr"))
            .items_center()
            .gap(2.0)
            .child(
                icon(glyph.glyph(), 14.0)
                    .icon_stroke_scale(0.75)
                    .color(ink)
                    .label(glyph.label()),
            )
            .child(swept(text(format!("#{}", pr.number))).font(small).color(ink))
            .help(says)
            .help_delay(TITLE_DELAY)
    });
    let to = ReplyRef {
        event_id: None,
        text: item.title.clone(),
        question_id: None,
        task_id: Some(id.into()),
        need: need.map(Into::into),
    };
    let reply = reply_with(chat, to);
    let answer = row().child(reply_button(format!("waiting/{id}/reply"), look, reply.clone()));
    let open = offline.is_none().then(|| open_task(app, id));
    let land = mergeable.and_then(|pr| match (stall.checking, &blocked) {
        (true, _) => Some(
            text("Checking…")
                .key(format!("waiting/{id}/checking"))
                .font(TextStyle {
                    size: 12.0,
                    ..type_::UI
                })
                .color(c.muted_foreground)
                .help("GitHub is checking whether this can merge")
                .help_delay(TITLE_DELAY),
        ),
        (false, None) => Some(merge::control(app, stall, pr)),
        (false, Some(_)) => None,
    });
    // Merge sits before the time, so the time ends every row.
    let actions = row()
        .items_center()
        .gap(8.0)
        // The button's own classes here, so its `transition-all` fades it.
        .child(on_hover(app, id, 1.0, answer).group_motion(TRANSITION, TRANSITION))
        .children(open.map(|open| on_hover(app, id, 0.5, open)))
        .children(land);
    let end = match &offline {
        Some(why) => {
            let known = format!("{why} · last known state");
            row()
                .key(format!("waiting/{id}/offline"))
                .role("img")
                .label(why.clone())
                .child(icon(&hero::SIGNAL_SLASH, 14.0).color(c.muted_foreground))
                .help(blocked.as_ref().map_or(known.clone(), |b| format!("{known}\n{b}")))
                .help_delay(TITLE_DELAY)
        }
        None => age(look, &item.modified, state(app).now),
    };
    let title = swept(text(one_line(&item.title)))
        .font(type_::UI)
        .color(c.foreground)
        .shrink()
        .truncate();
    let first = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(title)
        .children(pr)
        .child(row().grow(1.0).justify_end().child(actions))
        .child(end);
    let second = need.map(|need| {
        swept(text(need.to_string()))
            .font(type_::UI)
            .color(fade(c.foreground, 0.7))
            .truncate()
    });
    let mood = face_of(stall.task.busy, stall.task.asking, stall.task.unread);
    let inside = vec![
        Face::new(id, None).size(32.0).mood(mood).el(look),
        col().grow(1.0).min_w(0.0).child(first).children(second),
    ];
    let below = state(app).card.is_open(id).then(|| reply::draw(app, chat, stall));
    let down = offline.is_some();
    let to = id.to_string();
    let line = line(app, chat, id, &item.title, inside, reply).on_press(move |app: &mut App, tx: &mut Tx| {
        if is_mod(tx.mods()) && !down {
            let (id, alone) = (to.clone(), false);
            return app.act(Action::OpenTask { id, alone }, tx);
        }
        toggle(app, &to, tx);
    });
    // A plain click opens the bot's reply, so only ⌘ held says the task is next.
    let line = if down { line } else { prefetches(line, id, true) };
    boxed(app, id, line, below)
}

/// What the row does with ⌘ held, and a button for it.
fn open_task(app: &App, id: &str) -> El {
    let look = app.look();
    let c = &look.c;
    let to = id.to_string();
    let click = row()
        .h(20.0)
        .min_w(20.0)
        .px(4.0)
        .center()
        .radius(radius::SM)
        .fill(c.muted)
        .child(icon(&lucide::MOUSE_POINTER_CLICK, 12.0).color(c.muted_foreground));
    let held = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" };
    let width = ui_base::laid_width("waiting")
        .or(state(app).width)
        .unwrap_or(f32::INFINITY);
    let button = Button::new(format!("waiting/{id}/open")).name("Open task");
    let button = if width > WORDS_FROM {
        button.label("Open task")
    } else {
        button
    };
    let button = button
        .icon_end(&lucide::ARROW_UP_RIGHT, 1.0)
        .variant(Variant::Ghost)
        .size(Size::Xs)
        .muted()
        .build(look)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            let (id, alone) = (to.clone(), is_mod(tx.mods()));
            app.act(Action::OpenTask { id, alone }, tx);
        });
    // Hidden or not they hold their width, which would leave the title none.
    let hint = (width > HINT_FROM).then(|| row().items_center().gap(4.0).child(kbd(look, held)).child(click));
    row().items_center().gap(4.0).children(hint).child(button)
}

#[cfg(test)]
#[path = "card_tests.rs"]
mod tests;
