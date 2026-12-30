//! The bots' inbox: a face, a name and the last thing said, one row a bot, in
//! the order the reader dragged them into (`BotList`, `BotRow`, `lib/bots.ts`).

use std::collections::BTreeMap;

use rune::{Color, Drag, El, Phase, Side, TextStyle, Tx, col, el, icon, oklch, row, text};
use ui_base::dray_core::bots::{Bot, BotPreview};
use ui_base::dray_core::store::SessionStatus;
use ui_base::icons::hero;
use ui_base::kit::{At, Item, Menu, TRANSITION, shadows};
use ui_base::store::time::relative;
use ui_base::store::{Read, Store, in_order, one_line, server_of_path};
use ui_base::theme::{Palette, Theme};
use ui_base::{Action, App, Page, Value, faces, fade, json, radius, type_};

use crate::{State, fades, keycap, pressable, state};

const FACE: f32 = 32.0;
const ROW: f32 = 44.0;
const GAP: f32 = 1.0;
/// A row and the gap to the next.
const STEP: f32 = ROW + GAP;
/// Travel before a press is a drag.
const DEAD_ZONE: f32 = 4.0;
const GLIDE: rune::Anim = rune::Anim::new(rune::Curve::tween(0.15, rune::Easing::cubic(0.0, 0.0, 0.2, 1.0)));

/// A bot row in hand.
#[derive(Clone, Debug)]
pub struct Held {
    from: usize,
    to: usize,
    /// How far it has come from where it sat.
    d: f32,
    /// The list as it was when the drag began, which a drop is judged against.
    ids: Vec<String>,
}

/// Where row `from` of `n` sits once the pointer has gone `raw` points: the
/// place a drop gives it, and how far it is drawn from its own.
fn carried(n: usize, from: usize, raw: f32) -> (usize, f32) {
    let top = |i: usize| i as f32 * STEP;
    let mid = |i: usize| top(i) + ROW / 2.0;
    // Held inside the list, so it cannot be dragged off into nothing.
    let d = raw.clamp(-top(from), top(n - 1) - top(from));
    // Its leading edge crossing a neighbour's middle is past the neighbour. Its
    // own middle never could be: the clamp stops it on the end rows' middles.
    let (lead, trail) = (top(from) + d, top(from) + ROW + d);
    let mut to = from;
    while to + 1 < n && trail > mid(to + 1) {
        to += 1;
    }
    while to > 0 && lead < mid(to - 1) {
        to -= 1;
    }
    (to, d)
}

/// How far row `i` is drawn from its place while `held` is in hand.
fn offset(held: &Held, i: usize) -> f32 {
    let (from, to) = (held.from, held.to);
    if i == from {
        held.d
    } else if from < i && i <= to {
        -STEP
    } else if to <= i && i < from {
        STEP
    } else {
        0.0
    }
}

/// Every bot's place once `bot` sits at `to` among those `shown`. One the space
/// hides keeps the place it has.
fn places_after_move(ids: &[&str], shown: &[&str], bot: &str, to: usize) -> Vec<(String, i64)> {
    let mut next: Vec<&str> = shown.iter().copied().filter(|id| *id != bot).collect();
    next.insert(to.min(next.len()), bot);
    let mut next = next.into_iter();
    let ids = ids.iter().filter_map(|id| match shown.contains(id) {
        true => next.next(),
        false => Some(*id),
    });
    ids.zip(0..).map(|(id, at)| (id.to_string(), at)).collect()
}

