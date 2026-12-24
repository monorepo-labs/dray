import { unreached } from "@/lib/heldAnswers";
import { serverConnected } from "@/lib/servers";
import { invoke, type ServerId } from "@/lib/transport";
import type { AgentEvent, SessionSnapshot } from "@/types/events";

/// A send whose server never answered may have landed all the same, so the same
/// words sent again ask that server first (#2494). iOS keeps the same
/// rule in `Store.send` and `Store.landed`.

type Message = { words: string; held: ReadonlySet<string>; queued: Queued[] };
type Queued = { id: string; text: string };
const messages = new Map<string, Message>();

/// One start per place it is made from. A newer start replaces it. Its words
/// name the prompt, the place and the agent, never the model or worktree, as on
/// iOS: a pick changed meanwhile must not run the same words twice.
export type StartFrom = "task" | "issue" | "pr";
type Start = { words: string; server: ServerId; sessionId: string; at: number };
const starts = new Map<StartFrom, Start>();

/// How long a session with no prompt in its log may still be starting.
const STARTING_MS = 60_000;

/// What tells one send from another: its text and what is attached.
export const wordsOf = (text: string, paths: string[] = []): string => [text, ...paths].join("\n");

/// Remembers a message to `sessionId` as it goes out, with the ids of the events
/// and the queued prompts held then, which tell this send from an older one.
export function sendingMessage(sessionId: string, words: string, held: Iterable<string>, queued: Queued[] = []): void {
  messages.set(sessionId, { words, held: new Set(held), queued });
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
/// `files` are the names of what was attached.
export function messageLanded(
  sessionId: string,
  text: string,
  files: string[],
  queued: Queued[],
  logged: AgentEvent[],
): boolean {
  const last = messages.get(sessionId);
  if (!last) return false;
  const same = (q: Queued) => q.text === text;
  const older = new Set(last.queued.filter(same).map((q) => q.id));
  if (queued.some((q) => same(q) && !older.has(q.id))) return true;
  // The same words queued before it are logged under a new id once they go.
  const gone = older.size - queued.filter((q) => older.has(q.id)).length;
  const since = logged.reduce((at, e, i) => (last.held.has(e.id) ? i + 1 : at), 0);
  const found = logged.slice(since).filter(({ payload }) => {
    if (payload.type !== "user_message" || payload.from) return false;
    if (payload.text === text) return files.length === 0 || payload.images.length > 0;
    // attachments.rs names a file on a line after the words, or alone.
    const names = text.trim() ? `${text}\n` : "";
    return payload.text.startsWith(names) && files.some((f) => payload.text.slice(names.length).includes(f));
  });
  return found.length > gone;
}

/// The last start from `from`, where it was these words, never answered, and
/// its server can be asked.
export function unsureStart(from: StartFrom, words: string): Start | null {
  const start = starts.get(from);
  return start?.words === words && serverConnected(start.server) ? start : null;
}

/// The session that start made, where its prompt landed. The row alone proves
/// nothing, written before the agent starts: only the log does. With no row
/// yet, the id to send again under, since the server answers a second start of
/// one id with the first's session.
export async function landedStart(start: Start): Promise<{ made?: SessionSnapshot; again?: string }> {
  const made = await invoke<SessionSnapshot | null>(
    "get_session_by_id",
    { sessionId: start.sessionId, turns: 8 },
    start.server,
  );
  if (!made) return { again: start.sessionId };
  if (made.events.some((e) => e.payload.type === "user_message")) return { made };
  if (made.status === "in_progress" || Date.now() - start.at < STARTING_MS) {
    throw new Error("The task is still starting. Try again in a moment.");
  }
  return {};
}

/// Runs `send`, a start under the id it is given, unless the last one from
/// `from` was the same, went unanswered and landed: then that one's session is
/// the answer.
export async function startOnce<T>(
  from: StartFrom,
  words: string,
  server: ServerId,
  send: (sessionId: string) => Promise<T>,
): Promise<T | SessionSnapshot> {
  const unsure = unsureStart(from, words);
  const { made, again } = unsure ? await landedStart(unsure) : {};
  if (made) {
    sendAnswered(made.sessionId);
    return made;
  }
  const sessionId = again ?? crypto.randomUUID();
  sendingStart(from, words, server, sessionId);
  try {
    const answer = await send(sessionId);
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
