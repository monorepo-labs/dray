//! Transcripts of sessions on another machine, held ready so a click draws one
//! at once: read ahead of the click ([`crate::warm`]) or let go from the screen.
//! This Mac reads its own disk in milliseconds and keeps nothing.
//!
//! A copy is what a collapsed chat draws, its tool bodies cut, and it follows
//! its chat as the events come in, so it is as new as an open one. One whose
//! connection dropped is behind until its server has said what it missed.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};

use dray_core::events::{AgentEvent, AgentEventPayload as P};
use dray_core::store::{SessionIndexItem, SessionSnapshot, SessionStatus};
use dray_core::thin;
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;

use crate::Chat;
use crate::provisional::is_provisional;

/// What the copies may hold between them, in bytes as they are held.
const BUDGET: usize = 8 * 1024 * 1024;
/// How full they may be for another to be read ahead. The rest is for chats let
/// go from the screen, and for what running turns add.
const READ_AHEAD: usize = BUDGET / 4 * 3;
/// How much of what came in live waits before it is deflated.
const LOOSE: usize = 32 * 1024;
/// A copy past this is read again as its next turn opens: the turns before are
/// most of it, and a first frame leaves them out.
const HEAVY: usize = 64 * 1024;
/// About what a first frame weighs with a turn of many calls in it. A copy no
/// larger is as cheap to read again as to bring up.
const FRAME: usize = 32 * 1024;
/// How many turns a copy holds where there are as many: most of a pane,
/// so little is seen to land above them.
pub(crate) const ENOUGH: u32 = 3;
/// About what a copy costs beside its events.
const ROW: usize = 1024;
/// About what a task at work adds a second, its outputs whole, as it crosses
/// the wire. What a copy missed always comes so.
const MISSED_A_SECOND: i64 = 400;

/// Whether an event opens a turn of the chat's own.
pub(crate) fn opens(event: &AgentEvent) -> bool {
    event.subagent.is_none() && matches!(event.payload, P::UserMessage { queued: false, .. })
}

/// Events as JSON lines, oldest first, all but the newest of them deflated.
#[derive(Clone, Debug, Default)]
pub(crate) struct Lines {
    packed: Vec<Box<[u8]>>,
    loose: Vec<u8>,
    turns: u32,
    /// Whether the first of them opens a turn.
    opens: Option<bool>,
    /// Calls held whole that have not been answered: their results are too.
    whole: HashSet<String>,
    last: Option<String>,
}

/// Whether a call starts a task or sends one a message: a bot's chat draws both
/// from what was said and answered, and has no row that would ask for the rest.
fn speaks(input: &serde_json::Value) -> bool {
    let said = input.to_string();
    said.contains("dray") && (said.contains("new") || said.contains("send"))
}

impl Lines {
    pub fn of(events: impl IntoIterator<Item = AgentEvent>) -> Lines {
        let mut lines = Lines::default();
        events.into_iter().for_each(|e| lines.write(e));
        lines.pack();
        lines
    }

    fn write(&mut self, event: AgentEvent) {
        self.turns += u32::from(opens(&event));
        self.opens.get_or_insert(opens(&event));
        self.last = Some(event.id.clone());
        let whole = match &event.payload {
            P::ToolCallStarted { call_id, input, .. } => speaks(input) && self.whole.insert(call_id.clone()),
            P::ToolCallCompleted { call_id, .. } => self.whole.remove(call_id),
            _ => true,
        };
        let event = vec![event];
        for event in if whole { event } else { thin::cut(event).0 } {
            if serde_json::to_writer(&mut self.loose, &event).is_ok() {
                self.loose.push(b'\n');
            }
        }
    }

    fn push(&mut self, event: AgentEvent) {
        self.write(event);
        if self.loose.len() > LOOSE {
            self.pack();
        }
    }

    fn pack(&mut self) {
        if self.loose.is_empty() {
            return;
        }
        let mut to = DeflateEncoder::new(Vec::new(), Compression::new(3));
        if let Ok(bytes) = to.write_all(&self.loose).and_then(|()| to.finish()) {
            self.packed.push(bytes.into_boxed_slice());
            self.loose = Vec::new();
        }
    }