/// Moves a bot and tells its server where the ones that moved sit now. Drawn at
/// once; a server that refuses is read again, which puts them back.
fn move_bot(app: &mut App, bot: &str, to: usize) {
    let ids: Vec<&str> = app.store.bots.iter().map(|b| b.id.as_str()).collect();
    let shown: Vec<&str> = app.bots_here().iter().map(|b| b.id.as_str()).collect();
    let mut moved: BTreeMap<String, serde_json::Map<String, Value>> = BTreeMap::new();
    for (id, at) in places_after_move(&ids, &shown, bot, to) {
        let held = app.store.bots.iter_mut().find(|b| b.id == id && b.order != Some(at));
        if let Some(bot) = held {
            bot.order = Some(at);
            let there = moved.entry(server_of_path(&bot.path).to_string()).or_default();
            there.insert(id, at.into());
        }
    }
    in_order(&mut app.store.bots);
    app.store.list_version += 1;
    if moved.is_empty() {
        return;
    }
    // Each machine keeps the places of its own.
    app.part_mut::<State>().placing = moved.len();
    for (server, places) in moved {
        app.call_to(
            Some(&server),
            "set_bot_order",
            json!({ "places": places }),
            |app, reply, _| {
                app.part_mut::<State>().placing -= 1;
                if reply.is_err() {
                    app.read(Read::Bots);
                }
            },
        );
    }
}

fn drag(app: &mut App, from: usize, drag: &mut Drag, tx: &mut Tx) {
    let ids: Vec<String> = app.bots_here().iter().map(|b| b.id.clone()).collect();
    let state = app.part_mut::<State>();
    match drag.phase {
        Phase::Down => state.dropped = false,
        Phase::Move => {
            // Not while the last drop is still being written: a move measured
            // against an unconfirmed order lands wrong if that write fails.
            if state.placing > 0 || (state.held.is_none() && drag.dy.abs() < DEAD_ZONE) {
                return;
            }
            let (to, d) = carried(ids.len(), from, drag.dy);
            let held = state.held.get_or_insert(Held { from, to, d, ids });
            (held.to, held.d) = (to, d);
            // The rows making room glide; the one in hand holds itself still.
            tx.animated();
        }
        Phase::Up => {
            let Some(held) = state.held.take() else { return };
            state.dropped = true;
            tx.instant();
            // A cancelled gesture is no drop, and a list that changed under the
            // drag no longer matches its places.
            if !drag.cancelled() && held.ids == ids && held.to != held.from {
                move_bot(app, &ids[held.from], held.to);
            }
        }
    }
}

/// The messages a bot's chat opens on before it has a session. A server from
/// before the greeting sends the welcome alone.
fn greeting_of(bot: &Bot) -> &[String] {
    if bot.greeting.is_empty() {
        bot.welcome.as_slice()
    } else {
        &bot.greeting
    }
}

/// One line of a reply for an inbox row: markdown marks and line breaks out.
fn preview_line(said: &str) -> String {
    // Fences go whole; one never closed stays.
    let mut open = said;
    let mut plain = String::with_capacity(said.len());
    while let Some((before, rest)) = open.split_once("```") {
        let Some((_, after)) = rest.split_once("```") else {
            break;
        };
        plain.push_str(before);
        plain.push(' ');
        open = after;
    }
    plain.push_str(open);
    let lines: Vec<&str> = plain.lines().map(unmarked).collect();
    // Underscores stay: `parse_args` is a name, and agents bold with `*`.
    let plain = unlinked(&lines.join("\n").replace(['*', '`'], ""));
    one_line(&plain)
}

/// A line without the heading and quote marks it opens on: `#908` is a PR.
fn unmarked(line: &str) -> &str {
    let mut line = line.trim_start();
    loop {
        let hashes = line.len() - line.trim_start_matches('#').len();
        let rest = &line[hashes..];
        line = if (1..=6).contains(&hashes) && rest.starts_with(char::is_whitespace) {
            rest.trim_start()
        } else if let Some(rest) = line.strip_prefix('>') {
            rest.trim_start()
        } else {
            return line;
        };
    }
}

/// `[words](link)` as its words.
fn unlinked(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find('[') {
        let (before, from) = rest.split_at(at);
        let link = from[1..].split_once(']').and_then(|(words, after)| {
            let after = after.strip_prefix('(')?.split_once(')')?.1;
            Some((words, after))
        });
        out.push_str(before);
        match link {
            Some((words, after)) => {
                out.push_str(words);
                rest = after;
            }
            None => {
                out.push('[');
                rest = &from[1..];
            }
        }
    }
    out + rest
}

