import type { MessageSender } from "@/types/events";

/// The line `attribute` in `orchestration.rs` puts in front of a relayed
/// prompt, rebuilt verbatim from the sender the event already names.
///
/// Rebuilt, never parsed. A regex over the text would have to guess where the
/// line ends, and a title holding a bracket or a reworded prefix would break it
/// *silently* — taking part of what was actually said with it. Building the
/// exact string from the same `MessageSender` the backend built it from can
/// only fail the safe way: no match, nothing stripped, the line stays drawn.
export function senderPrefix(from: MessageSender, wording = ""): string {
  const where = from.machine ? ` on ${from.machine}${wording}` : "";
  const kind = from.botId ? "bot" : "session";
  const who = `the Dray ${kind} "${from.title}" (${from.sessionId})${where}`;
  if (from.reply) return `[reply from ${who} to your question, passed back by Dray; it needs no answer]\n\n`;
  const asks = from.ask
    ? "; it asks for an answer: end your turn with it, written for that bot, and Dray passes it back"
    : "";
  return `[message from ${who}${asks}]\n\n`;
}

/// What a remote sender's line said before #760, when trust ran one way.
/// Still in transcripts, so still taken off.
const ONE_WAY = ", which this machine cannot message back";

/// The relayed text as the reader wants it — the sender's line taken off.
///
/// The prefix is for the receiving *agent*, which has no channel but the prompt
/// text. The reader has the `from` field drawn above the bubble instead, so the
/// same fact spelled out again in the first line is noise on their side.
export function stripSenderPrefix(text: string, from: MessageSender | null | undefined): string {
  if (!from) return text;

  for (const prefix of [senderPrefix(from), senderPrefix(from, ONE_WAY)]) {
    if (text.startsWith(prefix)) return text.slice(prefix.length);
  }
  return text;
}

/// How many lines a bubble shows before "Show more": one for a message another
/// agent sent, twenty for one the reader typed.
///
/// An agent's message is read through the reply it prompts, so drawn in full it
/// buries the conversation it feeds. A routine is the reader's own prompt fired
/// on a clock, not an agent speaking, so it keeps the reader's clamp.
export function clampLines(from: MessageSender | null | undefined): number {
  return from && !from.routine ? 1 : 20;
}
