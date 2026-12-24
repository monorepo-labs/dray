//! What the panels need from above a transcript's held tail. The pages are read
//! and let go: only what was looked for is kept.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use dray_core::events::{AgentEvent, AgentEventPayload as P};
use dray_core::store::SessionPage;
use serde_json::json;

use crate::load::{parse, shared};
use crate::{PAGE_TURNS, Store};

/// Pages read looking for a turn that wrote before giving up: 256 turns back.
const MAX_PAGES: u32 = 16;
const RETRY_MAX_MS: u64 = 30_000;
/// Answers kept, one per session and read-back point.
const CACHE_MAX: usize = 64;
/// Attachments a page asks for: what the list grows by.
const MEDIA_PAGE: usize = 10;

/// The snapshots around one turn, `head` missing while it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WritingRange {
    pub baseline: String,
    pub head: Option<String>,
}

/// Up to `limit` turns that changed something, newest first, and the newest
/// turn whatever it did. `running` lets that one count while it has no head yet.
pub fn writing_turns(
    events: &[Arc<AgentEvent>],
    limit: usize,
    running: bool,
) -> (Vec<WritingRange>, Option<WritingRange>) {
    let (mut head, mut newest, mut ranges) = (None, None, Vec::new());
    for event in events.iter().rev() {
        if ranges.len() >= limit {
            break;
        }
        match &event.payload {
            // The newest head on the way back to a prompt is that turn's end. It
            // covers a background subagent's report too, whose snapshot is fresher.
            P::TurnCompleted { head: Some(end), .. } if head.is_none() && !end.is_empty() => {
                head = Some(end.clone());
            }
            P::UserMessage {
                baseline: Some(baseline),
                ..
            } if !baseline.is_empty() => {
                let range = WritingRange {
                    baseline: baseline.clone(),
                    head: head.take(),
                };
                let first = newest.is_none();
                newest.get_or_insert_with(|| range.clone());
                // An older turn left open never closed, and "now" is not its end.
                let open = range.head.is_none() && !(running && first);
                if range.head.as_ref() != Some(&range.baseline) && !open {
                    ranges.push(range);
                }
            }
            _ => {}
        }
    }
    (ranges, newest)
}

type WriteKey = (String, u64, usize);

#[derive(Default)]
pub(crate) struct Writes {
    /// The session whose changes are on screen, and how many turns it lacks.
    watched: Option<(String, usize)>,
    found: VecDeque<(WriteKey, Vec<WritingRange>)>,
    /// The walk that is out, by its key and ticket.
    walking: Option<(WriteKey, u64)>,
    tickets: u64,
}

/// One walk back through a log.
struct Walk {
    key: WriteKey,
    ticket: u64,
    attempt: u32,
    pages: u32,
    ranges: Vec<WritingRange>,
}

impl Store {
    /// Says whose changes panel is up and how many writing turns it wants from
    /// above the held events, `None` once it is hidden. A transcript opens on
    /// its tail, but the panel shows the last turn that wrote however far back.
    pub fn watch_writes(&mut self, watched: Option<(&str, usize)>) {
        self.writes.watched = watched.map(|(id, need)| (id.into(), need));
        self.follow_writes();
    }

    /// What was found for the panel, empty while it is read.
    pub fn older_writes(&self, id: &str, need: usize) -> &[WritingRange] {
        let key = self.write_key(id, need);
        let mut found = self.writes.found.iter();
        found
            .find(|(k, _)| Some(k) == key.as_ref())
            .map_or(&[], |(_, ranges)| ranges)
    }

    fn write_key(&self, id: &str, need: usize) -> Option<WriteKey> {
        let before = self
            .chats
            .get(id)?
            .older_before
            .filter(|_| need > 0 && self.loaded(id))?;
        Some((id.into(), before, need))
    }

