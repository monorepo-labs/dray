//! What each agent publishes in each folder, read once for everyone
//! (`useSlashCommands.ts`).

use std::collections::{HashMap, HashSet};

use dray_core::harness::Harness;
use dray_core::harness::claude_code::commands::SlashCommand;
use serde_json::json;

use crate::{App, error_text};

type Key = (Harness, String);

#[derive(Default)]
struct Published {
    lists: HashMap<Key, Vec<SlashCommand>>,
    asked: HashSet<Key>,
}

/// What `harness` publishes in `cwd`. `None` until it has answered.
pub fn slash_commands<'a>(app: &'a App, harness: Harness, cwd: &str) -> Option<&'a [SlashCommand]> {
    let lists = &app.part::<Published>()?.lists;
    lists.get(&(harness, cwd.to_string())).map(Vec::as_slice)
}

/// Asks for that list, unless it is here or on its way. A failed read says
/// nothing, since an agent out of reach is not one with no commands, and the next
/// call asks again: make one as the folder or the agent moves, not every frame.
pub fn ask_slash_commands(app: &mut App, harness: Harness, cwd: &str) {
    let key = (harness, cwd.to_string());
    if !app.part_mut::<Published>().asked.insert(key.clone()) {
        return;
    }
    let args = json!({ "cwd": cwd, "harness": harness });
    app.call("list_slash_commands", args, move |app, reply, _| {
        let published = app.part_mut::<Published>();
        match reply.map(serde_json::from_value) {
            Ok(Ok(list)) => drop(published.lists.insert(key, list)),
            failed => {
                published.asked.remove(&key);
                match failed {
                    Err(e) => log::warn!("could not list slash commands: {}", error_text(&e)),
                    Ok(bad) => log::warn!("the slash commands: {:?}", bad.err()),
                }
            }
        }
    });
}