    fn append(&mut self, mut later: Lines) {
        if !later.packed.is_empty() {
            self.pack();
            self.packed.append(&mut later.packed);
        }
        self.loose.append(&mut later.loose);
        self.turns += later.turns;
        self.opens = self.opens.or(later.opens);
        self.whole.extend(later.whole);
        self.last = later.last.or(self.last.take());
    }

    fn size(&self) -> usize {
        self.packed.iter().map(|p| p.len()).sum::<usize>() + self.loose.len()
    }

    /// Each event once, where it first stood: a read's answer can overtake an
    /// event it already holds.
    fn events(&self) -> Vec<AgentEvent> {
        let mut text = Vec::new();
        for packed in &self.packed {
            if DeflateDecoder::new(&packed[..]).read_to_end(&mut text).is_err() {
                log::error!("a held transcript does not inflate");
            }
        }
        text.extend(&self.loose);
        let mut seen = HashSet::new();
        serde_json::Deserializer::from_slice(&text)
            .into_iter::<AgentEvent>()
            .map_while(Result::ok)
            .filter(|e| seen.insert(e.id.clone()))
            .collect()
    }
}

/// A transcript made small, away from the thread that draws.
pub(crate) struct Packed {
    item: SessionIndexItem,
    older_before: Option<u64>,
    lines: Lines,
}

impl Packed {
    /// A pending prompt's row is left out: the real one, or its failure, lands
    /// while this is kept and finds no row here to retire.
    pub fn of(snapshot: SessionSnapshot) -> Packed {
        let events = snapshot.events.into_iter().filter(|e| !is_provisional(e));
        Packed {
            item: snapshot.index_item,
            older_before: snapshot.older_before,
            lines: Lines::of(events),
        }
    }

    pub fn chat(chat: Chat) -> Option<Packed> {
        chat.into_snapshot().map(Packed::of)
    }
}

/// What a copy has missed since its connection dropped.
#[derive(Debug)]
struct Gap {
    from: i64,
    was: SessionStatus,
    modified: String,
    /// The connection is back, and this is what came since.
    after: Option<Lines>,
}

#[derive(Debug)]
struct Copy {
    id: String,
    item: SessionIndexItem,
    older_before: Option<u64>,
    lines: Lines,
    gap: Option<Gap>,
    /// The last event before a drop that was only presumed to have missed nothing.
    doubt: Option<String>,
    /// To be read again, being mostly turns the newest frame would leave out.
    heavy: bool,
}

/// How a copy stands against its chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    Absent,
    /// Everything its server has said is in it.
    Current,
    /// Current, and worth reading afresh.
    Heavy,
    /// Its connection dropped, and it may lack what was said meanwhile.
    Behind,
}

/// Least recently kept first.
#[derive(Debug, Default)]
pub struct Kept {
    copies: Vec<Copy>,
    /// What came in for each transcript on its way here.
    coming: HashMap<String, Lines>,
}

impl Kept {
    /// Holds what comes in for `id` until its transcript is here.
    pub fn expect(&mut self, id: &str) {
        self.coming.insert(id.into(), Lines::default());
    }

    pub fn expects(&self, id: &str) -> bool {
        self.coming.contains_key(id)
    }

    pub fn unexpect(&mut self, id: &str) {
        self.coming.remove(id);
    }

    /// Takes a transcript that was expected, and what came in meanwhile. One
    /// forgotten since is not wanted.
    pub fn keep(&mut self, packed: Packed) {
        self.keep_within(packed, BUDGET);
    }

    fn keep_within(&mut self, packed: Packed, budget: usize) {
        let id = packed.item.session_id.clone();
        let Some(since) = self.coming.remove(&id) else { return };
        self.forget(&id);
        let mut lines = packed.lines;
        lines.append(since);
        let copy = Copy {
            id,
            item: packed.item,
            older_before: packed.older_before,
            lines,
            gap: None,
            doubt: None,
            heavy: false,
        };
        if copy.size() <= budget {
            self.copies.push(copy);
            self.trim(budget);
        }
    }

