//! The commands sent lately, newest first.

use ui_base::App;
use ui_text::slash::{inline_names, parse_slash_command, used_inline};

use crate::{Composer, listing};

const KEY: &str = "ade.recentCommands";
const KEPT: usize = 20;

pub fn list(app: &App) -> Vec<String> {
    let held = app.prefs.get(KEY).and_then(|v| v.as_array());
    held.into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect()
}

fn record(app: &mut App, name: &str) {
    let mut next = vec![name.to_string()];
    next.extend(list(app).into_iter().filter(|n| n != name));
    next.truncate(KEPT);
    app.prefs.set(KEY, next);
}

/// Notes the commands in a sent prompt: the one it opens with, then those inside.
pub fn sent(app: &mut App, session: &Composer, text: &str) {
    let text = text.trim();
    let leading = parse_slash_command(text).map(|(name, _)| name.to_string());
    let inline = listing::commands(app, session).map(|(commands, harness)| {
        let names = inline_names(commands, harness);
        used_inline(text, &names)
    });
    for name in leading.into_iter().chain(inline.into_iter().flatten()) {
        record(app, &name);
    }
}
