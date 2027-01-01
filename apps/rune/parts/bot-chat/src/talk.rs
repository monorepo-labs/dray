//! The lines that name who the bot talked to: its tasks and the other bots
//! (`TalkLine`, `BotLine`, `StartedLine`).

use rune::{El, Tx, row, text};
use ui_base::dray_core::bots::Bot;
use ui_base::icons::lucide;
use ui_base::{Action, App, is_mod, type_};
use ui_talk::{Party, icon_chip, party_chip};

use crate::chat::task_of;
use crate::items::Item;
use crate::run;

/// Which edge a line stands at. What came in is on the reader's side, where a
/// relayed message lands.
#[derive(Clone, Copy, PartialEq)]
pub enum Edge {
    Ours,
    Theirs,
}

fn words(app: &App, words: &str) -> El {
    text(words.to_string())
        .font(type_::UI)
        .color(app.look().c.muted_foreground)
        .selectable(true)
        .shrink_by(0.0)
}

fn line(app: &App, verb: Option<&str>, edge: Edge, chip: El) -> El {
    let verb = verb.map(|verb| words(app, verb));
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
pub fn started(app: &App, item: &Item) -> Option<El> {
    let party = party(app, item)?;
    Some(line(app, Some("Started a new task"), Edge::Ours, task(app, &party)))
}

/// The task a line is about: the one started, or the one a message went to. A
/// send may name its task by the start of its id.
fn party(app: &App, item: &Item) -> Option<Party> {
    let (id, fallback) = match item {
        Item::Sent { target, .. } => (target, "a task"),
        Item::Task { session, title, .. } => (session, title.as_deref().unwrap_or("Task")),
        _ => return None,
    };
    Some(match task_of(app, id) {
        Some((id, title)) => Party::new(id, title),
        None => Party::new(id, fallback),
    })
}

/// A routine whose run did not get through, and how many times in a row. It
/// opens the routine's details, while there is a routine to open.
pub fn routine(app: &App, items: &[Item]) -> Option<El> {
    let Item::Routine {
        routine, name, fate, ..
    } = items.last()?
    else {
        return None;
    };
    let id = routine.clone();
    let press = app
        .routines
        .contains(routine)
        .then_some(move |app: &mut App, tx: &mut Tx| app.act(Action::OpenRoutine(id.clone()), tx));
    let chip = icon_chip(app, "routine", &lucide::CLOCK, name, press);
    let (before, after) = fate.words();
    // Leading its line, the clock stands where a verb's first letter would.
    let chip = if before.is_none() { chip.ml(-6.0) } else { chip };
    let times = (items.len() > 1).then(|| format!("×{}", items.len()));
    let after: Vec<String> = after.into_iter().chain(times).collect();
    let after = (!after.is_empty()).then(|| words(app, &after.join(" ")));
    Some(line(app, before, Edge::Ours, chip).children(after))
}

/// A run of messages from the bot to its tasks, folded to one line naming who.
/// One task opens on a press: what it was told is in its own chat. Several
/// open to a line each. Only sends come here, since a task's own messages to
/// the bot are left out of the chat.
pub fn talk(app: &App, key: &str, items: &[Item]) -> El {
    let parties = parties(app, items);
    if let [one] = &parties[..] {
        return line(app, Some("Messaged"), Edge::Ours, task(app, one));
    }
    run(app, "Messaged", key, items, &parties)
}

/// A run of tasks the bot started, folded to one line with their faces.
pub fn started_run(app: &App, key: &str, items: &[Item]) -> El {
    let parties = parties(app, items);
    if let [one] = &parties[..] {
        return line(app, Some("Started a new task"), Edge::Ours, task(app, one));
    }
    run(app, "Started", key, items, &parties)
}

/// Who `items` are about, each once.
fn parties(app: &App, items: &[Item]) -> Vec<Party> {
    let mut parties: Vec<Party> = Vec::new();
    for party in items.iter().filter_map(|item| party(app, item)) {
        if !parties.iter().any(|p| p.id == party.id) {
            parties.push(party);
        }
    }
    parties
}

/// One line for `items`, which opens to a line each.
fn run(app: &App, verb: &str, key: &str, items: &[Item], parties: &[Party]) -> El {
    let open = run::is_open(app, key);
    let of = key.to_string();
    let chip = party_chip(app, "parties", parties, Some(open), move |app, tx| {
        run::toggle(app, &of, tx)
    });
    let head = line(app, Some(verb), Edge::Ours, chip);
    if !open {
        return head;
    }
    let each = items.iter().filter_map(|item| {
        let party = party(app, item)?;
        Some(line(app, None, Edge::Ours, task(app, &party)).key(item.key().to_string()))
    });
    run::opened(app, head, each)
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
