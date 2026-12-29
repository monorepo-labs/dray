//! `lib/slash.ts`: where the composer's `/` menu opens, what it filters to, and
//! how a pick lands back in the text. Offsets are bytes, as Rune's editor counts.

use std::collections::HashSet;

use dray_core::harness::Harness;
pub use dray_core::harness::claude_code::commands::SlashCommand;

pub use crate::borrowed::parse_slash_command;
use crate::space::{is_space, word_end, word_start};
use crate::{Edited, Span};

/// The command the caret is in. A `/` counts at the start or after a space; a
/// token holding a second one is a path.
pub fn slash_span(text: &str, caret: usize) -> Option<Span> {
    if !text.is_char_boundary(caret) {
        return None;
    }
    let (start, end) = (word_start(text, caret), word_end(text, caret));
    if start == caret {
        return None;
    }
    let query = text[start..end].strip_prefix('/')?;
    (!query.contains('/')).then(|| Span {
        start,
        end,
        query: query.into(),
    })
}

/// What a `/` past the start of the message may offer. Claude Code alone
/// honours one there, and only its installed commands.
pub fn inline_commands(commands: &[SlashCommand], harness: Option<Harness>) -> Vec<&SlashCommand> {
    let installed = |c: &&SlashCommand| command_source(c) != CommandSource::Harness;
    match harness {
        Some(Harness::ClaudeCode) => commands.iter().filter(installed).collect(),
        _ => Vec::new(),
    }
}

/// Commands matching `query`, best first, in the order given where they tie.
/// `prefix_only` drops the looser matches, for a `/` mid-text.
pub fn filter_commands<'a>(
    commands: impl IntoIterator<Item = &'a SlashCommand>,
    query: &str,
    prefix_only: bool,
) -> Vec<&'a SlashCommand> {
    let query = query.to_lowercase();
    let mut found: Vec<_> = commands
        .into_iter()
        .filter_map(|c| Some((score(c, &query)?, c)))
        .filter(|(score, _)| !prefix_only || *score <= 2)
        .collect();
    found.sort_by_key(|(score, _)| *score);
    found.into_iter().map(|(_, c)| c).collect()
}

/// Lower is better.
fn score(command: &SlashCommand, query: &str) -> Option<u8> {
    let name = command.name.to_lowercase();
    let bare = name.split_once(':').map_or(name.as_str(), |(_, bare)| bare);
    if name.starts_with(query) {
        Some(0)
    } else if command.aliases.iter().any(|a| a.to_lowercase().starts_with(query)) {
        Some(1)
    } else if bare.starts_with(query) {
        Some(2)
    } else if name.contains(query) {
        Some(3)
    } else if command.description.to_lowercase().contains(query) {
        Some(4)
    } else {
        None
    }
}

/// The names of [`inline_commands`], which a mid-text `/name` is looked up in.
pub fn inline_names(commands: &[SlashCommand], harness: Option<Harness>) -> HashSet<String> {
    inline_commands(commands, harness)
        .into_iter()
        .map(|c| c.name.clone())
        .collect()
}

/// The commands of `names` used past the start of `text`, so one picked there
/// counts as recently used too.
pub fn used_inline(text: &str, names: &HashSet<String>) -> Vec<String> {
    let mut used = Vec::new();
    let mut spaced = false;
    for word in text.split_inclusive(is_space) {
        if let Some(name) = word.trim_end_matches(is_space).strip_prefix('/').filter(|_| spaced)
            && names.contains(name)
        {
            used.push(name.into());
        }
        spaced = word.ends_with(is_space);
    }
    used
}

/// Replaces the command being typed with `name`, the caret always past
/// a space.
pub fn apply_command(text: &str, span: &Span, name: &str) -> Edited {
    let head = format!("{}/{name}", &text[..span.start]);
    let tail = &text[span.end..];
    let space = if tail.starts_with(is_space) { "" } else { " " };
    // Past whatever space is there, which need not be one byte long.
    let past = tail
        .chars()
        .next()
        .filter(|_| space.is_empty())
        .map_or(1, char::len_utf8);
    Edited {
        caret: head.len() + past,
        text: format!("{head}{space}{tail}"),
    }
}

/// Where a command came from, as far as its name and description say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandSource {
    /// Came with the agent, its bundled skills included.
    Harness,
    Plugin,
    User,
}

pub fn command_source(command: &SlashCommand) -> CommandSource {
    let description = command.description.trim_end_matches(is_space);
    if command.name.contains(':') {
        CommandSource::Plugin
    } else if description.ends_with("(user)") || description.ends_with("(project)") {
        CommandSource::User
    } else {
        CommandSource::Harness
    }
}

/// A run of commands drawn together, labelled where what it holds does not say.
#[derive(Clone, Debug)]
pub struct CommandGroup<'a> {
    pub label: Option<&'static str>,
    pub items: Vec<&'a SlashCommand>,
}

/// Kept short: the menu shows seven rows at a time.
const RECENT_LIMIT: usize = 4;

/// The order with nothing typed: what was just used, what came with the agent,
/// then what was installed. A command moves into the first group, never repeats.
pub fn group_commands<'a>(commands: &[&'a SlashCommand], recent: &[String]) -> Vec<CommandGroup<'a>> {
    let by_name = |name: &String| commands.iter().rfind(|c| c.name == *name).copied();
    let used: Vec<_> = recent.iter().filter_map(by_name).take(RECENT_LIMIT).collect();
    let promoted: HashSet<&str> = used.iter().map(|c| c.name.as_str()).collect();
    let (own, installed) = commands
        .iter()
        .filter(|c| !promoted.contains(c.name.as_str()))
        .partition(|c| command_source(c) == CommandSource::Harness);
    [(Some("Recently used"), used), (None, own), (None, installed)]
        .into_iter()
        .filter(|(_, items)| !items.is_empty())
        .map(|(label, items)| CommandGroup { label, items })
        .collect()
}

#[cfg(test)]
mod tests;
