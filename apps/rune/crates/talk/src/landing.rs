//! Keeps what the reader selected in a reply still streaming in once it lands.
//! Rune knows a selection by where its texts stand and by their names, and a
//! landed reply is a row of its own. So one selected in keeps the name it was
//! written under, and stays a row, until the selection is let go.

use std::collections::HashMap;

use rune::Tx;
use serde_json::Value;
use ui_base::dray_core::events::{BlockRef, BlockType};
use ui_base::store::Streaming;

/// The replies of the chats on screen that keep the name they were written under.
#[derive(Default)]
pub struct Landing {
    writing: HashMap<String, BlockRef>,
    /// By event.
    names: HashMap<String, String>,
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
        self.names.get(event).map(String::as_str)
    }

    /// `event` came in, which left `streaming` being written in its chat. True
    /// where a reply takes or drops its name.
    pub fn heard(&mut self, event: &Value, streaming: Option<&Streaming>, tx: &Tx) -> bool {
        let Some(session) = event["sessionId"].as_str() else {
            return false;
        };
        let payload = &event["payload"];
        if payload["type"] == "delta" {
            let words = streaming.filter(|s| matches!(s.kind, BlockType::Text));
            if let Some(s) = words
                && self.writing.get(session) != Some(&s.block)
            {
                self.writing.insert(session.into(), s.block.clone());
            }
            return false;
        }
        let selected = |name: &str| {
            let inside = format!("/{}/", step(name));
            tx.text_selection()
                .is_some_and(|s| s.texts().iter().any(|t| t.path().contains(&inside)))
        };
        let mut moved = false;
        if payload["type"] == "assistant_text"
            && event["subagent"].is_null()
            && let Some(id) = event["id"].as_str()
            // Another's, such as a command's, comes in the middle of one.
            && let Some(block) = self.writing.get(session)
            && payload["block"]["index"] == block.index
            && let Some(block) = self.writing.remove(session)
        {
            let name = writing(session, &block);
            if selected(&name) {
                self.names.insert(id.into(), name);
                moved = true;
            }
        }
        let held = self.names.len();
        self.names.retain(|_, name| selected(name));
        moved || self.names.len() != held
    }
}