    /// Reads where the panel's answer is not held. Keyed on where the held
    /// events start, which only a page landing or let go moves, so a session
    /// streaming turns asks once.
    pub(crate) fn follow_writes(&mut self) {
        let key = self
            .writes
            .watched
            .as_ref()
            .and_then(|(id, need)| self.write_key(id, *need));
        let walking = self.writes.walking.as_ref().map(|(key, _)| key);
        let Some(key) = key else {
            self.writes.walking = None;
            return;
        };
        if walking != Some(&key) {
            self.writes.walking = None;
            if !self.writes.found.iter().any(|(k, _)| *k == key) {
                self.walk_writes(key, 0);
            }
        }
    }

    fn walks(&self, ticket: u64) -> bool {
        self.writes.walking.as_ref().is_some_and(|(_, t)| *t == ticket)
    }

    fn walk_writes(&mut self, key: WriteKey, attempt: u32) {
        self.writes.tickets += 1;
        let walk = Walk {
            ticket: self.writes.tickets,
            attempt,
            pages: 0,
            ranges: Vec::new(),
            key,
        };
        self.writes.walking = Some((walk.key.clone(), walk.ticket));
        let before = walk.key.1;
        self.read_writes(walk, before);
    }

    fn read_writes(&mut self, mut walk: Walk, before: u64) {
        let id = walk.key.0.clone();
        let args = json!({ "sessionId": id, "before": before, "turns": PAGE_TURNS });
        self.call(&id, "get_session_page", args, move |store, reply| {
            if !store.walks(walk.ticket) {
                return;
            }
            let page = match parse::<SessionPage>(reply) {
                Ok(page) => page,
                Err(e) => {
                    // The panel asks only when its key moves, so a read lost to a
                    // dropped connection is tried for as long as it is shown.
                    log::warn!("could not read back for the changes panel: {e}");
                    let wait = (1000 << walk.attempt.min(5)).min(RETRY_MAX_MS);
                    return store.later(wait, move |store| {
                        if store.walks(walk.ticket) {
                            store.walk_writes(walk.key, walk.attempt + 1);
                        }
                    });
                }
            };
            let need = walk.key.2;
            walk.ranges
                .extend(writing_turns(&shared(page.events), need - walk.ranges.len(), false).0);
            walk.pages += 1;
            match page.older_before {
                Some(before) if walk.pages < MAX_PAGES && walk.ranges.len() < need => store.read_writes(walk, before),
                _ => {
                    store.writes.walking = None;
                    store.writes.found.push_back((walk.key, walk.ranges));
                    if store.writes.found.len() > CACHE_MAX {
                        store.writes.found.pop_front();
                    }
                }
            }
        });
    }
}

/// A picture or recording, as the attachments list tells one from another.
pub trait Media: Clone + Send + 'static {
    fn key(&self) -> &str;
    /// Those in `events`, newest first.
    fn of(events: &[Arc<AgentEvent>]) -> Vec<Self>;
}

/// What Load more has read above a log's held tail: the media alone, so paging a
/// long log back costs the pictures and not the turns. `before` is where the
/// next page ends, `None` once the log's start is read.
#[derive(Clone, Debug, PartialEq)]
pub struct OlderMedia<M> {
    pub before: Option<u64>,
    pub media: Vec<M>,
}

/// Per session, what was read above it.
pub type Older<M> = HashMap<String, OlderMedia<M>>;

/// One session's log as far as its transcript holds it.
pub struct HeldLog<'a> {
    pub session: &'a str,
    pub events: &'a [Arc<AgentEvent>],
    pub older_before: Option<u64>,
}

/// Where the next page above `log` ends, or `None` where nothing is left. The
/// lower of Load more's cursor and the transcript's own, since the chat may have
/// paged further back meanwhile.
pub fn older_cursor<M>(log: &HeldLog, older: Option<&OlderMedia<M>>) -> Option<u64> {
    let held = log.older_before?;
    match older {
        None => Some(held),
        Some(older) => older.before.map(|before| before.min(held)),
    }
}

