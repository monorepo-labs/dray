import { unreached } from "@/lib/heldAnswers";
import { serverConnected } from "@/lib/servers";
import { invoke, type ServerId } from "@/lib/transport";
import type { AgentEvent, SessionSnapshot } from "@/types/events";

/// A send whose server never answered may have landed all the same, so the same
/// words sent again ask that server first (#2494). iOS keeps the same
/// rule in `Store.send` and `Store.landed`.

type Message = { words: string; held: ReadonlySet<string> };
const messages = new Map<string, Message>();

/// One start per place it is made from. A newer start replaces it.
export type StartFrom = "task" | "issue" | "pr";
type Start = { words: string; server: ServerId; sessionId: string; at: number };
const starts = new Map<StartFrom, Start>();

/// How long a session with no prompt in its log may still be starting.
const STARTING_MS = 60_000;

/// What tells one send from another: its text and what is attached.
export const wordsOf = (text: string, paths: string[] = []): string => [text, ...paths].join("\n");

/// Remembers a message to `sessionId` as it goes out, with the ids of the events
/// and queued prompts held then, which tell this send from an older one.
export function sendingMessage(sessionId: string, words: string, held: Iterable<string>): void {
  messages.set(sessionId, { words, held: new Set(held) });
}

/// Remembers a start as it goes out.
export function sendingStart(from: StartFrom, words: string, server: ServerId, sessionId: string): void {
  starts.set(from, { words, server, sessionId, at: Date.now() });
}

/// Forgets `sessionId`'s send once its server has answered. A refusal is an
/// answer too: its log may hold the words, written before the agent takes them.
export function sendAnswered(sessionId: string, error?: unknown): void {
  if (error !== undefined && unreached(error)) return;
  messages.delete(sessionId);
  for (const [from, start] of starts) if (start.sessionId === sessionId) starts.delete(from);
}

/// Whether the last message to `sessionId` was these words and never answered.
export const messageUnsure = (sessionId: string, words: string): boolean => messages.get(sessionId)?.words === words;

/// Whether that message landed: queued there, or logged after what was held.
export function messageLanded(
  sessionId: string,
  text: string,
  attached: boolean,
  queued: { id: string; text: string }[],
  logged: AgentEvent[],
): boolean {
  const held = messages.get(sessionId)?.held;
  if (!held) return false;
  if (queued.some((q) => q.text === text && !held.has(q.id))) return true;
  const since = logged.reduce((at, e, i) => (held.has(e.id) ? i + 1 : at), 0);
  return logged.slice(since).some(({ payload }) => {
    if (payload.type !== "user_message" || payload.from) return false;
    if (!attached) return payload.text === text;
    // An attached file is named after the words, an image sits beside them.
    return payload.text.startsWith(text) && (payload.images.length > 0 || payload.text.length > text.length);
  });
}

/// The last start from `from`, where it was these words, never answered, and
/// its server can be asked.
export function unsureStart(from: StartFrom, words: string): Start | null {
  const start = starts.get(from);
  return start?.words === words && serverConnected(start.server) ? start : null;
}

/// The session that start made, where its prompt landed. The row alone proves
/// nothing, written before the agent starts: only the log does.
export async function landedStart(start: Start): Promise<SessionSnapshot | null> {
  const made = await invoke<SessionSnapshot | null>(
    "get_session_by_id",
    { sessionId: start.sessionId, turns: 8 },
    start.server,
  );
  if (!made) return null;
  if (made.events.some((e) => e.payload.type === "user_message")) return made;
  if (made.status === "in_progress" || Date.now() - start.at < STARTING_MS) {
    throw new Error("The task is still starting. Try again in a moment.");
  }
  return null;
}

/// Runs `send`, a start of `sessionId`, unless the last one from `from` was the
/// same, went unanswered and landed: then that one's session is the answer.
export async function startOnce<T>(
  from: StartFrom,
  words: string,
  server: ServerId,
  sessionId: string,
  send: () => Promise<T>,
): Promise<T | SessionSnapshot> {
  const unsure = unsureStart(from, words);
  const made = unsure && (await landedStart(unsure));
  if (made) {
    sendAnswered(made.sessionId);
    return made;
  }
  sendingStart(from, words, server, sessionId);
  try {
    const answer = await send();
    sendAnswered(sessionId);
    return answer;
  } catch (e) {
    sendAnswered(sessionId, e);
    throw e;
  }
}

/// For tests.
export function resetLostSends() {
  messages.clear();
  starts.clear();
}