    fn trim(&mut self, budget: usize) {
        while self.size() > budget && !self.copies.is_empty() {
            self.copies.remove(0);
        }
    }

    pub fn size(&self) -> usize {
        self.copies.iter().map(Copy::size).sum()
    }

    /// Whether another may be read ahead.
    pub fn has_room(&self) -> bool {
        self.size() < READ_AHEAD
    }

    pub fn held(&self) -> impl Iterator<Item = &str> {
        self.copies.iter().map(|c| c.id.as_str())
    }

    fn copy(&self, id: &str) -> Option<&Copy> {
        self.copies.iter().find(|c| c.id == id)
    }

    pub fn standing(&self, id: &str) -> Standing {
        match self.copy(id) {
            None => Standing::Absent,
            Some(c) if c.gap.is_some() => Standing::Behind,
            Some(c) if c.heavy => Standing::Heavy,
            Some(_) => Standing::Current,
        }
    }

    /// One logged event of a chat that is not open. Whether its copy is now
    /// better read again.
    pub fn event(&mut self, event: &AgentEvent) -> bool {
        let id = &event.session_id;
        if let Some(coming) = self.coming.get_mut(id) {
            coming.push(event.clone());
        }
        let Some(copy) = self.copies.iter_mut().find(|c| c.id == *id) else {
            return false;
        };
        match &mut copy.gap {
            None => copy.lines.push(event.clone()),
            Some(Gap { after: Some(after), .. }) => after.push(event.clone()),
            Some(_) => {}
        }
        let grew = opens(event) && !copy.heavy && copy.gap.is_none() && copy.lines.size() > HEAVY;
        copy.heavy |= grew;
        self.trim(BUDGET);
        grew
    }

    /// Where to read on back from in a copy that begins inside a turn.
    pub fn unfinished(&self, id: &str) -> Option<u64> {
        let copy = self
            .copy(id)
            .filter(|c| c.gap.is_none() && c.lines.opens == Some(false))?;
        copy.older_before
    }

    /// Where to read on back from in a copy of fewer turns than a pane shows, and
    /// how many to read.
    pub fn short(&self, id: &str) -> Option<(u64, u32)> {
        let copy = self.copy(id).filter(|c| c.gap.is_none())?;
        let missing = ENOUGH.checked_sub(copy.lines.turns).filter(|n| *n > 0)?;
        Some((copy.older_before?, missing))
    }

    /// Puts the turns just `before` a copy's own on top of them.
    pub fn put_above(&mut self, id: &str, before: u64, mut above: Lines, older_before: Option<u64>) {
        let copy = self
            .copies
            .iter_mut()
            .find(|c| c.id == id && c.older_before == Some(before));
        let Some(copy) = copy else { return };
        above.append(std::mem::take(&mut copy.lines));
        (copy.lines, copy.older_before) = (above, older_before);
        self.trim(BUDGET);
    }

    /// Whether an event of `id` has a copy to go into.
    pub fn follows(&self, id: &str) -> bool {
        self.expects(id) || self.copy(id).is_some()
    }

    /// The kept copy, handed back and no longer held.
    pub fn take(&mut self, session: &str) -> Option<SessionSnapshot> {
        let at = self.copies.iter().position(|c| c.id == session)?;
        let copy = self.copies.remove(at);
        Some(SessionSnapshot {
            events: copy.lines.events(),
            index_item: copy.item,
            older_before: copy.older_before,
            lite: true,
        })
    }

    pub fn forget(&mut self, session: &str) {
        self.copies.retain(|c| c.id != session);
        self.coming.remove(session);
    }

    /// Lets go of every copy `gone` names.
    pub fn forget_all(&mut self, gone: impl Fn(&str) -> bool) {
        self.copies.retain(|c| !gone(&c.id));
        self.coming.retain(|id, _| !gone(id));
    }

    /// Kept with its server out of reach, a copy lacks nobody knows what.
    pub fn is_behind(&mut self, id: &str) {
        if let Some(copy) = self.copies.iter_mut().find(|c| c.id == id) {
            copy.gap = Some(Gap {
                from: 0,
                was: SessionStatus::InProgress,
                modified: String::new(),
                after: None,
            });
        }
    }

