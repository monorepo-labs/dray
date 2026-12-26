//! Pictures and recordings from above the turns a chat holds (`lib/olderMedia.ts`).

use std::collections::{HashMap, HashSet};

use ui_base::dray_core::store::SessionPage;
use ui_base::store::place::qualify;
use ui_base::turns::Event;
use ui_base::turns::media::{Media, SessionMedia, session_media};

/// One session's log as far as the chat holds it.
#[derive(Clone, Debug)]
pub struct Held {
    pub session: String,
    pub server: String,
    pub media: Vec<SessionMedia>,
    pub older_before: Option<u64>,
}

impl Held {
    pub fn new(session: &str, server: &str, events: &[Event], older_before: Option<u64>) -> Held {
        Held {
            session: session.into(),
            server: server.into(),
            media: media_on(server, events),
            older_before,
        }
    }
}

/// What `events` show, their paths qualified for the `server` they are on.
fn media_on(server: &str, events: &[Event]) -> Vec<SessionMedia> {
    let mut media = session_media(events);
    for m in &mut media {
        match &mut m.media {
            Media::Video(path) => *path = qualify(path, server),
            Media::Image(image) => image.path = image.path.take().map(|path| qualify(&path, server)),
        }
    }
    media
}

/// What Load more read above a log: its media alone, never the events. `before`
/// is where the next page ends, `None` once the log's start is read.
#[derive(Clone, Debug, Default)]
pub struct Older {
    pub before: Option<u64>,
    pub media: Vec<SessionMedia>,
}

pub type OlderBy = HashMap<String, Older>;

/// What tells one from another: its path, or its address.
pub fn src(m: &SessionMedia) -> &str {
    match &m.media {
        Media::Video(path) => path,
        Media::Image(image) => image.path.as_deref().or(image.url.as_deref()).unwrap_or(""),
    }
}

/// Where the next page above `log` ends: the lower of Load more's place and the
/// chat's own, which may have paged further back meanwhile.
pub fn cursor(log: &Held, older: Option<&Older>) -> Option<u64> {
    let held = log.older_before?;
    match older {
        Some(older) => older.before.map(|b| b.min(held)),
        None => Some(held),
    }
}

/// Everything found so far, newest first: each log's own, then what was read above it.
pub fn all_media<'a>(logs: &'a [Held], older: &'a OlderBy) -> Vec<&'a SessionMedia> {
    let mut seen = HashSet::new();
    logs.iter()
        .flat_map(|log| {
            log.media
                .iter()
                .chain(older.get(&log.session).into_iter().flat_map(|o| &o.media))
        })
        .filter(|m| seen.insert(src(m)))
        .collect()
}

/// A Load more under way: pages read newest log first, until `want` media not
/// already shown turn up or every log is read to its start.
pub struct Loading {
    logs: Vec<Held>,
    next: OlderBy,
    seen: HashSet<String>,
    want: usize,
    found: usize,
    at: usize,
}

impl Loading {
    pub fn new(logs: Vec<Held>, older: OlderBy, want: usize) -> Loading {
        let seen = all_media(&logs, &older)
            .into_iter()
            .map(|m| src(m).to_string())
            .collect();
        let mut loading = Loading {
            logs,
            next: older,
            seen,
            want,
            found: 0,
            at: 0,
        };
        loading.enter();
        loading
    }

    /// Keeps what the chat holds of this log now: the place to read from may sit
    /// above pages the chat read back, and it lets those go at the bottom.
    fn enter(&mut self) {
        let Some(log) = self.logs.get(self.at) else { return };
        let before = cursor(log, self.next.get(&log.session));
        let held: HashSet<&str> = log.media.iter().map(src).collect();
        let kept = self.next.remove(&log.session).unwrap_or_default().media;
        let kept = kept.into_iter().filter(|m| !held.contains(src(m)));
        let media = log.media.iter().cloned().chain(kept).collect();
        self.next.insert(log.session.clone(), Older { before, media });
    }

    /// The page to read next, by session and byte, or `None` when done.
    pub fn next_page(&mut self) -> Option<(String, u64)> {
        while self.found < self.want {
            let log = self.logs.get(self.at)?;
            if let Some(before) = self.next.get(&log.session).and_then(|o| o.before) {
                return Some((log.session.clone(), before));
            }
            self.at += 1;
            self.enter();
        }
        None
    }

