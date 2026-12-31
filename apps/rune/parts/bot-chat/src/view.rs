//! Draws the chat: its rows in one long list, then what follows them.

use std::borrow::Cow;
use std::rc::Rc;

use rune::growth::edge::NO_MASK;
use rune::{Curve, Easing, El, GrowthSpec, ScrollSpec, Spring, TextStyle, Transition, Tx, col, el, row, text};
use ui_base::dray_core::events::AgentEventPayload as P;
use ui_base::store::{Link, Load};
use ui_base::theme::fade;
use ui_base::turns::{Event, Item as Work, Transcript, draws_failure};
use ui_base::{App, Place, kit, radius, shell::COLUMN, type_};
use ui_pictures::Root;
use ui_talk::{Jump, Party, Said, said};

use crate::chat::{Chat, Line, chat, is_bubble};
use crate::items::{Item, Row, chat_time};
use crate::seek::{self, BAND, FADE};
use crate::tail::{self, Tail};
use crate::talk::{self, Edge, bot_by, bot_named};
use crate::{State, bubble, learned, scroll};

/// Between two things in the chat, and between two of the bot's replies in a row.
pub const GAP: f32 = 16.0;
const TIGHT: f32 = 6.0;

/// Whether the chat's server went away before it answered with the chat.
pub fn unreached(app: &App, id: &str) -> bool {
    let held = app.store.chats.get(id);
    app.store.link != Link::Up && held.is_some_and(|c| !matches!(c.load, Load::Ready))
}

/// The bot's chat in place of the transcript.
pub fn view(app: &App, id: &str) -> El {
    let look = app.look();
    let blank = || col().w_full().h_full().center();
    let Some(held) = app.store.chats.get(id) else {
        return blank();
    };
    match &held.load {
        Load::Ready => {}
        Load::Loading => return blank(),
        Load::Failed(why) => return blank().child(kit::empty(look, why.clone())),
    }
    let chat = chat(app, id);
    let after = chat.lines.last().and_then(|line| match line {
        Line::Row { row, .. } => Some(row),
        _ => None,
    });
    let tails = Rc::new(tail::tails(app, id, after));
    let band = app.part::<State>().and_then(|s| s.seek.band.clone());
    let band = band.and_then(|(task, going)| Some((seek::context(&chat, &task)?, going)));
    let count = chat.lines.len();
    let keys = (chat.clone(), tails.clone());
    let of = id.to_string();
    let root = Root::new(scroll::key(id));
    let near = root.clone();
    // Rows take their height at once, as a page does.
    let growth = GrowthSpec {
        spring: Spring::NONE,
        edge: NO_MASK,
    };
    // One selection, as the transcript's rows are.
    let list = col()
        .key("rows")
        .w_full()
        .growth(growth)
        .selection_group(true)
        .virtual_selection_skip_eager(true);
    let list = ui_markdown::copies_whole(list);
    let list = list.virtual_rows(
        count + tails.len(),
        60.0,
        move |app: &App, i| match keys.0.lines.get(i) {
            Some(line) => Cow::Owned(row_key(app, line)),
            None => keys.1[i - count].key(),
        },
        move |app: &App, i| {
            let gap = match chat.lines.get(i) {
                _ if i == 0 => 0.0,
                Some(Line::Row { tight: true, .. }) => TIGHT,
                _ => GAP,
            };
            let Some(line) = chat.lines.get(i) else {
                let tail = &tails[i - count];
                let gap = if i > 0 && matches!(tail, Tail::Saying { tight: true, .. }) {
                    TIGHT
                } else {
                    gap
                };
                let drawn = tail::draw(app, &of, tail, width(app, &of), &near);
                let drawn = drawn.map_or_else(el, |e| column(gap, e, None));
                return match tail {
                    Tail::Time(_) => drawn.no_scroll_anchor(),
                    _ => drawn,
                };
            };
            let band = band.as_ref().filter(|(lines, _)| lines.contains(&i));
            let tight = matches!(line, Line::Row { tight: true, .. });
            let band = band.map(|(lines, going)| {
                // React pulls a stacked reply up inside the padding its band is.
                let top = match i == lines.start {
                    true if tight => 2.0,
                    true => -BAND[1],
                    false => -gap,
                };
                lit(app, top, i == lines.start, i + 1 == lines.end, *going)
            });
            let drawn = column(gap, draw(app, &of, &chat, line, &near), band);
            match line {
                Line::Row { .. } => drawn,
                // Either may be gone on the way back, and with it the place kept.
                Line::Time { .. } | Line::New => drawn.no_scroll_anchor(),
            }
        },
    );
    let (mounted, moved) = (id.to_string(), id.to_string());
    let gutter = app.part::<State>().map_or(0.0, |s| s.scroll.gutter(id));
    let scroller = col()
        .key(scroll::key(id))
        .scroll(ScrollSpec::stick_bottom())
        .w_full()
        .h_full()
        .min_h(0.0)
        .py(scroll::PAD)
        .pr(gutter)
        .child(list)
        .on_mount(move |app: &mut App, tx: &mut Tx| {
            scroll::shown(app, &mounted, tx);
            ui_talk::ask_commands(app, &mounted);
            tail::hold_cards(app);
        })
        .on_layout_tx(|app: &mut App, [_, _, w, _], tx: &mut Tx| {
            let scroll = &mut app.part_mut::<State>().scroll;
            if scroll.width == w {
                tx.live_only();
            }
            scroll.width = w;
        })
        .on_scroll_offset_state(move |app: &mut App, pos, tx| scroll::moved(app, &moved, pos, tx));
    // The pane, since a scroller takes one layout handler and has its own.
    let pane = ui_pictures::watch_scroller(col(), &root);
    pane.key(format!("pane-{id}"))
        // Rune eases what appears, goes or moves. A page does none of it.
        .transition(Transition::none())
        .instant_changes()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(look.scroll_bar().fill_viewport(scroller))
        .children(scroll::button(app, id))
}