/// What a row's face carries in its corner. Unread with no reply counted, its
/// last act a reaction or a silent turn, is a dot: the count's own badge with
/// no number read as an alert (#2041).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Badge {
    Asking,
    Count(u32),
    Unread,
}

fn badge_of(asking: bool, unread: bool, replies: u32) -> Option<Badge> {
    if asking {
        return Some(Badge::Asking);
    }
    unread.then_some(if replies > 0 {
        Badge::Count(replies)
    } else {
        Badge::Unread
    })
}

/// Whether `session` is a bot's chat or anything one started, at any depth.
/// Bounded, so an index pointing a session at its own ancestor costs a wrong
/// answer rather than a hang.
pub fn in_tree(store: &Store, session: &str) -> bool {
    let mut at = store.session(session);
    for _ in 0..8 {
        let Some(item) = at else { return false };
        if store.bot_at(&item.cwd).is_some() {
            return true;
        }
        // A settled or deleted parent is not held: the adoption bridges it.
        let up = |id: &Option<String>| id.as_deref().and_then(|id| store.session(id));
        at = up(&item.parent_session_id).or_else(|| up(&item.adopted_by));
    }
    false
}

pub fn bots(app: &App) -> Option<El> {
    let bots = app.bots_here();
    if bots.is_empty() {
        return None;
    }
    let rows = bots.into_iter().enumerate();
    Some(
        col()
            .key("bots")
            .px(8.0)
            .pt(16.0)
            .gap(GAP)
            .children(rows.map(|(i, bot)| bot_row(app, bot, i))),
    )
}

fn bot_row(app: &App, bot: &Bot, i: usize) -> El {
    let look = app.look();
    let rail = app.rail();
    let nav = &app.nav;
    let chat = app.store.bot_session(bot);
    let id = chat.map(|s| s.session_id.as_str());
    let offline = crate::row::offline(app, &bot.path);
    let status = id.map(|id| app.store.status_of(id)).unwrap_or_default();
    let asking = id.is_some_and(|id| app.store.asking_below(id));
    let unread = id.is_some_and(|id| app.store.unread(id));
    let preview = id.and_then(|id| app.store.previews.get(id));
    let active = match nav.main() {
        Page::Task => id.is_some() && app.row_owner().as_deref() == id,
        Page::NewTask => nav.new_bot.as_ref() == Some(&bot.id),
        _ => false,
    };
    let held = state(app).held.as_ref();
    let in_hand = held.is_some_and(|h| h.from == i);
    let digit = id.and_then(|id| app.jump_digit(id));

    let mood = match (status, asking) {
        (SessionStatus::InProgress, _) => faces::Mood::Working,
        (_, true) => faces::Mood::Alive(0.5),
        _ if unread => faces::Mood::Alive(0.0),
        _ => faces::Mood::Idle,
    };
    let badge = badge_of(asking, unread, preview.map_or(0, |p| p.replies));
    let mut face = face(look, bot, mood, badge);
    if let Some(digit) = digit.as_ref().filter(|_| rail) {
        face = face.child(
            row()
                .absolute(0.0, 0.0)
                .size(FACE, FACE)
                .center()
                .child(keycap(look, digit)),
        );
    }

    let accent = look.sidebar_selected();
    let mut e = row()
        .key(format!("bot/{}", bot.id))
        .role("button")
        .label(bot.name.clone())
        .h(ROW)
        .w_full()
        .items_center()
        .radius(radius::MD)
        .cursor(if in_hand {
            rune::Cursor::Grabbing
        } else {
            rune::Cursor::Pointer
        })
        .child(face);
    e = if rail {
        e.justify_center().px(4.0)
    } else {
        let when = chat.map(|s| relative(&s.modified, app.now));
        let trail = trail(look, offline, when, digit.as_deref());
        e.pl(4.0).pr(5.0).gap(8.0).child(fades(
            app,
            words(look, bot, unread, trail, glimpse(bot, chat.is_some(), preview)),
        ))
    };
    e = if active || in_hand {
        e.fill(accent)
    } else {
        e.hover_fill(fade(accent, 0.5)).hover_motion(TRANSITION, TRANSITION)
    };
    if offline.is_some() {
        e = e.layer_opacity(0.5);
    }
    if let Some(held) = held {
        e = e.offset(0.0, offset(held, i));
        e = if in_hand {
            // Filled and lifted, or it draws its text over the rows it passes.
            shadows(e, look.shadow("--shadow-button")).raise().instant_changes()
        } else {
            // Out of the way of the one in hand.
            ui_base::kit::moves(e).offset_motion(GLIDE)
        };
    }
    if rail && held.is_none() {
        e = e.help(bot.name.clone()).help_side(Side::Right);
    }

    let warm = id.filter(|_| offline.is_none()).map(str::to_string);
    let (press, about) = (bot.id.clone(), bot.id.clone());
    pressable(app, e)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            let state = app.part_mut::<State>();
            if !std::mem::take(&mut state.dropped) && state.held.is_none() {
                app.act(Action::OpenBot(press.clone()), tx);
            }
        })
        // A press that slips opens the bot all the same, unless it became a drag.
        .click_slop(f32::MAX)
        .on_drag(move |app: &mut App, d: &mut Drag, tx: &mut Tx| drag(app, i, d, tx))
        .on_hover_change(move |app: &mut App, on: bool, _: &mut Tx| {
            if let Some(id) = &warm {
                app.hovers(id, on);
            }
        })
        .on_secondary_press(move |app: &mut App, at: rune::PointerPress, _: &mut Tx| {
            app.open_menu(format!("bot/{about}"), At::Point(at.x, at.y));
        })
}

