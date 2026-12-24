//! Prompts another session sent (`lib/relay.ts`).

use dray_core::events::MessageSender;

/// What a remote sender's line said while trust ran one way. Still in old
/// transcripts, so still taken off.
const ONE_WAY: &str = ", which this machine cannot message back";

/// The line the server puts in front of a relayed prompt. Rebuilt from the
/// sender, never parsed out of the text: a mismatch then leaves the line drawn
/// rather than swallowing part of what was said.
pub fn sender_prefix(from: &MessageSender) -> String {
    prefix(from, "")
}

fn prefix(from: &MessageSender, wording: &str) -> String {
    let place = match from.machine.as_deref().filter(|m| !m.is_empty()) {
        Some(machine) => format!(" on {machine}{wording}"),
        None => String::new(),
    };
    let kind = if from.bot_id.as_deref().is_some_and(|b| !b.is_empty()) {
        "bot"
    } else {
        "session"
    };
    let who = format!("the Dray {kind} \"{}\" ({}){place}", from.title, from.session_id);
    if from.reply == Some(true) {
        return format!("[reply from {who} to your question, passed back by Dray; it needs no answer]\n\n");
    }
    let asks = if from.ask == Some(true) {
        "; it asks for an answer: end your turn with it, written for that bot, and Dray passes it back"
    } else {
        ""
    };
    format!("[message from {who}{asks}]\n\n")
}

/// The relayed text without the sender's line, which the row draws above it.
pub fn strip_sender<'a>(text: &'a str, from: Option<&MessageSender>) -> &'a str {
    let Some(from) = from else { return text };
    ["", ONE_WAY]
        .iter()
        .find_map(|wording| text.strip_prefix(prefix(from, wording).as_str()))
        .unwrap_or(text)
}

/// Lines a bubble shows before "Show more": one for another agent's message,
/// three for the reader's own and a routine's.
pub fn clamp_lines(from: Option<&MessageSender>) -> usize {
    match from {
        Some(from) if from.routine != Some(true) => 1,
        _ => 3,
    }
}