    /// The connection of every copy `ours` names dropped at `now`, or is one that
    /// opened just now. `row` is each session's entry as last heard.
    pub fn dropped(&mut self, ours: impl Fn(&str) -> bool, row: impl Fn(&str) -> (SessionStatus, String), now: i64) {
        self.coming.retain(|id, _| !ours(id));
        for copy in self.copies.iter_mut().filter(|c| ours(&c.id) && c.gap.is_none()) {
            let (was, modified) = row(&copy.id);
            copy.gap = Some(Gap {
                from: now,
                was,
                modified,
                after: None,
            });
        }
    }

    /// The connection is open: everything from here on comes in.
    pub fn hears(&mut self, ours: impl Fn(&str) -> bool) {
        for copy in self.copies.iter_mut().filter(|c| ours(&c.id)) {
            if let Some(gap) = &mut copy.gap {
                gap.after = Some(Lines::default());
            }
        }
    }

    /// The copies that are behind, of those their server answers for again.
    pub fn behind(&self) -> Vec<String> {
        let back = |c: &&Copy| c.gap.as_ref().is_some_and(|g| g.after.is_some());
        self.copies.iter().filter(back).map(|c| c.id.clone()).collect()
    }

    /// Whether nothing was said while the connection was down, going by the
    /// session's entry `now`: a turn moves `modified` as it starts and as it ends.
    pub fn missed_nothing(&self, id: &str, now: &SessionIndexItem) -> bool {
        let running = SessionStatus::InProgress;
        let gap = self.copy(id).and_then(|c| c.gap.as_ref());
        gap.is_some_and(|g| g.was != running && now.status != running && g.modified == now.modified)
    }

    /// Takes a copy as current that seems to have missed nothing. A task can log
    /// while it is idle, so opening it still asks from here on.
    pub fn presume(&mut self, id: &str) {
        if let Some(copy) = self.copies.iter_mut().find(|c| c.id == id) {
            copy.doubt = copy.doubt.take().or_else(|| copy.lines.last.clone());
        }
        self.fill(id, Lines::default());
    }

    /// The event after which a copy may lack one, where there is any doubt.
    pub fn doubt(&self, id: &str) -> Option<String> {
        self.copy(id)?.doubt.clone()
    }

    /// The newest ids of a copy whose gap is cheaper to fill than its turn is to
    /// read again. None for any other.
    pub fn fillable(&self, id: &str, now: i64, count: usize) -> Option<Vec<String>> {
        let copy = self.copy(id)?;
        let gap = copy.gap.as_ref()?;
        let missed = (now - gap.from) / 1000 * MISSED_A_SECOND;
        let size = copy.lines.size();
        if size <= FRAME || missed > size as i64 || gap.after.is_none() {
            return None;
        }
        let ids: Vec<String> = copy.lines.events().into_iter().map(|e| e.id).collect();
        Some(ids[ids.len().saturating_sub(count)..].to_vec())
    }

    /// `missed` is what a copy lacked, so it is current.
    pub fn fill(&mut self, id: &str, missed: Lines) {
        let Some(copy) = self.copies.iter_mut().find(|c| c.id == id) else {
            return;
        };
        if let Some(after) = copy.gap.take().and_then(|g| g.after) {
            copy.lines.append(missed);
            copy.lines.append(after);
        }
    }
}