/// The bot's face with its badge in a hole cut out of it: a ring would need a
/// colour to be, and there is none on glass.
fn face(look: &Theme, bot: &Bot, mood: faces::Mood, badge: Option<Badge>) -> El {
    let c = &look.c;
    let avatar = faces::Avatar::of(bot);
    let face = faces::Face::new(&bot.id, Some(&avatar)).size(FACE).mood(mood).el(look);
    let holder = el().size(FACE, FACE);
    let Some(badge) = badge else { return holder.child(face) };
    // Dray's own palette marks unread in its own colours; the others in ink.
    let (fill, ink) = match (look.palette, look.dark) {
        (Palette::Default, false) => (c.accent_add, Color::WHITE),
        (Palette::Default, true) => (oklch(0.55, 0.2, 25.0), Color::WHITE),
        _ => (c.foreground, c.background),
    };
    let (size, fill, name) = match badge {
        Badge::Asking => (10.0, c.accent_command, "Waiting for you".to_string()),
        Badge::Count(n) => (16.0, fill, format!("{n} unread")),
        Badge::Unread => (10.0, fill, "Unread".into()),
    };
    let count = match badge {
        Badge::Count(n) => Some(n),
        _ => None,
    };
    let font = TextStyle {
        size: 10.0,
        line_height: size,
        features: "'tnum' 1",
        ..type_::semibold(type_::TINY)
    };
    let centre = FACE + 2.0 - size / 2.0;
    let dot = row()
        .size(size, size)
        .center()
        .radius(size / 2.0)
        .fill(fill)
        .role("img")
        .label(name)
        .children(count.map(|n| text(n.to_string()).font(font).color(ink)));
    let hole = face.cutout_circle([centre, centre], size / 2.0 + 1.5, size / 2.0 + 2.0);
    holder
        .child(hole)
        .child(dot.absolute(centre - size / 2.0, centre - size / 2.0))
}

