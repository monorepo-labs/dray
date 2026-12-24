//! The lines that name who the bot talked to: its tasks and the other bots
//! (`TalkLine`, `BotLine`, `StartedLine`).

use rune::{El, Tx, col, row, text};
use ui_base::dray_core::bots::Bot;
use ui_base::theme::fade;
use ui_base::{Action, App, is_mod, type_};
use ui_talk::{Party, party_chip};

use crate::State;
use crate::chat::task_of;
use crate::items::Item;

/// Which edge a line stands at. What came in is on the reader's side, where a
/// relayed message lands.
#[derive(Clone, Copy, PartialEq)]
pub enum Edge {
    Ours,
    Theirs,
}

fn line(app: &App, verb: Option<&str>, edge: Edge, chip: El) -> El {
    let verb = verb.map(|verb| {
        text(verb.to_string())
            .font(type_::UI)
            .color(app.look().c.muted_foreground)
            .selectable(true)
            .shrink_by(0.0)
    });
    let e = row().max_w_full().gap(2.0).items_center().children(verb).child(chip);
    match edge {
        Edge::Ours => e.self_start(),
        Edge::Theirs => e.self_end(),
    }
}

/// ⌘ held goes to the task alone, rather than opening it as a tab.
fn open_task(app: &mut App, id: &str, tx: &mut Tx) {
    let alone = is_mod(tx.mods());
    app.act(Action::OpenTask { id: id.into(), alone }, tx);
}

/// A task the bot started: a line naming it, which opens it. Whether it is
/// still working is the Tasks tab's to say.
pub fn started(app: &App, session: &str, title: Option<&str>) -> El {
    let held = task_of(app, session).map(|(_, title)| title);
    let title = held.or(title.map(String::from)).unwrap_or_else(|| "Task".into());
    let of = session.to_string();
    let chip = party_chip(app, "party", &[Party::new(session, title)], None, move |app, tx| {
        open_task(app, &of, tx)
    });
    line(app, Some("Started a new task"), Edge::Ours, chip)
}

/// The task a message went to. A send may name its task by the start of its id.
fn party(app: &App, item: &Item) -> Option<Party> {
    let Item::Sent { target, .. } = item else {
        return None;
    };
    Some(match task_of(app, target) {
        Some((id, title)) => Party::new(id, title),
        None => Party::new(target, "a task"),
    })
}

/// A run of messages from the bot to its tasks, folded to one line naming who.
/// One task opens on a press: what it was told is in its own chat. Several
/// open to a line each. Only sends come here, since a task's own messages to
/// the bot are left out of the chat.
pub fn talk(app: &App, key: &str, items: &[Item]) -> El {
    let mut parties: Vec<Party> = Vec::new();
    for party in items.iter().filter_map(|item| party(app, item)) {
        if !parties.iter().any(|p| p.id == party.id) {
            parties.push(party);
        }
    }
    if let [one] = &parties[..] {
        return line(app, Some("Messaged"), Edge::Ours, task(app, one));
    }
    let open = app.part::<State>().is_some_and(|s| s.opened.contains(key));
    let of = key.to_string();
    let chip = party_chip(app, "parties", &parties, Some(open), move |app, _| {
        let opened = &mut app.part_mut::<State>().opened;
        if !opened.remove(&of) {
            opened.insert(of.clone());
        }
    });
    let head = line(app, Some("Messaged"), Edge::Ours, chip);
    if !open {
        return head;
    }
    let each = items.iter().filter_map(|item| {
        let party = party(app, item)?;
        Some(line(app, None, Edge::Ours, task(app, &party)).key(item.key().to_string()))
    });
    // Railed and indented as the transcript's own tool groups are, so the
    // messages read as belonging to the line above.
    let rail = row()
        .key("run")
        .w_full()
        .child(rune::el().w(1.0).fill(fade(app.look().c.border, 0.6)))
        .child(col().shrink().pl(12.0).gap(6.0).items_start().children(each));
    col().w_full().items_start().gap(16.0).child(head).child(rail)
}

fn task(app: &App, party: &Party) -> El {
    let of = party.id.clone();
    let one = std::slice::from_ref(party);
    party_chip(app, "party", one, None, move |app, tx| open_task(app, &of, tx))
}

/// The bot whose id this is.
pub fn bot_by<'a>(app: &'a App, id: &str) -> Option<&'a Bot> {
    app.store.bots.iter().find(|b| b.id == id)
}

/// The bot `key` names, the way `dray bot send` reads it: its id, else its name
/// in any case, where only one bot has it.
pub fn bot_named<'a>(app: &'a App, key: &str) -> Option<&'a Bot> {
    let trimmed = |name: &str| name.trim().to_lowercase();
    let mut of = app.store.bots.iter().filter(|b| trimmed(&b.name) == trimmed(key));
    let one = of.next().filter(|_| of.next().is_none());
    bot_by(app, key).or(one)
}

/// A message between this bot and another. The name opens the other bot's
/// chat; one since deleted or renamed draws the name it was sent under, in
/// `fallback`, with nothing to open.
pub fn bot(app: &App, verb: &str, edge: Edge, bot: Option<&Bot>, fallback: Party) -> El {
    let party = bot.map_or(fallback, Party::bot);
    let of = bot.map(|b| b.id.clone());
    let chip = party_chip(app, "party", &[party], None, move |app, tx| {
        if let Some(id) = &of {
            app.act(Action::OpenBot(id.clone()), tx);
        }
    });
    line(app, Some(verb), edge, chip)
}
