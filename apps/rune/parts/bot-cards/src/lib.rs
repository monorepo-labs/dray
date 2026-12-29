//! Merge and issue cards posted in a chat (`components/chat/MergeCard.tsx`,
//! `IssueCard.tsx`), and the loop that posts a merge card once a task's pull
//! request is ready.

mod auto_card;
mod auto_merge_hint;
mod card;
mod issue_card;
mod merge_card;
mod merge_control;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use rune::{El, Tx};
use ui_base::dray_core::events::AgentEventPayload as P;
use ui_base::servers::LOCAL;
use ui_base::store::time::now_millis;
use ui_base::{App, Part, Place, Value};
use ui_prs::{MergeVerdict, Watch, merge_verdict};

use crate::card::{Card, Facts, facts};

/// How often the tasks are looked at with nothing said: once the list first
/// lands, which no event tells of, and when a card is due another try.
const TICK: Duration = Duration::from_secs(15);

pub struct BotCards;

/// Something a card is halfway through. A snapshot's server answers at once, so
/// its scenes are [`pose`]d in these.
pub enum Pose {
    MergeFailed(&'static str),
    Fixing,
    Fixed,
    FixFailed(&'static str),
    AutoMergeOn,
    AutoMergeFailed(&'static str),
    Starting(u64),
    StartFailed(u64, &'static str),
}

/// Puts the card posted by event `id` in `pose`.
pub fn pose(app: &mut App, id: &str, pose: Pose) {
    use auto_merge_hint::Hint;
    use issue_card::Start;
    use merge_control::{Asked, Fix};
    if let Pose::MergeFailed(why) = pose {
        return ui_prs::merge_done(app, &merge_control::key(id), Err(why.into()));
    }
    let key = visit(app, id);
    let events = app.store.chats.values().flat_map(|chat| &chat.events);
    let card = events.filter(|e| e.id == id).find_map(|e| Card::read(e, LOCAL));
    let state = app.part_mut::<State>();
    let fix = |how| {
        let card = card.expect("a merge card");
        state.fixes.insert((key.clone(), false), Asked { card, how });
    };
    match pose {
        Pose::MergeFailed(_) => {}
        Pose::Fixing => fix(Fix::Sending),
        Pose::Fixed => fix(Fix::Sent),
        Pose::FixFailed(why) => fix(Fix::Failed(why.into())),
        Pose::AutoMergeOn => drop(state.hints.insert(key, Hint::here(None))),
        Pose::AutoMergeFailed(why) => drop(state.hints.insert(key, Hint::here(Some(why.into())))),
        Pose::Starting(n) => drop(state.starts.insert((key, n), Start::Sending)),
        Pose::StartFailed(n, why) => drop(state.starts.insert((key, n), Start::Failed(why.into()))),
    }
}

/// A card for as long as its chat is up. Scrolled away it keeps what was done on
/// it; left and come back to, it starts clean, as in React.
type Visit = (u64, String);

pub(crate) fn visit(app: &App, card: &str) -> Visit {
    (app.nav.visit, card.into())
}

/// A merge card on screen, and the chat it is in.
#[derive(Clone)]
struct Shown {
    session: String,
    card: Card,
}

#[derive(Default)]
pub struct State {
    /// By event id.
    shown: BTreeMap<String, Shown>,
    /// Cards whose PR a read lacked, each read again once: that read may
    /// predate the PR.
    reread: HashSet<(String, u64)>,
    /// The one title or number the pointer is on.
    hover: Option<String>,
    /// By card, and whether it is down to one line: that is a button of its own,
    /// which starts clean.
    fixes: HashMap<(Visit, bool), merge_control::Asked>,
    hints: HashMap<Visit, auto_merge_hint::Hint>,
    /// Issues being handed to the agent, by card and number.
    starts: HashMap<(Visit, u64), issue_card::Start>,
    poster: auto_card::Poster,
    /// What each chat says about its cards, with the chat's version it was read at.
    facts: RefCell<HashMap<String, (u64, Rc<Facts>)>>,
    ticking: bool,
}

pub(crate) fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

/// Now, off the real clock where the app is live: `app.now` moves every 30s.
pub(crate) fn now(app: &App) -> i64 {
    match app.handle() {
        Some(_) => now_millis(),
        None => app.now,
    }
}

impl Part for BotCards {
    fn id(&self) -> &'static str {
        "bot-cards"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let Place::Row(session, event) = place else {
            return None;
        };
        match &event.payload {
            P::MergeCard { .. } => {
                let server = app.wire().server_of_session(session);
                Card::read(event, &server).map(|card| merge_card::draw(app, session, card))
            }
            P::IssueCard {
                repo,
                tracker_name,
                issues,
                ..
            } => {
                let tracker = tracker_name.as_deref();
                Some(issue_card::draw(app, session, &event.id, repo, tracker, issues))
            }
            _ => None,
        }
    }

    fn connected(&self, app: &mut App) {
        let Some(handle) = app.handle().filter(|_| !state(app).ticking) else {
            return;
        };
        app.part_mut::<State>().ticking = true;
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(TICK);
                handle.update(|app, _| {
                    watch(app);
                    auto_card::run(app);
                });
            }
        });
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        match name {
            "agent_event" if payload["payload"]["type"] == "merge_card" => watch(app),
            "servers_changed" => watch(app),
            "session_status" | "session_created" | "session_changed" | "session_deleted" => {
                watch(app);
                auto_card::run(app);
            }
            _ => {}
        }
    }