/// What the row says was last said. A server that words the line sends it
/// plain: cleaning it again would eat the reader's own `*`.
fn glimpse(bot: &Bot, chats: bool, preview: Option<&BotPreview>) -> Option<String> {
    let said = preview.and_then(|p| Some((p.text.as_deref()?, p.plain)));
    match said.filter(|(said, _)| !said.is_empty()) {
        Some((said, true)) => Some(said.into()),
        Some((said, false)) => Some(preview_line(said)),
        None if chats => None,
        None => greeting_of(bot).last().map(|line| preview_line(line)),
    }
    .filter(|line| !line.is_empty())
}

/// The time, or why there is none, with the jump digit laid over it: the keycap
/// is wider and taller, and swapping them moved the whole row.
fn trail(look: &Theme, offline: Option<&str>, when: Option<String>, digit: Option<&str>) -> Option<El> {
    let c = &look.c;
    let mark = if let Some(why) = offline {
        let glyph = icon(&hero::SIGNAL_SLASH, 14.0).color(c.muted_foreground);
        Some(row().self_center().child(glyph).role("img").label(why).help(why))
    } else {
        let font = TextStyle {
            features: "'tnum' 1",
            ..type_::TINY
        };
        when.map(|when| text(when).font(font).color(fade(c.muted_foreground, 0.7)))
    };
    let Some(digit) = digit else { return mark };
    let cap = keycap(look, digit).pin(None, Some((type_::UI.line_height - 20.0) / 2.0), Some(0.0), None);
    Some(row().self_stretch().children(mark.map(|m| m.opacity(0.0))).child(cap))
}

fn words(look: &Theme, bot: &Bot, unread: bool, trail: Option<El>, said: Option<String>) -> El {
    let c = &look.c;
    let name = if unread { type_::medium(type_::UI) } else { type_::UI };
    let name = text(bot.name.clone())
        .font(name)
        .color(c.foreground)
        .truncate()
        .grow(1.0);
    let head = row().w_full().gap(8.0).items_baseline().child(name).children(trail);
    let said = said.map(|line| text(line).font(type_::UI).color(fade(c.foreground, 0.7)).truncate());
    col().grow(1.0).min_w(0.0).child(head).children(said)
}

