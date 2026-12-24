import { unreached } from "@/lib/heldAnswers";
import { serverConnected } from "@/lib/servers";
import { invoke, type ServerId } from "@/lib/transport";
import type { AgentEvent, ReplyRef, SessionSnapshot } from "@/types/events";

/// A send whose server never answered may have landed all the same, so the same
/// words sent again ask that server first (#2494). iOS keeps the same
/// rule in `Store.send` and `Store.landed`.

/// What a send carries. `pressed` is a button's own prompt, such as Commit,
/// which was never in the composer.
export type Unsent = { text: string; files: string[]; replyTo: ReplyRef | null; pressed?: boolean };
type Queued = { id: string; text: string };
type Message = Unsent & {
  /// The send's own row, which names it.
  row: string;
  /// The events and queued prompts held as it went, which tell it from an older one.
  held: ReadonlySet<string>;
  queued: Queued[];
  sentAt: number;
  /// Whether it left this app at all.
  left: boolean;
  /// When it failed with no answer, by `clock`. Null while it is out.
  back: number | null;
};
/// Oldest first, by session.
const messages = new Map<string, Message[]>();
let clock = 0;

/// How long a message that left may take to reach the log, its agent having to
/// start again first.
const LANDING_MS = 10_000;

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

/// A send's place among the ones that failed, taken as the reader makes it.
export const sendTick = (): number => ++clock;

/// Remembers a message to `sessionId` as it goes out, made at `at`.
export function sendingMessage(
  sessionId: string,
  row: string,
  sent: Unsent,
  at: number,
  held: Iterable<string>,
  queued: Queued[] = [],
): void {
  // One back in the composer before this was sent has been asked after, or the
  // reader took its words out. A button's prompt leaves the composer alone.
  const others = (messages.get(sessionId) ?? []).filter(
    (m) => m.back === null || m.back > at || (sent.pressed && !m.pressed),
  );
  const message = { ...sent, row, held: new Set(held), queued, sentAt: Date.now(), left: true, back: null };
  messages.set(sessionId, [...others, message]);
}

/// A message is over: kept only where its server never answered. A refusal is
/// an answer too: the log may hold the words, written before the agent takes them.
export function messageOver(sessionId: string, row: string, error?: unknown): void {
  const all = messages.get(sessionId) ?? [];
  const message = all.find((m) => m.row === row);
  if (message && error !== undefined && unreached(error)) {
    message.back = ++clock;
    message.left = !String(error).includes("is not connected");
    return;
  }
  const rest = all.filter((m) => m !== message);
  if (rest.length) messages.set(sessionId, rest);
  else messages.delete(sessionId);
}

/// Remembers a start as it goes out.
export function sendingStart(from: StartFrom, words: string, server: ServerId, sessionId: string): void {
  starts.set(from, { words, server, sessionId, at: Date.now() });
}

/// Forgets `sessionId`'s start once its server has answered, a refusal included.
export function startAnswered(sessionId: string, error?: unknown): void {
  if (error !== undefined && unreached(error)) return;
  for (const [from, start] of starts) if (start.sessionId === sessionId) starts.delete(from);
}

/// Whether `sent`, made at `at`, holds this message, back before it.
const holds = (sent: Unsent, at: number) => (m: Message) =>
  !!m.pressed === !!sent.pressed &&
  m.back !== null &&
  m.back < at &&
  m.files.every((f) => sent.files.includes(f)) &&
  without(sent.text, m.text) !== null;

/// Whether `sent` holds words that came back from `sessionId` with no answer.
export const messageUnsure = (sessionId: string, sent: Unsent, at: number): boolean =>
  (messages.get(sessionId) ?? []).some(holds(sent, at));

/// What of `sent` the server has not had: `sent` itself where none landed.
/// `read` is its queue and its log since.
export async function notLanded(
  sessionId: string,
  sent: Unsent,
  at: number,
  read: (held: ReadonlySet<string>[]) => Promise<{ queued: Queued[]; logged: AgentEvent[] }>,
): Promise<Unsent> {
  const claimed = new Set<string>();
  // Forgotten only once all are known: a read that fails leaves the reader with
  // every word, the landed ones too, and the next try has to find them again.
  const there = new Set<string>();
  const done = () => {
    for (const row of there) messageOver(sessionId, row);
    return rest;
  };
  let rest = sent;
  for (;;) {
    const unsure = (messages.get(sessionId) ?? []).filter((m) => !there.has(m.row) && holds(rest, at)(m));
    if (!unsure.length) return done();
    const { queued, logged } = await read(unsure.map((m) => m.held));
    let landing = 0;
    for (const m of unsure) {
      if (landed(m, queued, logged, claimed)) {
        there.add(m.row);
        rest = {
          ...rest,
          text: without(rest.text, m.text) ?? rest.text,
          files: rest.files.filter((f) => !m.files.includes(f)),
          replyTo: JSON.stringify(rest.replyTo) === JSON.stringify(m.replyTo) ? null : rest.replyTo,
        };
      } else if (m.left) landing = Math.max(landing, m.sentAt + LANDING_MS - Date.now());
    }
    if (landing <= 0) return done();
    await new Promise((resolve) => setTimeout(resolve, Math.min(landing, 1000)));
  }
}

/// Whether it is queued, or logged after what was held. Each place counts for
/// one message alone, so the same words lost twice need two: it goes in `claimed`.
function landed({ text, files, held, queued: before }: Message, queued: Queued[], logged: AgentEvent[], claimed: Set<string>): boolean {
  const older = new Set(before.filter((q) => q.text === text).map((q) => q.id));
  const waits = queued.find((q) => q.text === text && !older.has(q.id) && !claimed.has(q.id));
  if (waits) {
    claimed.add(waits.id);
    return true;
  }
  // The same words queued before it are logged under a new id once they go.
  const gone = older.size - queued.filter((q) => older.has(q.id)).length;
  const since = logged.reduce((at, e, i) => (held.has(e.id) ? i + 1 : at), 0);
  // By name: its path is another where the file was uploaded.
  const names = files.map((p) => p.split(/[\\/]/).pop() ?? p);
  const found = logged.slice(since).filter(({ id, payload }) => {
    if (claimed.has(id) || payload.type !== "user_message" || payload.from) return false;
    if (payload.text === text) return files.length === 0 || payload.images.length > 0;
    // attachments.rs names a file on a line after the words, or alone.
    const words = text.trim() ? `${text}\n` : "";
    return payload.text.startsWith(words) && names.some((f) => payload.text.slice(words.length).includes(f));
  });
  if (found.length <= gone) return false;
  claimed.add(found[gone].id);
  return true;
}

/// `text` with the last whole lines that say `part` taken out. Null where none
/// do: words edited since are another message.
function without(text: string, part: string): string | null {
  if (!part) return text;
  for (let at = text.lastIndexOf(part); at >= 0; at = at > 0 ? text.lastIndexOf(part, at - 1) : -1) {
    const [before, after] = [text.slice(0, at), text.slice(at + part.length)];
    if ((before && !before.endsWith("\n")) || (after && !after.startsWith("\n"))) continue;
    return [before.trimEnd(), after.replace(/^\n+/, "")].filter(Boolean).join("\n");
  }
  return null;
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
    startAnswered(made.sessionId);
    return made;
  }
  const sessionId = again ?? crypto.randomUUID();
  sendingStart(from, words, server, sessionId);
  try {
    const answer = await send(sessionId);
    startAnswered(sessionId);
    return answer;
  } catch (e) {
    startAnswered(sessionId, e);
    throw e;
  }
}

/// For tests.
export function resetLostSends() {
  messages.clear();
  starts.clear();
}
