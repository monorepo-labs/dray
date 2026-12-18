//! What the `/` picker offers for an added agent's session.
//!
//! ACP's `available_commands_update`, which an agent sends once a session
//! opens: each command's `name`, `description` and an optional `input.hint`.
//! A picked command travels as prompt text, `/name args`, which ACP says the
//! agent expands itself — so the first prompt holds Dray's rules back rather
//! than putting them ahead of the slash (see `driver::start_turn`).
//!
//! A live session's publish is cached per agent and folder by the read loop.
//! A folder no session has opened in yet is probed: a throwaway session there,
//! closed again (omp drops a closed session that was never prompted).

use crate::harness::claude_code::commands::{first_sentence, SlashCommand};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

#[derive(Debug, Default, Deserialize)]
struct Published {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    input: Option<Input>,
}

#[derive(Debug, Default, Deserialize)]
struct Input {
    #[serde(default)]
    hint: String,
}

/// Lists per `agent\0cwd`, and per agent the folder that last published.
static CACHE: LazyLock<Mutex<HashMap<String, Vec<SlashCommand>>>> = LazyLock::new(Default::default);
static LAST: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

fn key(agent: &str, cwd: &str) -> String {
    format!("{agent}\0{cwd}")
}

/// The picker's rows for a published list. A row with no name is dropped.
pub fn rows(published: &[Value]) -> Vec<SlashCommand> {
    published
        .iter()
        .filter_map(|v| serde_json::from_value::<Published>(v.clone()).ok())
        .filter(|c| !c.name.trim().is_empty())
        .map(|c| SlashCommand {
            name: c.name.trim().trim_start_matches('/').to_string(),
            description: first_sentence(&c.description),
            argument_hint: c.input.map(|i| i.hint).unwrap_or_default(),
            aliases: Vec::new(),
        })
        .collect()
}

/// Records what a session in `cwd` published. An empty publish never replaces
/// a list.
pub fn remember(agent: &str, cwd: &str, published: &[Value]) {
    let rows = rows(published);
    if rows.is_empty() {
        return;
    }
    CACHE.lock().unwrap().insert(key(agent, cwd), rows);
    LAST.lock().unwrap().insert(agent.to_string(), cwd.to_string());
}

/// What `cwd` itself published, without probing.
fn known(agent: &str, cwd: &str) -> Option<Vec<SlashCommand>> {
    CACHE.lock().unwrap().get(&key(agent, cwd)).cloned()
}

/// Another folder's list, for when this one can't be read: an agent's
/// built-ins are the same everywhere.
fn borrowed(agent: &str) -> Option<Vec<SlashCommand>> {
    let last = LAST.lock().unwrap().get(agent).cloned()?;
    known(agent, &last)
}

pub fn forget(agent: &str) {
    CACHE.lock().unwrap().retain(|k, _| !k.starts_with(&format!("{agent}\0")));
    LAST.lock().unwrap().remove(agent);
}

/// What the picker draws for `cwd`: its own publish, a probe's, or another
/// folder's. An error where none can be had, which the picker reads as a list
/// still to come rather than as an agent with no commands.
pub async fn list_commands(agent: &str, cwd: &str) -> anyhow::Result<Vec<SlashCommand>> {
    if let Some(hit) = known(agent, cwd) {
        return Ok(hit);
    }
    if std::path::Path::new(cwd).is_dir() {
        match super::driver::probe_commands(agent, cwd).await {
            Ok(published) => remember(agent, cwd, &published),
            Err(err) => eprintln!("[acp agent {agent} commands] {err:#}"),
        }
    }
    known(agent, cwd)
        .or_else(|| borrowed(agent))
        .ok_or_else(|| anyhow::anyhow!("{agent} published no commands for this folder"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// omp's publish, as captured: a hint rides `input.hint`.
    #[test]
    fn a_publish_reads_into_rows_with_their_hints() {
        let published = vec![
            json!({"name": "model", "description": "Show current model selection", "input": {"hint": "[model]"}}),
            json!({"name": "fast", "description": "Toggle fast service (priority tier)"}),
            json!({"description": "nameless"}),
        ];
        let rows = rows(&published);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "model");
        assert_eq!(rows[0].argument_hint, "[model]");
        assert_eq!(rows[1].argument_hint, "");
    }

    #[tokio::test]
    async fn a_folder_with_no_list_borrows_the_last_ones() {
        remember("t-agent", "/a", &[json!({"name": "init"})]);
        remember("t-agent", "/b", &[]);
        let listed = list_commands("t-agent", "/no/such/folder").await.unwrap();
        assert_eq!(listed[0].name, "init");
        forget("t-agent");
        assert!(list_commands("t-agent", "/no/such/folder").await.is_err());
    }
}
