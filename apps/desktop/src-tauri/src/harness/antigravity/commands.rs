//! What the `/` picker offers for an Antigravity session.
//!
//! agy publishes its commands as `available_commands_update` with a session's
//! first prompt, not when the session opens (measured on 1.5.26): its own
//! `goal`, `compact`, `plan` and friends plus every skill it found, the
//! reader's `~/.claude/skills` included. A picked command travels as prompt
//! text, which agy expands itself.
//!
//! So there is no cheap probe: a folder nothing has run in yet borrows the list
//! from the last folder that published one, whose built-ins are the same.

use crate::harness::claude_code::commands::{first_sentence, SlashCommand};
use crate::harness::ProbeCache;
use anyhow::Result;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use super::parser::AvailableCommand;

static CACHE: LazyLock<ProbeCache<Vec<SlashCommand>>> = LazyLock::new(|| ProbeCache::new(Duration::MAX));

/// The last folder a publish landed for, for a folder with none of its own.
static LAST: Mutex<Option<String>> = Mutex::new(None);

/// What the picker draws for `cwd`: its own publish, another folder's, or
/// nothing yet.
pub async fn list_commands(cwd: &str) -> Result<Vec<SlashCommand>> {
    if let Some(hit) = CACHE.peek(cwd) {
        return Ok(hit);
    }
    let last = LAST.lock().expect("antigravity commands poisoned").clone();
    Ok(last.and_then(|dir| CACHE.peek(&dir)).unwrap_or_default())
}

/// Records what a session published. An empty publish never replaces a list.
pub fn remember(cwd: &str, published: Vec<AvailableCommand>) {
    let rows: Vec<SlashCommand> = published
        .into_iter()
        .map(|command| SlashCommand {
            description: first_sentence(&command.description),
            argument_hint: String::new(),
            aliases: Vec::new(),
            name: command.name,
        })
        .collect();
    if !rows.is_empty() {
        CACHE.insert(cwd, rows);
        *LAST.lock().expect("antigravity commands poisoned") = Some(cwd.to_string());
    }
}
