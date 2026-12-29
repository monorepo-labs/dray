//! The commands a message may name past its start, which colour as they do in
//! the composer (`useKnownSlashCommands`).

use std::collections::{HashMap, HashSet};

use ui_base::dray_core::harness::Harness;
use ui_base::{App, json};
use ui_text::slash::{SlashCommand, inline_names};

use crate::Talk;

/// By folder. `None` while a read is out.
pub(crate) type Commands = HashMap<String, Option<HashSet<String>>>;

/// The folder to read, where the session's agent is Claude Code: only it runs a
/// command in the middle of a text.
fn folder<'a>(app: &'a App, session: &str) -> Option<&'a str> {
    let of = app.store.session(session)?;
    (of.harness == Harness::ClaudeCode && !of.cwd.is_empty()).then_some(&of.cwd)
}

/// Reads what `session`'s agent publishes, once a folder. For when its chat
/// comes on screen.
pub fn ask_commands(app: &mut App, session: &str) {
    let Some(cwd) = folder(app, session).map(String::from) else {
        return;
    };
    let held = &mut app.part_mut::<Talk>().commands;
    if held.contains_key(&cwd) {
        return;
    }
    held.insert(cwd.clone(), None);
    let args = json!({ "cwd": cwd, "harness": Harness::ClaudeCode });
    app.call("list_slash_commands", args, move |app, reply, _| {
        let all = reply
            .ok()
            .and_then(|r| serde_json::from_value::<Vec<SlashCommand>>(r).ok());
        let held = &mut app.part_mut::<Talk>().commands;
        match all {
            Some(all) => drop(held.insert(cwd, Some(inline_names(&all, Some(Harness::ClaudeCode))))),
            // Asked again the next time this folder comes up.
            None => drop(held.remove(&cwd)),
        }
    });
}

/// What [`ask_commands`] heard for `session`.
pub(crate) fn commands<'a>(app: &'a App, session: &str) -> Option<&'a HashSet<String>> {
    app.part::<Talk>()?.commands.get(folder(app, session)?)?.as_ref()
}