/// Every picture and recording in `logs` (newest log first), newest first: each
/// log's held events, then what Load more read above them.
pub fn all_media<M: Media>(logs: &[HeldLog], older: &Older<M>) -> Vec<M> {
    let mut seen = HashSet::new();
    let above = |log: &HeldLog| older.get(log.session).map(|o| o.media.clone()).unwrap_or_default();
    let all = logs
        .iter()
        .flat_map(|log| M::of(log.events).into_iter().chain(above(log)));
    all.filter(|m| seen.insert(m.key().to_string())).collect()
}

/// A Load more under way.
struct Hunt<M> {
    /// The logs not walked yet, each with where its next page ends.
    logs: VecDeque<(String, Option<u64>, Vec<M>)>,
    older: Older<M>,
    seen: HashSet<String>,
    found: usize,
    want: usize,
}

type Found<M> = Box<dyn FnOnce(&mut Store, Result<Older<M>, String>) + Send>;

impl Store {
    /// A session's log as it is held, empty for one that is not.
    pub fn held_log<'a>(&'a self, session: &'a str) -> HeldLog<'a> {
        let chat = self.chats.get(session);
        HeldLog {
            session,
            events: chat.map_or(&[], |c| &c.events),
            older_before: chat.and_then(|c| c.older_before),
        }
    }

    /// Reads pages above the held `logs`, newest log first, until `want` media
    /// not shown already turn up or every log is read to its start. The loop
    /// covers a page that came short: the log's top, or pictures already held.
    pub fn load_older_media<M: Media>(
        &mut self,
        logs: &[&str],
        older: Older<M>,
        want: usize,
        then: impl FnOnce(&mut Store, Result<Older<M>, String>) + Send + 'static,
    ) {
        let logs: Vec<HeldLog> = logs.iter().map(|id| self.held_log(id)).collect();
        let left = |log: &HeldLog| {
            let before = older_cursor(log, older.get(log.session));
            (log.session.to_string(), before, M::of(log.events))
        };
        let hunt = Hunt {
            seen: all_media(&logs, &older).iter().map(|m| m.key().to_string()).collect(),
            logs: logs.iter().map(left).collect(),
            older,
            found: 0,
            want,
        };
        self.next_log(hunt, Box::new(then));
    }

    fn next_log<M: Media>(&mut self, mut hunt: Hunt<M>, then: Found<M>) {
        while hunt.found < hunt.want {
            let Some((id, before, held)) = hunt.logs.pop_front() else {
                break;
            };
            // What the transcript holds now is kept before reading on past it: the
            // cursor may start above pages the chat read back and lets go of later.
            let keys: HashSet<String> = held.iter().map(|m| m.key().to_string()).collect();
            let was = hunt.older.remove(&id).map(|o| o.media).unwrap_or_default();
            let was = was.into_iter().filter(|m| !keys.contains(m.key()));
            let media = held.into_iter().chain(was).collect();
            hunt.older.insert(id.clone(), OlderMedia { before, media });
            if let Some(before) = before {
                return self.media_page(hunt, id, before, then);
            }
        }
        then(self, Ok(hunt.older));
    }

    fn media_page<M: Media>(&mut self, hunt: Hunt<M>, id: String, before: u64, then: Found<M>) {
        let args = json!({ "sessionId": id, "before": before, "limit": MEDIA_PAGE });
        self.call(&id.clone(), "list_attachments", args, move |store, reply| {
            if let Ok(page) = parse(reply) {
                return store.media_read(hunt, id, page, then);
            }
            // A server from before it sends whole turns.
            let args = json!({ "sessionId": id, "before": before, "turns": PAGE_TURNS });
            store.call(&id.clone(), "get_session_page", args, move |store, reply| {
                match parse(reply) {
                    Ok(page) => store.media_read(hunt, id, page, then),
                    Err(e) => then(store, Err(e)),
                }
            });
        });
    }