impl Copy {
    fn size(&self) -> usize {
        let after = self.gap.as_ref().and_then(|g| g.after.as_ref());
        ROW + self.lines.size() + after.map_or(0, Lines::size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{event_json, session};
    use serde_json::{Value, json};

    fn ev(session: &str, id: &str, payload: Value) -> AgentEvent {
        serde_json::from_value(event_json(session, id, 1, payload)).unwrap()
    }

    fn said(session: &str, id: &str) -> AgentEvent {
        ev(session, id, json!({ "type": "assistant_text", "text": id }))
    }

    fn prompt(session: &str, id: &str) -> AgentEvent {
        ev(session, id, json!({ "type": "user_message", "text": id }))
    }

    /// Letters no deflate makes much smaller.
    fn noise(seed: u64, len: usize) -> String {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut out = String::new();
        while out.len() < len {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            out += &format!("{state:016x}");
        }
        out
    }

    fn long(session: &str, id: &str, len: usize) -> AgentEvent {
        let seed = id.bytes().fold(7, |a, b| a * 31 + u64::from(b));
        ev(
            session,
            id,
            json!({ "type": "assistant_text", "text": noise(seed, len) }),
        )
    }

    fn snap(id: &str, events: Vec<AgentEvent>) -> Packed {
        Packed::of(SessionSnapshot {
            index_item: session(id, id, "2026-01-01T00:00:00Z"),
            events,
            older_before: Some(12),
            lite: false,
        })
    }

    fn holding(id: &str, events: Vec<AgentEvent>) -> Kept {
        let mut kept = Kept::default();
        kept.expect(id);
        kept.keep(snap(id, events));
        kept
    }

    fn ids(copy: Option<SessionSnapshot>) -> String {
        let events = copy.map(|c| c.events).unwrap_or_default();
        events.iter().map(|e| e.id.as_str()).collect::<Vec<_>>().join(" ")
    }

    const IDLE: SessionStatus = SessionStatus::Idle;

    #[test]
    fn a_copy_is_handed_back_once_and_whole() {
        let mut kept = holding("a", vec![said("a", "e1"), said("a", "e2")]);
        let back = kept.take("a").unwrap();
        assert_eq!((back.older_before, back.lite), (Some(12), true));
        assert_eq!(ids(Some(back)), "e1 e2");
        assert!(kept.take("a").is_none());
    }

    #[test]
    fn a_prompt_still_pending_is_left_out() {
        let mut kept = holding("p", vec![prompt("p", "provisional:1"), said("p", "e")]);
        assert_eq!(ids(kept.take("p")), "e");
    }

    #[test]
    fn a_tool_body_is_cut_and_says_so() {
        let result =
            json!({ "text": "x".repeat(4000), "isError": false, "structured": null, "exitCode": 0, "durationMs": 1 });
        let done = json!({ "type": "tool_call_completed", "callId": "c", "result": result });
        let mut kept = holding("a", vec![ev("a", "e1", done.clone())]);
        kept.event(&ev("a", "e2", done));
        for event in kept.take("a").unwrap().events {
            let P::ToolCallCompleted { result, .. } = event.payload else {
                panic!()
            };
            assert_eq!(result.text.len(), 256);
            assert_eq!(result.structured, Some(json!({ "_cut": true })));
        }
    }

    #[test]
    fn what_a_bot_says_to_a_task_is_held_whole() {
        let command = format!("dray session send abc \"{}\"", "x".repeat(900));
        let asks = json!({ "type": "tool_call_started", "callId": "c", "name": "Bash", "toolType": "shell", "input": { "command": command }, "rawInput": null, "title": null });
        let result =
            json!({ "text": "y".repeat(900), "isError": false, "structured": null, "exitCode": 0, "durationMs": 1 });
        let done = json!({ "type": "tool_call_completed", "callId": "c", "result": result });
        let mut kept = holding("a", vec![ev("a", "e1", asks)]);
        kept.event(&ev("a", "e2", done));
        let events = kept.take("a").unwrap().events;
        let (P::ToolCallStarted { input, .. }, P::ToolCallCompleted { result, .. }) =
            (&events[0].payload, &events[1].payload)
        else {
            panic!()
        };
        assert_eq!(input["command"], command);
        assert_eq!(result.text.len(), 900);
    }

    #[test]
    fn it_follows_its_chat_and_an_event_that_comes_twice_is_held_once() {
        let mut kept = Kept::default();
        kept.expect("a");
        assert!(kept.follows("a"));
        kept.event(&said("a", "e2"));
        kept.event(&said("a", "e3"));
        kept.keep(snap("a", vec![said("a", "e1"), said("a", "e2")]));
        kept.event(&said("a", "e4"));
        kept.event(&said("b", "not ours"));
        assert_eq!(ids(kept.take("a")), "e1 e2 e3 e4");
        assert!(!kept.follows("b"));
    }

    #[test]
    fn what_a_long_turn_adds_is_deflated() {
        let mut kept = holding("a", vec![]);
        for n in 0..400 {
            kept.event(&ev(
                "a",
                &format!("e{n}"),
                json!({ "type": "assistant_text", "text": "the same words again ".repeat(20) }),
            ));
        }
        assert!(kept.size() < 60 * 1024, "{} bytes", kept.size());
        assert_eq!(kept.take("a").unwrap().events.len(), 400);
    }

    #[test]
    fn a_heavy_copy_asks_to_be_read_again_as_a_turn_opens() {
        let mut kept = holding("a", vec![long("a", "e1", 160 * 1024)]);
        assert!(!kept.event(&said("a", "e2")));
        assert_eq!(kept.standing("a"), Standing::Current);
        assert!(kept.event(&prompt("a", "e3")));
        assert_eq!(kept.standing("a"), Standing::Heavy);
        assert!(!kept.event(&prompt("a", "e4")), "asked for once");
        let mut light = holding("b", vec![said("b", "e1")]);
        assert!(!light.event(&prompt("b", "e2")));
    }

    #[test]
    fn the_least_recently_kept_goes_past_the_budget() {
        let mut kept = Kept::default();
        let budget = 3 * ROW;
        for id in ["a", "b", "c"] {
            kept.expect(id);
            kept.keep_within(snap(id, vec![said(id, "e")]), budget);
        }
        assert!(kept.take("a").is_none());
        assert!(kept.take("b").is_some() && kept.take("c").is_some());
        kept.expect("big");
        kept.keep_within(snap("big", vec![long("big", "e", 8 * ROW)]), budget);
        assert!(kept.take("big").is_none(), "nothing larger than the budget is kept");
    }

    #[test]
    fn one_forgotten_on_its_way_is_not_kept() {
        let mut kept = Kept::default();
        kept.expect("a");
        kept.unexpect("a");
        kept.keep(snap("a", vec![said("a", "e")]));
        assert_eq!(kept.standing("a"), Standing::Absent);
    }

    #[test]
    fn a_drop_leaves_it_behind_until_what_it_missed_is_in() {
        let mut kept = holding("a", vec![long("a", "e1", 80 * 1024)]);
        kept.dropped(|id| id == "a", |_| (IDLE, "m1".into()), 1000);
        assert_eq!(kept.standing("a"), Standing::Behind);
        assert!(kept.behind().is_empty(), "its server does not answer yet");
        kept.hears(|_| true);
        kept.event(&said("a", "e4"));
        assert_eq!(kept.behind(), ["a"]);
        assert_eq!(kept.fillable("a", 2000, 64).unwrap(), ["e1"]);
        assert_eq!(kept.fillable("a", 10 * 60 * 1000, 64), None, "too long ago");
        kept.fill("a", Lines::of([said("a", "e2"), said("a", "e3"), said("a", "e4")]));
        assert_eq!(kept.standing("a"), Standing::Current);
        assert_eq!(ids(kept.take("a")), "e1 e2 e3 e4");
    }

    #[test]
    fn only_a_task_that_neither_ran_nor_moved_missed_nothing() {
        let running = SessionStatus::InProgress;
        let missed_nothing = |was, modified: &str, now| {
            let mut kept = holding("a", vec![said("a", "e")]);
            kept.dropped(|_| true, |_| (was, modified.into()), 0);
            kept.hears(|_| true);
            let mut row = session("a", "a", "m1");
            row.status = now;
            kept.missed_nothing("a", &row)
        };
        assert!(missed_nothing(IDLE, "m1", IDLE));
        assert!(missed_nothing(SessionStatus::Completed, "m1", IDLE), "read meanwhile");
        assert!(!missed_nothing(IDLE, "m0", IDLE));
        assert!(!missed_nothing(running, "m1", IDLE));
        assert!(!missed_nothing(IDLE, "m1", running));
    }
}