/// The open bot's right-click menu.
pub fn float(app: &App) {
    let Some(open) = &app.menu else { return };
    let Some(id) = open.id.strip_prefix("bot/") else { return };
    let (edit, delete) = (id.to_string(), id.to_string());
    let entries = vec![
        Item::new("Edit…")
            .on_select(move |app: &mut App, tx| app.act(Action::EditBot(edit.clone()), tx))
            .into(),
        Item::new("Delete bot…")
            .danger()
            .on_select(move |app: &mut App, tx| app.act(Action::DeleteBot(delete.clone()), tx))
            .into(),
    ];
    let menu = Menu::new(open.id.clone(), open.at.clone(), entries)
        .width(176.0)
        .ui_text();
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_base::Value;
    use ui_base::store::fixture::session_json;

    fn bot(more: Value) -> Bot {
        let mut bot = json!({ "id": "b", "name": "Ops", "path": "/h/bots/b", "created": "" });
        bot.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        serde_json::from_value(bot).unwrap()
    }

    #[test]
    fn badge_counts_unread_replies() {
        assert_eq!(badge_of(false, true, 3), Some(Badge::Count(3)));
    }

    /// #2041.
    #[test]
    fn badge_is_a_dot_never_an_empty_count() {
        assert_eq!(badge_of(false, true, 0), Some(Badge::Unread));
    }

    #[test]
    fn badge_puts_waiting_on_you_over_unread_and_nothing_on_a_read_row() {
        assert_eq!(badge_of(true, true, 2), Some(Badge::Asking));
        assert_eq!(badge_of(false, false, 2), None);
    }

    #[test]
    fn greeting_is_the_servers_else_an_older_ones_welcome_alone() {
        let asks = json!(["Hi!", "What should I call you?"]);
        let both = bot(json!({ "welcome": "old", "greeting": asks }));
        assert_eq!(greeting_of(&both), ["Hi!", "What should I call you?"]);
        assert_eq!(greeting_of(&bot(json!({ "welcome": "Hi Yogesh!" }))), ["Hi Yogesh!"]);
        assert!(greeting_of(&bot(json!({}))).is_empty());
    }

    #[test]
    fn preview_flattens_a_reply_to_one_plain_line() {
        let said = "**Done.** See [the PR](https://x/1).\n\n```sh\nls\n```\nNext?";
        assert_eq!(preview_line(said), "Done. See the PR. Next?");
    }

    #[test]
    fn preview_drops_heading_marks_and_keeps_a_pr_number() {
        assert_eq!(preview_line("## Status\n> Opened #908."), "Status Opened #908.");
        assert_eq!(preview_line("#917 conflicts with main."), "#917 conflicts with main.");
        assert_eq!(preview_line("Both changed `parse_args`."), "Both changed parse_args.");
        assert_eq!(preview_line("[ ] not a link [really]"), "[ ] not a link [really]");
    }

    #[test]
    fn a_plain_line_is_drawn_as_the_server_worded_it() {
        let said = |plain: bool| {
            let preview = json!({ "text": "2 * 3 = 6", "replies": 1, "plain": plain });
            glimpse(&bot(json!({})), true, Some(&serde_json::from_value(preview).unwrap()))
        };
        assert_eq!(said(true).unwrap(), "2 * 3 = 6");
        assert_eq!(said(false).unwrap(), "2 3 = 6");
        let greets = bot(json!({ "greeting": ["Hi", "Your name?"] }));
        assert_eq!(glimpse(&greets, false, None).unwrap(), "Your name?");
        assert_eq!(glimpse(&greets, true, None), None);
    }

    fn tree(items: Value) -> Store {
        let mut store = Store::default();
        store.bots = vec![bot(json!({}))];
        store.land_sessions(items);
        store
    }

    fn item(id: &str, more: Value) -> Value {
        session_json(id, id, "2026-11-01T00:00:00Z", more)
    }

    #[test]
    fn a_bots_tree_is_its_chat_and_everything_under_it() {
        let store = tree(json!([
            item("chat", json!({ "cwd": "/h/bots/b" })),
            item("child", json!({ "cwd": "/repo/wt", "parentSessionId": "chat" })),
            item("grand", json!({ "cwd": "/repo/wt2", "parentSessionId": "child" })),
            item("other", json!({ "cwd": "/repo" })),
        ]));
        assert!(in_tree(&store, "grand"));
        assert!(!in_tree(&store, "other"));
    }

    #[test]
    fn a_bots_tree_crosses_a_settled_parent_through_the_adoption() {
        let store = tree(json!([
            item("chat", json!({ "cwd": "/h/bots/b" })),
            item(
                "sub",
                json!({ "cwd": "/repo/wt2", "parentSessionId": "settled", "adoptedBy": "chat" })
            ),
        ]));
        assert!(in_tree(&store, "sub"));
    }

    #[test]
    fn a_session_under_itself_ends_the_climb() {
        let store = tree(json!([item("loop", json!({ "parentSessionId": "loop" }))]));
        assert!(!in_tree(&store, "loop"));
    }

    #[test]
    fn every_bot_has_its_place_after_a_move() {
        let ids = ["a", "b", "c"];
        let after = |bot, to| {
            let places = places_after_move(&ids, &ids, bot, to);
            places
                .into_iter()
                .map(|(id, at)| format!("{id}{at}"))
                .collect::<Vec<_>>()
        };
        assert_eq!(after("c", 0), ["c0", "a1", "b2"]);
        assert_eq!(after("a", 2), ["b0", "c1", "a2"]);
    }

    #[test]
    fn a_held_row_passes_a_neighbour_at_its_middle_and_stays_in_the_list() {
        assert_eq!(carried(3, 0, 20.0), (0, 20.0));
        assert_eq!(carried(3, 0, 24.0), (1, 24.0));
        assert_eq!(carried(3, 0, 500.0), (2, 90.0));
        assert_eq!(carried(3, 2, -500.0), (0, -90.0));
        assert_eq!(carried(1, 0, 60.0), (0, 0.0));
        let held = Held {
            from: 0,
            to: 1,
            d: 30.0,
            ids: Vec::new(),
        };
        assert_eq!([0, 1, 2].map(|i| offset(&held, i)), [30.0, -STEP, 0.0]);
        let back = Held { from: 2, to: 1, ..held };
        assert_eq!([0, 1, 2].map(|i| offset(&back, i)), [0.0, STEP, 30.0]);
    }

    fn placed(order: &[i64]) -> App {
        let mut app = App::with_parts(&[&crate::Sidebar]);
        let list = order.iter().enumerate().map(|(i, at)| {
            json!({ "id": format!("b{i}"), "name": "B", "path": format!("/b/{i}"), "created": "", "order": at })
        });
        app.store.land_bots(list.collect());
        app
    }

    #[test]
    fn a_drop_in_a_space_leaves_the_bots_it_hides_where_they_are() {
        let mut app = placed(&[0, 1, 2, 3]);
        app.answers(&[("set_bot_order", json!(null))]);
        for bot in &mut app.store.bots {
            bot.space = (bot.id != "b1").then(|| "Work".into());
        }
        app.prefs.set("ade.spaces", json!(["Work"]));
        app.prefs.set("ade.space", "Work");
        move_bot(&mut app, "b3", 0);
        let ids: Vec<_> = app.store.bots.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["b3", "b1", "b0", "b2"]);
    }

    #[test]
    fn a_drop_is_drawn_at_once_and_a_refusal_reads_the_bots_again() {
        let mut app = placed(&[0, 1, 2]);
        app.answers(&[("set_bot_order", json!(null))]);
        move_bot(&mut app, "b2", 0);
        let ids = |app: &App| app.store.bots.iter().map(|b| b.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&app), ["b2", "b0", "b1"]);
        assert_eq!(state(&app).placing, 0);
        // No answer for the order: it fails, and the list read back wins.
        let mut app = placed(&[0, 1]);
        app.answers(&[(
            "list_bots",
            json!([{ "id": "kept", "name": "K", "path": "/k", "created": "" }]),
        )]);
        move_bot(&mut app, "b1", 0);
        assert_eq!(ids(&app), ["kept"]);
    }

    #[test]
    fn each_machine_is_sent_the_places_of_its_own_bots() {
        use std::sync::{Arc, Mutex};
        use ui_base::store::servers::Remote;
        let mut app = App::with_parts(&[&crate::Sidebar]);
        let bot =
            |id: &str, path: &str, at: i64| json!({ "id": id, "name": id, "path": path, "created": "", "order": at });
        let remotes = [("box".to_string(), Remote::default())];
        app.store.set_remotes(remotes.into());
        app.store.land_bots(json!([bot("here", "/b/here", 0)]));
        app.store
            .land_bots_of("box", json!([bot("there", "dray://box/b/there", 1)]));
        let sent = Arc::new(Mutex::new(Vec::new()));
        let (near, far) = (sent.clone(), sent.clone());
        app.answer_with(&["set_bot_order"], move |_, args| {
            near.lock().unwrap().push(("local".to_string(), args["places"].clone()));
            Ok(Value::Null)
        });
        app.answer_elsewhere(move |server, _, args| {
            far.lock().unwrap().push((server.to_string(), args["places"].clone()));
            Ok(Value::Null)
        });
        move_bot(&mut app, "there", 0);
        let mut sent = sent.lock().unwrap().clone();
        sent.sort_by_key(|(server, _)| server.clone());
        assert_eq!(
            sent,
            [
                ("box".to_string(), json!({ "there": 0 })),
                ("local".to_string(), json!({ "here": 1 })),
            ]
        );
    }
}
