//! What the reader can hand a session as a button, and when (`lib/handoff.ts`).
//!
//! Every one is a prompt, sent as if typed: the agent writes the commit message
//! with the context it just worked in, and whatever goes wrong is in the chat.

use serde_json::{Value, json};
use ui_base::App;
use ui_prs::WorkStatus;

const KEY: &str = "ade.handoff";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Commit,
    Pr,
    RunServer,
}

impl Builtin {
    /// In their shipped order: commit it, then propose it, Run server last.
    pub const ALL: [Builtin; 3] = [Builtin::Commit, Builtin::Pr, Builtin::RunServer];

    /// As it is stored.
    pub const fn id(self) -> &'static str {
        match self {
            Builtin::Commit => "commit",
            Builtin::Pr => "pr",
            Builtin::RunServer => "runServer",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Builtin::Commit => "Commit",
            Builtin::Pr => "Create PR",
            Builtin::RunServer => "Run server",
        }
    }

    pub const fn prompt(self) -> &'static str {
        match self {
            Builtin::Commit => "commit your changes",
            Builtin::Pr => "create a PR",
            // "In the background" is load-bearing: a server run in a foreground
            // Bash dies with that tool's timeout.
            Builtin::RunServer => "start the dev server in the background",
        }
    }

    /// The name a press is counted under.
    pub const fn feature(self) -> &'static str {
        match self {
            Builtin::Commit => "handoff_commit",
            Builtin::Pr => "handoff_pr",
            Builtin::RunServer => "handoff_runServer",
        }
    }

    fn from_id(id: &str) -> Option<Builtin> {
        Builtin::ALL.into_iter().find(|b| b.id() == id)
    }
}

/// A button the reader added.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Custom {
    pub id: String,
    pub label: String,
    pub prompt: String,
}

impl Custom {
    /// What its button is called. Empty with neither a label nor a prompt.
    pub fn name(&self) -> String {
        match self.label.trim() {
            "" => label_from(&self.prompt),
            label => label.into(),
        }
    }
}

/// One entry in the reader's row.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// Switched on or off, never reworded: each shows by a rule about the
    /// checkout that is only right for its own words.
    Builtin(Builtin, bool),
    Custom(Custom),
}

impl Entry {
    pub fn id(&self) -> &str {
        match self {
            Entry::Builtin(b, _) => b.id(),
            Entry::Custom(c) => &c.id,
        }
    }

    fn stored(&self) -> Value {
        match self {
            Entry::Builtin(b, on) => json!({ "kind": "builtin", "id": b.id(), "on": on }),
            Entry::Custom(c) => json!({ "kind": "custom", "id": c.id, "label": c.label, "prompt": c.prompt }),
        }
    }
}

pub fn defaults() -> Vec<Entry> {
    Builtin::ALL.map(|b| Entry::Builtin(b, true)).to_vec()
}

/// A stored value read back, whatever is in there. Not a list is the defaults,
/// a bad entry in a good list is dropped alone, and a built-in the list lacks
/// is added switched on, so one a later build adds reaches every reader.
pub fn read(raw: Option<&Value>) -> Vec<Entry> {
    let Some(raw) = raw.and_then(Value::as_array) else {
        return defaults();
    };
    let mut out: Vec<Entry> = Vec::new();
    for entry in raw {
        let id = entry["id"].as_str().unwrap_or_default();
        if id.is_empty() || out.iter().any(|e| e.id() == id) {
            continue;
        }
        let words = |key: &str| entry[key].as_str().unwrap_or_default().to_string();
        match (entry["kind"].as_str(), Builtin::from_id(id)) {
            (Some("builtin"), Some(b)) => out.push(Entry::Builtin(b, entry["on"] != false)),
            (Some("custom"), None) => out.push(Entry::Custom(Custom {
                id: id.into(),
                label: words("label"),
                prompt: words("prompt"),
            })),
            _ => {}
        }
    }
    for b in Builtin::ALL {
        if !out.iter().any(|e| e.id() == b.id()) {
            out.push(Entry::Builtin(b, true));
        }
    }
    out
}

/// The reader's row, in the order it is drawn.
pub fn config(app: &App) -> Vec<Entry> {
    read(app.prefs.get(KEY))
}

pub fn save(app: &mut App, config: &[Entry]) {
    let stored: Vec<Value> = config.iter().map(Entry::stored).collect();
    app.prefs.set(KEY, stored);
}

/// What an empty label falls back to: the prompt's first three words.
pub fn label_from(prompt: &str) -> String {
    prompt.split_whitespace().take(3).collect::<Vec<_>>().join(" ")
}

/// A button of the row.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub id: String,
    /// `None` for one the reader added.
    pub builtin: Option<Builtin>,
    pub label: String,
    /// Sent as it is.
    pub prompt: String,
}

/// Whether a pull request from this checkout would hold anything. Not from the
/// default branch, nor where no remote names one. `ahead_of_base` and not
/// `ahead`, which is zero on a branch pushed in full; unknown counts as something.
fn can_open_pr(status: &WorkStatus) -> bool {
    let (Some(branch), Some(base)) = (&status.branch, &status.default_branch) else {
        return false;
    };
    branch != base && (status.dirty > 0 || status.ahead_of_base != Some(0))
}

/// The buttons a session's row draws: each built-in this checkout earns and the
/// reader has not switched off, and each of their own with something to send.
pub fn offers(status: Option<&WorkStatus>, has_pr: bool, has_session: bool, config: &[Entry]) -> Vec<Offer> {
    let repo = status.filter(|s| s.branch.is_some());
    let earned = |b: Builtin| match b {
        Builtin::Commit => repo.is_some_and(|s| s.dirty > 0),
        Builtin::Pr => !has_pr && repo.is_some_and(can_open_pr),
        Builtin::RunServer => has_session,
    };
    let offer = |entry: &Entry| match entry {
        Entry::Builtin(b, on) => (*on && earned(*b)).then(|| Offer {
            id: b.id().into(),
            builtin: Some(*b),
            label: b.label().into(),
            prompt: b.prompt().into(),
        }),
        Entry::Custom(c) => {
            let prompt = c.prompt.trim();
            (has_session && !prompt.is_empty()).then(|| Offer {
                id: c.id.clone(),
                builtin: None,
                label: c.name(),
                prompt: prompt.into(),
            })
        }
    };
    config.iter().filter_map(offer).collect()
}

#[cfg(test)]
mod tests;