    fn media_read<M: Media>(&mut self, mut hunt: Hunt<M>, id: String, page: SessionPage, then: Found<M>) {
        let fresh = M::of(&shared(page.events)).into_iter();
        let fresh: Vec<M> = fresh.filter(|m| hunt.seen.insert(m.key().to_string())).collect();
        hunt.found += fresh.len();
        if let Some(older) = hunt.older.get_mut(&id) {
            older.before = page.older_before;
            older.media.extend(fresh);
        }
        match page.older_before.filter(|_| hunt.found < hunt.want) {
            Some(before) => self.media_page(hunt, id, before, then),
            None => self.next_log(hunt, then),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{Asked, event_json, holding};
    use crate::provisional::Events;
    use serde_json::Value;

    fn page(events: Vec<Value>, before: Option<u64>) -> Value {
        json!({ "events": events, "olderBefore": before })
    }

    #[derive(Clone, Debug, PartialEq)]
    struct Shot(String);

    impl Media for Shot {
        fn key(&self) -> &str {
            &self.0
        }

        fn of(events: &[Arc<AgentEvent>]) -> Vec<Shot> {
            let images = events.iter().rev().filter_map(|e| match &e.payload {
                P::UserMessage { images, .. } => images.first()?.path.clone(),
                _ => None,
            });
            images.map(Shot).collect()
        }
    }

    fn shot(n: u64) -> Value {
        let images = json!([{ "path": n.to_string(), "url": null, "mimeType": "image/png" }]);
        let said = json!({ "type": "user_message", "text": "", "images": images });
        event_json("s", &format!("e{n}"), n, said)
    }

    /// Runs Load more over `logs`, `answer` giving the page above a byte.
    fn hunt(
        store: &mut Store,
        logs: &[&str],
        older: Older<Shot>,
        want: usize,
        answer: impl Fn(&str, u64) -> Value,
    ) -> Older<Shot> {
        let (send, got) = std::sync::mpsc::channel();
        store.load_older_media(logs, older, want, move |_, out| send.send(out).unwrap());
        loop {
            if let Ok(out) = got.try_recv() {
                return out.unwrap();
            }
            let asked = Asked::next(store);
            assert_eq!(asked.cmd, "list_attachments");
            let page = answer(
                asked.args["sessionId"].as_str().unwrap(),
                asked.args["before"].as_u64().unwrap(),
            );
            asked.answers(store, page);
        }
    }

    fn shown(store: &Store, logs: &[&str], older: &Older<Shot>) -> String {
        let logs: Vec<_> = logs.iter().map(|id| store.held_log(id)).collect();
        all_media(&logs, older)
            .iter()
            .map(|m| m.key().to_string())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn it_pages_past_empty_pages_then_into_the_next_log_until_it_finds_enough() {
        let mut store = Store::default();
        // Log "b" is older than "a": a bot chat's earlier session.
        holding(&mut store, "a", vec![shot(4)], Some(30));
        holding(&mut store, "b", vec![], Some(10));
        let answer = |id: &str, before| match (id, before) {
            ("a", 30) => page(vec![], Some(20)),
            ("a", 20) => page(vec![shot(2), shot(3)], None),
            ("b", 10) => page(vec![shot(0), shot(1)], None),
            other => panic!("{other:?}"),
        };
        let once = hunt(&mut store, &["a", "b"], Older::new(), 2, answer);
        assert_eq!(shown(&store, &["a", "b"], &once), "4 3 2");
        assert!(!once.contains_key("b"));
        let twice = hunt(&mut store, &["a", "b"], once, 2, answer);
        assert_eq!(shown(&store, &["a", "b"], &twice), "4 3 2 1 0");
        assert_eq!((twice["a"].before, twice["b"].before), (None, None));
    }

    #[test]
    fn pictures_from_pages_the_chat_read_back_outlive_them() {
        let mut store = Store::default();
        // The chat paged back to byte 20 on its own, holding turns 2 and 3.
        holding(&mut store, "a", vec![shot(2), shot(3), shot(4)], Some(20));
        let older = hunt(&mut store, &["a"], Older::new(), 2, |_, before| {
            assert_eq!(before, 20);
            page(vec![shot(0), shot(1)], None)
        });
        // Back at the bottom, the chat holds its tail alone again.
        store.chats.get_mut("a").unwrap().drop_before(2, 30);
        assert_eq!(shown(&store, &["a"], &older), "4 3 2 1 0");
    }

    #[test]
    fn a_server_with_no_media_list_sends_whole_turns_and_a_failure_is_said() {
        let mut store = Store::default();
        holding(&mut store, "a", vec![], Some(9));
        let (send, got) = std::sync::mpsc::channel();
        store.load_older_media::<Shot>(&["a"], Older::new(), 1, move |_, out| send.send(out).unwrap());
        Asked::next(&mut store).fails(&mut store, "unknown command");
        let asked = Asked::next(&mut store);
        assert_eq!(
            (asked.cmd, asked.args["turns"].as_u64()),
            ("get_session_page", Some(16))
        );
        asked.fails(&mut store, "gone");
        assert_eq!(got.recv().unwrap(), Err("gone".into()));
    }

    fn prompt(n: u64, baseline: &str) -> Value {
        event_json(
            "s",
            &format!("p{n}"),
            n,
            json!({ "type": "user_message", "text": "x", "baseline": baseline }),
        )
    }

    fn end(n: u64, head: &str) -> Value {
        let done = json!({ "type": "turn_completed", "status": "success", "head": head });
        event_json("s", &format!("t{n}"), n, done)
    }

    fn range(baseline: &str, head: &str) -> WritingRange {
        WritingRange {
            baseline: baseline.into(),
            head: Some(head.into()),
        }
    }

    #[test]
    fn a_turn_that_wrote_nothing_or_never_closed_is_passed_over() {
        let events = |list: &[Value]| -> Events {
            list.iter()
                .map(|e| Arc::new(serde_json::from_value(e.clone()).unwrap()))
                .collect()
        };
        let log = events(&[
            prompt(1, "a"),
            end(2, "b"),
            prompt(3, "b"),
            prompt(4, "c"),
            end(5, "c"),
            prompt(6, "c"),
        ]);
        let (ranges, newest) = writing_turns(&log, 2, false);
        assert_eq!(ranges, [range("a", "b")]);
        assert_eq!(newest.unwrap().head, None, "the newest is told whatever it did");
        let (ranges, _) = writing_turns(&log, 2, true);
        assert_eq!(ranges[0].baseline, "c", "it may still be running");
        assert_eq!(ranges[1], range("a", "b"));
    }

    #[test]
    fn the_changes_panel_is_read_back_to_the_turn_that_wrote_once() {
        let mut store = Store::default();
        holding(&mut store, "a", vec![], Some(30));
        store.watch_writes(Some(("a", 1)));
        assert!(store.older_writes("a", 1).is_empty());
        let asked = Asked::next(&mut store);
        store.follow_writes();
        assert!(Asked::all(&mut store).is_empty(), "one walk at a time");
        asked.answers(&mut store, page(vec![prompt(3, "b"), end(4, "b")], Some(10)));
        let asked = Asked::next(&mut store);
        assert_eq!(asked.args["before"], 10);
        asked.answers(&mut store, page(vec![prompt(1, "a"), end(2, "b")], Some(4)));
        assert_eq!(store.older_writes("a", 1), [range("a", "b")]);
        store.watch_writes(Some(("a", 1)));
        assert!(Asked::all(&mut store).is_empty(), "held, so not read again");
    }

    #[test]
    fn a_failed_read_is_tried_for_as_long_as_the_panel_shows() {
        let mut store = Store::default();
        holding(&mut store, "a", vec![], Some(30));
        store.watch_writes(Some(("a", 1)));
        Asked::next(&mut store).fails(&mut store, "gone");
        Asked::tick(&mut store);
        Asked::next(&mut store).fails(&mut store, "gone");
        store.watch_writes(None);
        Asked::tick(&mut store);
        assert!(Asked::all(&mut store).is_empty());
    }
}
