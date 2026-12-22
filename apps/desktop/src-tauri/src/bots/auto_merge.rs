//! Auto merge (#1770): a bot the reader lets merge pull requests itself, in
//! every repo. A real permission in the agent's own settings, never a line in
//! the prompt: a prompt rule is advice the model may drop, and the stance's
//! classifier may still ask. The file is the only record, so it cannot
//! disagree with what the agent runs on.

use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{Map, Value};

use crate::{session::Harness, sink::Sink, store::write_atomic, Fail};

/// Claude Code's allow rule for the merge command, whatever its flags, so
/// `gh pr merge --auto` too, which waits on required reviews and checks.
pub const RULE: &str = "Bash(gh pr merge:*)";
/// Written beside [`RULE`]: `--admin` merges past required reviews, which
/// Auto merge never grants. Measured: the allow alone lets it run, and this
/// stops it wherever the flag sits.
pub const DENY: &str = "Bash(gh pr merge *--admin*)";
/// Claude Code's local project settings in the bot folder. Not the shared
/// `settings.json`: measured on 2.x under `-p`, an allow rule there is ignored
/// and the call still asks, where the same rule here lets it run.
const SETTINGS: &str = ".claude/settings.local.json";

/// Whether `harness` takes a durable allow rule for `gh pr merge` in the bot's
/// folder. Claude Code alone, so the switch is hidden elsewhere: Codex reads a
/// folder's `.codex/rules` only once the global config trusts the folder,
/// OpenCode's project rule is replaced by the stance Dray injects, fx keeps
/// rules in its global settings, grok's folder rule is unmeasured, and pi
/// never asks at all, so a switch there would gate nothing.
pub fn speaks(harness: Harness) -> bool {
    matches!(harness, Harness::ClaudeCode)
}

/// The folder's Claude Code settings, or an empty object where there are none.
/// A file that does not parse is an error, so a switch never overwrites it.
async fn read(dir: &Path) -> Result<Map<String, Value>> {
    let path = dir.join(SETTINGS);
    let raw = match tokio::fs::read_to_string(&path).await {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    if raw.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str(&raw).with_context(|| format!("{} is not valid JSON", path.display()))? {
        Value::Object(map) => Ok(map),
        _ => anyhow::bail!("{} is not a JSON object", path.display()),
    }
}

/// Whether the bot in `dir` may merge on its own.
pub async fn is_on(dir: &Path) -> bool {
    let Ok(settings) = read(dir).await else { return false };
    allows(&settings)
}

fn allows(settings: &Map<String, Value>) -> bool {
    settings
        .get("permissions")
        .and_then(|p| p.get("allow"))
        .and_then(Value::as_array)
        .is_some_and(|allow| allow.iter().any(|r| r.as_str() == Some(RULE)))
}

/// Adds or removes [`RULE`] and [`DENY`], leaving every other setting as it was.
pub async fn write(dir: &Path, on: bool) -> Result<()> {
    let mut settings = read(dir).await?;
    let permissions = settings.entry("permissions").or_insert_with(|| Value::Object(Map::new()));
    let permissions = permissions.as_object_mut().context("`permissions` in the bot's Claude settings is not an object")?;
    for (list, rule) in [("allow", RULE), ("deny", DENY)] {
        let rules = permissions.entry(list).or_insert_with(|| Value::Array(vec![]));
        let rules = rules.as_array_mut().with_context(|| format!("`permissions.{list}` in the bot's Claude settings is not a list"))?;
        rules.retain(|r| r.as_str() != Some(rule));
        if on {
            rules.push(Value::String(rule.into()));
        }
    }
    tokio::fs::create_dir_all(dir.join(".claude")).await?;
    write_atomic(&dir.join(SETTINGS), format!("{}\n", serde_json::to_string_pretty(&settings)?)).await
}

/// The agent the bot's chat runs on now, or would start on.
pub async fn harness_of(bot: &super::Bot) -> Option<Harness> {
    match super::chat_of(bot).await {
        Some(chat) => Some(chat.harness),
        None => match super::last_session_of(bot).await {
            Some(last) => Some(last.harness),
            None => bot.first_pick.as_ref().map(|p| p.harness),
        },
    }
}

/// What a bot's listing says about auto merge: `None` where its agent cannot
/// take the permission, else whether it is on.
pub async fn state(bot: &super::Bot) -> Option<bool> {
    // A bot that has never run starts on Claude Code, the app's default.
    let harness = harness_of(bot).await.unwrap_or(Harness::ClaudeCode);
    if !speaks(harness) {
        return None;
    }
    Some(is_on(Path::new(&bot.path)).await)
}

/// The card's and Settings' switch: lets `id` merge pull requests itself, or
/// takes that back. No respawn: a running Claude Code picks the change up
/// before its next tool call, measured both ways.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn set_bot_auto_merge(id: String, on: bool, sink: Sink) -> Result<(), Fail> {
    let bot = super::find_bot(&id).await?;
    if on && !harness_of(&bot).await.is_none_or(speaks) {
        return Err(anyhow::anyhow!("{}'s agent has no way to allow merging on its own", bot.name).into());
    }
    write(Path::new(&bot.path), on).await?;
    sink.emit(super::BOTS_CHANGED, ()).ok();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("dray-auto-merge-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn adds_and_removes_the_rule_keeping_the_rest() {
        let dir = tempdir();
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::write(
            dir.join(SETTINGS),
            r#"{"model":"haiku","permissions":{"allow":["Bash(ls:*)"],"deny":["WebFetch"]}}"#,
        )
        .unwrap();
        assert!(!is_on(&dir).await);
        write(&dir, true).await.unwrap();
        assert!(is_on(&dir).await);
        write(&dir, true).await.unwrap();
        let on: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(SETTINGS)).unwrap()).unwrap();
        assert_eq!(on["permissions"]["allow"], serde_json::json!(["Bash(ls:*)", RULE]), "added once");
        assert_eq!(on["permissions"]["deny"], serde_json::json!(["WebFetch", DENY]), "with --admin refused");
        write(&dir, false).await.unwrap();
        let off: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(SETTINGS)).unwrap()).unwrap();
        assert_eq!(off["permissions"]["allow"], serde_json::json!(["Bash(ls:*)"]));
        assert_eq!(off["permissions"]["deny"], serde_json::json!(["WebFetch"]));
        assert_eq!(off["model"], "haiku");
    }

    #[tokio::test]
    async fn writes_the_file_where_there_is_none() {
        let dir = tempdir();
        write(&dir, true).await.unwrap();
        assert!(is_on(&dir).await);
    }

    #[tokio::test]
    async fn never_overwrites_a_file_it_cannot_read() {
        let dir = tempdir();
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::write(dir.join(SETTINGS), "{ not json").unwrap();
        assert!(write(&dir, true).await.is_err());
        assert_eq!(std::fs::read_to_string(dir.join(SETTINGS)).unwrap(), "{ not json");
    }
}
