//! The slash commands omp offers, asked of a throwaway omp in the project.
//!
//! omp answers `get_available_commands` where pi answers `get_commands`, and
//! its rows carry aliases and an argument hint, which the picker draws.

use anyhow::Result;
use serde::Deserialize;
use serde_json::Value;
use std::sync::LazyLock;
use std::time::Duration;

use crate::harness::pi::rpc::HANDSHAKE_TIMEOUT;
use crate::harness::{claude_code::commands::SlashCommand, ProbeCache};

const FRESH_FOR: Duration = Duration::from_secs(120);

/// Keyed by directory: skills and project commands are found from it.
static CACHE: LazyLock<ProbeCache<Vec<SlashCommand>>> = LazyLock::new(|| ProbeCache::new(FRESH_FOR));

/// Built-ins that move the session off what Dray drew — another model or
/// effort, a new or renamed conversation, another directory — or open a
/// picker only omp's terminal can draw. Typed by hand they still go through.
const HIDDEN: [&str; 14] = [
    "model",
    "switch",
    "fast",
    "ultrafast",
    "slow",
    "effort",
    "modelpreset",
    "rename",
    "fresh",
    "handoff",
    "session",
    "move",
    "wt",
    "plan",
];

#[derive(Deserialize)]
struct Command {
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    input: Option<Input>,
}

#[derive(Deserialize)]
struct Input {
    #[serde(default)]
    hint: Option<String>,
}

#[derive(Deserialize)]
struct CommandsData {
    #[serde(default)]
    commands: Vec<Value>,
}

/// Every command omp reports for `cwd`, cached; empty on failure.
pub async fn list_commands(cwd: &str) -> Vec<SlashCommand> {
    CACHE
        .get_or_probe(cwd, || probe(cwd))
        .await
        .unwrap_or_else(|err| {
            eprintln!("[omp commands] {err:#}");
            Vec::new()
        })
}

async fn probe(cwd: &str) -> Result<Vec<SlashCommand>> {
    let (mut child, client) = super::spawn_probe(Some(cwd), "commands").await?;
    let listed = client
        .request_within("get_available_commands", Value::Null, HANDSHAKE_TIMEOUT)
        .await;
    crate::harness::pi::shutdown(&mut child, &client).await;
    Ok(read_rows(&listed?))
}

/// Row by row, so one row in a shape this build does not know costs that row
/// and never the picker.
fn read_rows(data: &Value) -> Vec<SlashCommand> {
    let Ok(answer) = serde_json::from_value::<CommandsData>(data.clone()) else {
        return Vec::new();
    };

    answer
        .commands
        .into_iter()
        .filter_map(|row| serde_json::from_value::<Command>(row).ok())
        .filter(|command| !HIDDEN.contains(&command.name.as_str()))
        .map(|command| SlashCommand {
            name: command.name,
            description: command.description.unwrap_or_default(),
            argument_hint: command.input.and_then(|i| i.hint).unwrap_or_default(),
            aliases: command.aliases,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn captured() -> Vec<SlashCommand> {
        let answer: Value = serde_json::from_str(include_str!("fixtures/commands.json")).unwrap();
        read_rows(&answer["data"])
    }

    #[test]
    fn reads_the_captured_list_with_hints_and_aliases() {
        let commands = captured();
        let compact = commands.iter().find(|c| c.name == "compact").unwrap();
        assert!(!compact.description.is_empty());
        assert!(commands.iter().any(|c| c.name == "skill:dray"));
        assert!(commands.iter().any(|c| !c.argument_hint.is_empty()));
    }

    #[test]
    fn hides_commands_that_move_the_session() {
        let commands = captured();
        for name in ["model", "effort", "fresh", "rename", "session"] {
            assert!(!commands.iter().any(|c| c.name == name), "{name} offered");
        }
    }
}