    fn pulls_read(&self, app: &mut App, _: &mut Tx) {
        // The first read may come before any session event has.
        watch(app);
        cards_read(app);
        auto_card::run(app);
    }
}

/// Asks for the pull requests the cards of a chat on screen name, and those of
/// every task whose card may be due, wherever the reader is.
fn watch(app: &mut App) {
    let shown = state(app).shown.values().map(|s| s.session.clone());
    let chats: BTreeSet<_> = shown.chain(app.nav.session.clone()).collect();
    let mut paths: BTreeSet<_> = chats.iter().flat_map(|id| facts(app, id).repos.clone()).collect();
    let tasks: BTreeSet<_> = auto_card::repos(app).into_iter().collect();
    paths.extend(tasks.iter().cloned());
    let watch = Watch {
        paths: paths.into_iter().collect(),
        background: tasks.into_iter().collect(),
        listed: Vec::new(),
    };
    ui_prs::watch_as(app, "bot-cards", watch);
    let ready = |card: &&Card| {
        let pr = ui_prs::pr_numbered(app, &card.repo, card.number).flatten();
        pr.is_some_and(|pr| merge_verdict(pr) == MergeVerdict::Ready)
    };
    let cards = state(app).shown.values().map(|s| &s.card).filter(ready);
    let merges = cards.filter_map(|card| merge_control::via(app, card)).collect();
    ui_prs::watch_merges_as(app, "bot-cards", merges);
}

/// Pull requests were read, or one was merged from here.
fn cards_read(app: &mut App) {
    // Its button is gone, and the next conflict is a new one to ask about.
    let mended = |asked: &merge_control::Asked| {
        let read = ui_prs::pr_numbered(app, &asked.card.repo, asked.card.number);
        read.is_some_and(|pr| !pr.is_some_and(merge_card::conflicted))
    };
    let fixes = state(app).fixes.iter();
    let mended: HashSet<_> = fixes.filter(|(_, a)| mended(a)).map(|(key, _)| key.clone()).collect();
    let missing = |s: &&Shown| matches!(ui_prs::pr_numbered(app, &s.card.repo, s.card.number), Some(None));
    let missing = state(app).shown.values().filter(missing);
    let missing: Vec<_> = missing.map(|s| (s.card.repo.clone(), s.card.number)).collect();

    let state = app.part_mut::<State>();
    state.fixes.retain(|key, _| !mended.contains(key));
    let again: BTreeSet<_> = missing
        .into_iter()
        .filter(|pr| state.reread.insert(pr.clone()))
        .map(|(repo, _)| repo)
        .collect();
    auto_merge_hint::notice_on(app);
    if !again.is_empty() {
        ui_prs::refresh_repos(app, again.into_iter().collect());
    }
}