/// What the row of `line` is called.
pub fn row_key(app: &App, line: &Line) -> String {
    match line {
        Line::Row { key, .. } => named(app, key).unwrap_or(key).to_string(),
        _ => line.key(),
    }
}

/// The name the message `event` keeps from when it was written.
fn named<'a>(app: &'a App, event: &str) -> Option<&'a str> {
    app.part::<State>()?.landing.name(event)
}

/// The reading column's width in the pane as it is now.
fn width(app: &App, id: &str) -> f32 {
    let laid = ui_base::laid_width(&scroll::key(id));
    app.part::<State>().map_or(COLUMN - 48.0, |s| s.scroll.column(id, laid))
}

/// One line, centred in the reading column under its gap, over its `band`.
fn column(gap: f32, e: El, band: Option<El>) -> El {
    let line = col().w_full().max_w(COLUMN - 48.0).items_start();
    row()
        .w_full()
        .justify_center()
        .px(24.0)
        .pt(gap)
        .transition(Transition::none())
        .child(line.children(band).child(e))
}

/// The band behind one line of the reply a task's pick jumped to: together they
/// draw one block, its corners round at the `first` and the `last`.
fn lit(app: &App, top: f32, first: bool, last: bool, going: bool) -> El {
    let [across, over] = BAND;
    let bottom = if last { -over } else { 0.0 };
    let corner = |on: bool| if on { radius::XL } else { 0.0 };
    let (above, below) = (corner(first), corner(last));
    let fades = Curve::tween(FADE, Easing::cubic(0.4, 0.0, 0.2, 1.0));
    el().key("lit")
        .animated_changes()
        .pin(Some(-across), Some(top), Some(-across), Some(bottom))
        .corners([above, above, below, below])
        .fill(fade(app.look().var("--accent-command"), 0.12))
        .inert()
        .a11y_hidden()
        .transition(Transition::opacity())
        .transition_motion(fades, fades)
        .opacity(if going { 0.0 } else { 1.0 })
        .opacity_motion(fades)
}

/// When what follows was said, centred and quiet.
pub fn time_label(app: &App, at: &str) -> El {
    const SMALL: TextStyle = TextStyle::new(12.0, 400.0).lh(18.0);
    let words = text(chat_time(at, app.now))
        .font(SMALL)
        .selectable(true)
        .copy_breaks(2, 2);
    row()
        .w_full()
        .justify_center()
        .pt(8.0)
        .child(words.color(fade(app.look().c.muted_foreground, 0.7)))
}

/// Where the replies the reader has not seen begin, as a messenger marks it.
fn new_divider(app: &App) -> El {
    const NEW: TextStyle = TextStyle {
        tracking: 0.025 * 11.0,
        ..TextStyle::new(11.0, 500.0).lh(type_::line(16.5))
    };
    let c = &app.look().c;
    let rule = || el().h(1.0).grow(1.0).fill(c.border);
    row()
        .w_full()
        .role("separator")
        .label("New messages")
        .gap(12.0)
        .items_center()
        .child(rule())
        .child(text("NEW").font(NEW).color(c.muted_foreground).selectable(true))
        .child(rule())
}

