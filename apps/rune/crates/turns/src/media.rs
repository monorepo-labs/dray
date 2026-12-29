//! The pictures and recordings a chat's work produced.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use dray_core::events::{AgentEvent, AgentEventPayload as P, ImageRef};
use regex::Regex;
use serde_json::Value;

use crate::{Event, Item, Transcript};

#[derive(Clone, Debug)]
pub enum Media {
    Image(ImageRef),
    /// A recording's path.
    Video(String),
}

/// One tile of the More tab's grid.
#[derive(Clone, Debug)]
pub struct SessionMedia {
    pub media: Media,
    /// The reader attached it, rather than the agent producing it.
    pub by_you: bool,
    /// Empty where the harness sent no time.
    pub at: String,
    /// The file a tool read the picture from: the copy kept is named by an id.
    pub name: Option<String>,
}

/// Every recording a text names. Absolute paths only, whatever home they are
/// under; what comes before keeps `~/.dray/…` from reading as `/.dray/…`.
fn recordings(text: &str) -> impl Iterator<Item = &str> {
    static PATH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r##"(?m)(?:^|[\s"'`(<>\[=:@])"##,
            r##"(/[^\s"'`()<>]*/browser(?:-dev)?/recordings/[^/\s"'`()<>]+/[^/\s"'`()<>]+\.mp4)"##,
        ))
        .unwrap()
    });
    PATH.captures_iter(text).filter_map(|c| Some(c.get(1)?.as_str()))
}

/// The call's id where it runs `dray browser record stop` or `dray video add`,
/// which print a recording's path. No other output is read for one: a file that
/// only mentions a path is not a recording.
fn record_stop(event: &AgentEvent) -> Option<&str> {
    static STOP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?:^|[;&|(\n]|\s-\w*c\s+['"])\s*dray\s+(?:browser\s+record\s+stop|video\s+add)\b"#).unwrap()
    });
    let P::ToolCallStarted { call_id, input, .. } = &event.payload else {
        return None;
    };
    let runs = |v: &Value| v.as_str().is_some_and(|s| STOP.is_match(s));
    // Each harness shapes a shell command its own way, so every string is tried.
    let found = input.as_object()?.values().any(|v| match v {
        Value::Array(list) => list.iter().any(runs),
        one => runs(one),
    });
    found.then_some(call_id)
}

/// What a folded stretch of work would hide, in the order it was made. What
/// `final_text` names is left out, since the fold draws that message itself.
pub fn segment_media(items: &[Item], final_text: Option<&str>, transcript: &Transcript) -> Vec<Media> {
    let mut seen: HashSet<String> = recordings(final_text.unwrap_or("")).map(str::to_string).collect();
    let mut media = Vec::new();
    for event in items.iter().flat_map(Item::events) {
        let said = match &event.payload {
            // Read through the transcript: a prompt sent mid-call can leave the
            // result in a later stretch.
            P::ToolCallStarted { .. } => record_stop(event)
                .and_then(|id| transcript.result(id))
                .map(|r| r.text.as_str()),
            P::ToolCallCompleted { result, .. } => {
                media.extend(result.images.iter().cloned().map(Media::Image));
                None
            }
            P::AssistantText { text, .. } => Some(text.as_str()),
            _ => None,
        };
        for path in recordings(said.unwrap_or("")) {
            if seen.insert(path.into()) {
                media.push(Media::Video(path.into()));
            }
        }
    }
    media
}

/// Every picture and recording on a session's main thread, newest first.
pub fn session_media(events: &[Event]) -> Vec<SessionMedia> {
    #[derive(Default)]
    struct Found {
        media: Vec<SessionMedia>,
        seen: HashSet<String>,
    }
    impl Found {
        fn images(&mut self, list: &[ImageRef], by_you: bool, at: &str, name: Option<&String>) {
            for image in list {
                let Some(key) = image.path.as_ref().or(image.url.as_ref()).filter(|k| !k.is_empty()) else {
                    continue;
                };
                if self.seen.insert(key.clone()) {
                    let media = Media::Image(image.clone());
                    self.media.push(SessionMedia {
                        media,
                        by_you,
                        at: at.into(),
                        name: name.cloned(),
                    });
                }
            }
        }
        fn scan(&mut self, text: &str, at: &str) {
            for path in recordings(text) {
                if self.seen.insert(path.into()) {
                    let media = Media::Video(path.into());
                    self.media.push(SessionMedia {
                        media,
                        by_you: false,
                        at: at.into(),
                        name: None,
                    });
                }
            }
        }
    }

    let stops: HashSet<&str> = events.iter().filter_map(|e| record_stop(e)).collect();
    let mut read_from: HashMap<&str, String> = HashMap::new();
    let mut found = Found::default();
    for event in events.iter().filter(|e| e.subagent.is_none()) {
        let at = &event.ts;
        match &event.payload {
            // A relayed prompt came from another session, so it is the agent's.
            P::UserMessage { images, from, .. } => found.images(images, from.is_none(), at, None),
            P::ToolCallStarted { call_id, input, .. } => {
                let path = input
                    .get("file_path")
                    .filter(|v| !v.is_null())
                    .or_else(|| input.get("path"));
                if let Some(path) = path.and_then(Value::as_str) {
                    let name = path.rsplit('/').next().unwrap_or(path);
                    read_from.insert(call_id, name.into());
                }
            }
            P::ToolCallCompleted { call_id, result } => {
                let name = read_from.get(call_id.as_str()).filter(|_| result.images.len() == 1);
                found.images(&result.images, false, at, name);
                if stops.contains(call_id.as_str()) {
                    found.scan(&result.text, at);
                }
            }
            P::AssistantText { text, .. } => found.scan(text, at),
            _ => {}
        }
    }
    found.media.reverse();
    found.media
}

/// The media a bot's chat draws nowhere: tool screenshots, and a recording no
/// reply names.
pub fn hidden_in_bot_chat(events: &[Event], media: Vec<SessionMedia>) -> Vec<SessionMedia> {
    let said: Vec<&str> = events
        .iter()
        .filter(|e| e.subagent.is_none())
        .filter_map(|e| match &e.payload {
            P::AssistantText { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    media
        .into_iter()
        .filter(|m| match &m.media {
            Media::Video(path) => !said.iter().any(|t| t.contains(path.as_str())),
            Media::Image(_) => !m.by_you,
        })
        .collect()
}