    /// Files the page [`Loading::next_page`] asked for.
    pub fn land(&mut self, page: SessionPage) {
        let Some(log) = self.logs.get(self.at) else { return };
        let events: Vec<Event> = page.events.into_iter().map(Event::new).collect();
        let mut fresh = media_on(&log.server, &events);
        fresh.retain(|m| self.seen.insert(src(m).to_string()));
        self.found += fresh.len();
        let held = self.next.entry(log.session.clone()).or_default();
        held.before = page.older_before;
        held.media.extend(fresh);
    }

    pub fn done(self) -> OlderBy {
        self.next
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use ui_base::store::fixture::event_json;
    use ui_base::store::place::LOCAL;

    use super::*;

    fn shot(n: u64) -> ui_base::dray_core::events::AgentEvent {
        let image = json!({ "path": format!("/p/{n}.png"), "url": null, "mimeType": "image/png" });
        let payload = json!({ "type": "user_message", "text": "", "images": [image] });
        serde_json::from_value(event_json("s", &format!("e-{n}"), n, payload)).unwrap()
    }

    fn held(session: &str, shots: &[u64], older_before: Option<u64>) -> Held {
        let events: Vec<_> = shots.iter().map(|n| Event::new(shot(*n))).collect();
        Held::new(session, LOCAL, &events, older_before)
    }

    fn page(shots: &[u64], older_before: Option<u64>) -> SessionPage {
        SessionPage {
            events: shots.iter().map(|n| shot(*n)).collect(),
            older_before,
        }
    }

    fn load(logs: &[Held], older: OlderBy, want: usize, read: impl Fn(&str, u64) -> SessionPage) -> OlderBy {
        let mut loading = Loading::new(logs.to_vec(), older, want);
        while let Some((session, before)) = loading.next_page() {
            loading.land(read(&session, before));
        }
        loading.done()
    }

    fn names(logs: &[Held], older: &OlderBy) -> Vec<String> {
        let shots = all_media(logs, older).into_iter();
        shots.map(|m| src(m)[3..].replace(".png", "")).collect()
    }

    /// Both what the chat holds and what is read above it.
    #[test]
    fn another_machines_files_are_looked_for_there() {
        let events = [Event::new(shot(4))];
        let logs = [Held::new("a", "box", &events, Some(30))];
        let all = load(&logs, OlderBy::new(), 1, |_, _| page(&[3], None));
        let found: Vec<_> = all_media(&logs, &all).into_iter().map(src).collect();
        assert_eq!(found, ["dray://box/p/4.png", "dray://box/p/3.png"]);
    }

    #[test]
    fn pages_past_empty_pages_then_on_into_the_next_log() {
        // "b" is the older log: a bot chat's earlier session.
        let read = |session: &str, before: u64| match (session, before) {
            ("a", 30) => page(&[], Some(20)),
            ("a", 20) => page(&[2, 3], None),
            ("b", 10) => page(&[0, 1], None),
            other => panic!("read {other:?}"),
        };
        let logs = [held("a", &[4], Some(30)), held("b", &[], Some(10))];

        let once = load(&logs, OlderBy::new(), 2, read);
        assert_eq!(names(&logs, &once), ["4", "3", "2"]);
        assert!(!once.contains_key("b"));

        let twice = load(&logs, once, 2, read);
        assert_eq!(names(&logs, &twice), ["4", "3", "2", "1", "0"]);
        assert_eq!(twice["a"].before, None);
        assert_eq!(twice["b"].before, None);
    }

    #[test]
    fn keeps_pictures_from_pages_the_chat_read_back_and_let_go() {
        let scrolled = [held("a", &[2, 3, 4], Some(20))];
        let older = load(&scrolled, OlderBy::new(), 2, |_, before| {
            assert_eq!(before, 20);
            page(&[0, 1], None)
        });
        let tail = [held("a", &[4], Some(30))];
        assert_eq!(names(&tail, &older), ["4", "3", "2", "1", "0"]);
    }
}