fn draw(app: &App, session: &str, chat: &Chat, line: &Line, root: &Root) -> El {
    let row = match line {
        Line::New => return new_divider(app),
        Line::Time { at, .. } => return time_label(app, at),
        Line::Row { row, .. } => row,
    };
    let item = match row {
        Row::Talk { key, items } => return talk::talk(app, key, items),
        Row::Learned { key, items } => return learned::learned_run(app, key, items),
        Row::Started { key, items } => return talk::started_run(app, key, items),
        Row::Routine { items, .. } => return talk::routine(app, items).unwrap_or_else(el),
        Row::One(item) => item,
    };
    let column = width(app, session);
    let jump: Jump = {
        let of = session.to_string();
        Rc::new(move |app: &mut App, to: &str, tx: &mut Tx| {
            seek::start(app, &of, seek::For::Message(to.into()), tx);
        })
    };
    let several = |lines: Vec<El>| col().w_full().gap(GAP).children(lines);
    match item {
        Item::Learned { .. } => learned::learned(app, item, true).unwrap_or_else(el),
        Item::BotMessage { event, bot_id, title } => {
            let reply = matches!(&event.payload, P::UserMessage { from: Some(from), .. } if from.reply == Some(true));
            let verb = if reply { "Reply from" } else { "Message from" };
            let from = Party::new(bot_id, title);
            let named = talk::bot(app, verb, Edge::Theirs, bot_by(app, bot_id), from);
            // The quote is left out: the line above is all it says of who and why.
            let words = Said::of(event, session, column).map(|of| Said {
                reply_to: None,
                cwd: None,
                root: Some(root),
                ..of.unnamed()
            });
            several([named].into_iter().chain(words.map(|of| said(app, &of))).collect())
        }
        Item::BotSent { bot, bot_id, .. } => {
            let to = match bot_id {
                Some(id) => bot_by(app, id),
                None => bot_named(app, bot),
            };
            talk::bot(app, "Messaged", Edge::Ours, to, Party::new(bot, bot))
        }
        Item::Task { .. } => talk::started(app, item).unwrap_or_else(el),
        Item::User { event, reaction } => {
            let of = Said::of(event, session, column).map(|of| Said {
                reaction: reaction.as_deref(),
                jump: Some(jump),
                root: Some(root),
                ..of
            });
            of.map_or_else(el, |of| said(app, &of))
        }
        // Passed back to the bot that asked, so not said to the reader: the
        // line alone, the words left to the other bot's chat.
        Item::Assistant { replied_to, .. } if !is_bubble(row) => {
            let to = replied_to.iter().map(|to| {
                let fallback = Party::new(&to.bot_id, &to.title);
                let line = talk::bot(app, "Replied to", Edge::Ours, bot_by(app, &to.bot_id), fallback);
                line.key(to.bot_id.clone())
            });
            several(to.collect())
        }
        Item::Assistant { event, .. } => {
            let mine = chat.mine.get(&event.id).map(String::as_str);
            bubble::message(app, session, event, mine, column).unwrap_or_else(el)
        }
        Item::Notice(event) | Item::Card(event) => notice(app, session, event),
        // A run is a row of its own, and a report is in none.
        Item::Sent { .. } | Item::Report { .. } | Item::Routine { .. } => el(),
    }
}

/// An event drawn as the transcript draws it: an error, a failed turn, a card.
fn notice(app: &App, session: &str, event: &Event) -> El {
    if draws_failure(event) {
        let why = match &event.payload {
            P::TurnCompleted { final_text, .. } => final_text.as_deref().map(str::trim),
            _ => None,
        };
        let why = why.filter(|t| !t.is_empty()).unwrap_or("Turn failed");
        return text(why.to_string())
            .font(type_::CHAT)
            .color(app.look().c.destructive)
            .wrap_anywhere()
            .selectable(true);
    }
    // Its own session, whose log the server finds the card in.
    let card = app.draw(Place::Row(&event.session_id, event));
    let drawn = card.or_else(|| {
        let turns = app.transcript(session)?;
        words(app, session, &turns, event)
    });
    drawn.unwrap_or_else(el)
}

fn words(app: &App, session: &str, turns: &Transcript, event: &Event) -> Option<El> {
    app.draw(Place::Work(session, turns, &Work::Event(event.clone())))
}
