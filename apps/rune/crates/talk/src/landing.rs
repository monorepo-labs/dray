//! Keeps a reader's place in a reply still streaming in once it lands. Rune knows
//! a selection, and what a scrolled list stands at, by name, and a landed reply is
//! a row of its own. So one the reader is in keeps the name it was written under,
//! and stays a row, until they let go of it.

use std::collections::HashMap;

use rune::Tx;
use serde_json::Value;
use ui_base::dray_core::events::{BlockRef, BlockType};
use ui_base::store::Streaming;

/// The replies of the chats on screen that keep the name they were written under.
#[derive(Default)]
pub struct Landing {
    /// The block, and when it began.
    writing: HashMap<String, (BlockRef, i64)>,
    /// By event: its session, and the name.
    names: HashMap<String, (String, String)>,
}

/// What an event did to the replies' names.
#[derive(Default)]
pub struct Heard {
    /// A reply took or dropped its name.
    pub moved: bool,
    /// The reply that landed: what it was written under, and its event.
    pub landed: Option<(String, String)>,
}

/// What a reply in `session` is called while `block` of it is written.
pub fn writing(session: &str, block: &BlockRef) -> String {
    format!("live/{session}/{}/{}", block.message_id, block.index)
}

/// `name` as Rune spells it in a path.
fn step(name: &str) -> String {
    format!("#!{}", name.replace('%', "%25").replace('/', "%2F"))
}

impl Landing {
    /// What the message `event` goes on being called, where it does.
    pub fn name(&self, event: &str) -> Option<&str> {
        self.names.get(event).map(|(_, name)| name.as_str())
    }

    /// When the reply being written in `session` began, in milliseconds.
    pub fn began(&self, session: &str) -> Option<i64> {
        self.writing.get(session).map(|(_, at)| *at)
    }

    /// `event` came in at `now`, which left `streaming` being written in its chat.
    /// `reading` says whether the reader is up in the row of a session and a name, and `moving`
    /// whether they scroll in that session: a name taken by then is kept till they stop.
    pub fn heard(
        &mut self,
        event: &Value,
        streaming: Option<&Streaming>,
        now: i64,
        reading: impl Fn(&str, &str) -> bool,
        moving: impl Fn(&str) -> bool,
        tx: &Tx,
    ) -> Heard {
        let mut heard = Heard::default();
        let Some(session) = event["sessionId"].as_str() else {
            return heard;
        };
        let payload = &event["payload"];
        if payload["type"] == "delta" {
            let words = streaming.filter(|s| matches!(s.kind, BlockType::Text));
            if let Some(s) = words
                && self.writing.get(session).is_none_or(|(block, _)| *block != s.block)
            {
                self.writing.insert(session.into(), (s.block.clone(), now));
            }
            return heard;
        }
        let selected = |name: &str| {
            let inside = format!("/{}/", step(name));
            tx.text_selection()
                .is_some_and(|s| s.texts().iter().any(|t| t.path().contains(&inside)))
        };
        let held = |session: &str, name: &str| selected(name) || reading(session, name);
        if payload["type"] == "assistant_text"
            && event["subagent"].is_null()
            && let Some(id) = event["id"].as_str()
            // Another's, such as a command's, comes in the middle of one.
            && let Some((block, _)) = self.writing.get(session)
            && payload["block"]["index"] == block.index
            && let Some((block, _)) = self.writing.remove(session)
        {
            let name = writing(session, &block);
            if held(session, &name) {
                self.names.insert(id.into(), (session.into(), name.clone()));
                heard.moved = true;
            }
            heard.landed = Some((name, id.into()));
        }
        let before = self.names.len();
        self.names
            .retain(|_, (session, name)| moving(session) || held(session, name));
        heard.moved |= self.names.len() != before;
        heard
    }
}
