import { stripSenderPrefix } from "@/lib/relay";
import { drawsFailure, drawsSecretAnswer } from "@/lib/transcript";
import type { AgentEvent, Harness, LearnedFile } from "@/types/events";
import type { JsonValue } from "@/types/serde_json/JsonValue";

/// One row of a bot's chat. A bot is talked to like a person, so its chat draws
/// the conversation and the tasks it started, never the tool calls between.
export type BotItem =
  /// `reaction` is the bot's emoji on it, the newest where it reacted twice.
  | { kind: "user"; event: AgentEvent; reaction?: string }
  /// `repliedTo`: the bots whose `--ask` this reply answers, since Dray passes
  /// a turn's last words back to each (bots/talk.rs).
  | { kind: "assistant"; event: AgentEvent; repliedTo?: AskingBot[] }
  /// An error, or a turn that failed: drawn as the transcript draws them, since
  /// a bot turn that fails before answering otherwise ends with no word why.
  | { kind: "notice"; event: AgentEvent }
  /// A task's pull request, posted by `dray session merge-card`, or issues
  /// posted by `dray session issue-card`.
  | { kind: "card"; event: AgentEvent }
  | { kind: "task"; key: string; sessionId: string; ts: string; title?: string }
  | { kind: "report"; event: AgentEvent; sessionId: string; title: string }
  | { kind: "sent"; key: string; target: string; text: string; ts: string }
  /// A message from another bot, by `dray bot send` or a send to its chat.
  | { kind: "botMessage"; event: AgentEvent; botId: string; title: string }
  /// A message this bot sent another, `bot` being the name or id it used.
  /// `botId` is the one the CLI printed, absent from a send made before it did.
  | { kind: "botSent"; key: string; bot: string; botId?: string; text: string; ts: string }
  /// Where the chat moved to another agent: one session ends and the next begins.
  /// One file a turn changed in the bot's instructions, skills or memory, with
  /// whether the reader has since undone it.
  | { kind: "learned"; key: string; sessionId: string; commit: string; file: LearnedFile; undone: boolean; ts: string };

/// A bot that asked this one something with `dray bot send --ask`.
export type AskingBot = { botId: string; title: string };

/// One session of a bot's chat. An agent switch starts a new one, and the chat
/// draws them all in order.
export type BotSegment = { sessionId: string; harness: Harness; created: string; events: readonly AgentEvent[] };

/// The sessions a bot chat draws, oldest first: the newest, and each one before
/// it only once the one after it is read back to its start. The chat opens on
/// its tail and reads further back as the reader scrolls, so drawing an earlier
/// session sooner would open a gap the reader could not see.
export function drawnSegments<T extends { olderBefore?: number | null }>(segments: readonly T[]): T[] {
  let from = segments.length - 1;
  while (from > 0 && segments[from].olderBefore == null) from--;
  return segments.slice(Math.max(from, 0));
}

/// Where a bot chat draws from when it shows its last `turns` turns: the index of
/// the main-thread message opening the oldest of them, or 0 with fewer held. A
/// turn is cut only there, so a task's `dray session new` and the id it printed
/// never land on opposite sides of the cut. A queued message is no cut: it
/// lands inside a running turn, between a call and its result.
export function lastTurns(events: readonly AgentEvent[], turns: number): number {
  for (let i = events.length - 1; i > 0; i--) {
    const { subagent, payload } = events[i];
    if (!subagent && payload.type === "user_message" && !payload.queued && --turns === 0) return i;
  }
  return 0;
}

/// Where a bot chat drawing from `from` draws from once it grows by `turns`
/// turns above it, or 0 at the start of what is held.
export function earlierTurns(events: readonly AgentEvent[], from: number, turns: number): number {
  return lastTurns(events.slice(0, from), turns);
}

/// The rows of a bot's whole chat, its sessions oldest first. An agent switch
/// draws nothing: the reader just picked the agent (#1414).
export function chatItems(segments: readonly BotSegment[]): BotItem[] {
  return segments.flatMap((segment) => botItems(segment.events));
}

/// When an item happened, for the chat's time labels — never its order, which
/// is the log's.
export function itemTime(item: BotItem | BotRow): string {
  if (item.kind === "talk") return itemTime(item.items[0]);
  return "event" in item ? item.event.ts : item.ts;
}

/// The pause after which a chat says the time again, as a messenger does.
const TIME_GAP_MS = 15 * 60_000;

/// Whether `row` opens with a time label: the first one does, and any after a
/// pause of `TIME_GAP_MS` or more since the one before.
export function startsTimeRun(prev: string | null, at: string): boolean {
  if (prev === null) return true;
  return Date.parse(at) - Date.parse(prev) >= TIME_GAP_MS;
}

/// A messenger's time label, vaguer with age: "Today 18:44", "Yesterday 18:44",
/// "Tuesday 18:44" within the week, "Tue, Nov 10 18:21" before it, with the
/// year once it is not this one. A 24-hour clock, as the sidebar keeps.
export function chatTime(iso: string, now = new Date()): string {
  const at = new Date(iso);
  const clock = at.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
  const day = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((day(now) - day(at)) / 86_400_000);
  if (days === 0) return `Today ${clock}`;
  if (days === 1) return `Yesterday ${clock}`;
  if (days > 1 && days < 7) return `${at.toLocaleDateString([], { weekday: "long" })} ${clock}`;
  const date = at.toLocaleDateString([], {
    weekday: "short",
    month: "short",
    day: "numeric",
    ...(at.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
  });
  return `${date} ${clock}`;
}

const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/i;
const STARTS_SESSION = /\bdray\s+(session\s+new|new)\b/;
const TASK_ID = new RegExp(`^\\s*(${UUID.source})\\s*$`, "im");
/// A session id, or a prefix of one long enough to name it, as `taskOf` takes.
const SESSION_ID = /^[0-9a-f][0-9a-f-]{7,}$/i;
/// Where a `dray` command may start; the words after it say whether it sends.
const DRAY = /\bdray(?=[ \t])/g;
/// What `dray bot send` prints, in `apps/cli/src/bot.rs`.
const BOT_SENT = new RegExp(`^(?:Sent to|Queued for) bot ".*" \\((${UUID.source})\\)\\.$`, "gim");

/// The message a shell word carries: a heredoc fed through `$(cat <<EOF …)`,
/// a single- or double-quoted string, or a bare word. Best effort, since it is
/// only ever drawn: a shape it misreads shows the raw text, never a wrong task.
export function shellMessage(word: string): string {
  return shellWord(word).value;
}

/// The shell word `text` starts with, and how much of `text` it took.
function shellWord(text: string): { value: string; length: number } {
  const heredoc = text.match(/^"?\$\(cat\s+<<-?\s*['"]?(\w+)['"]?\n([\s\S]*?)\n\s*\1\s*\n?\s*\)/);
  if (heredoc) {
    const closed = text.startsWith('"') && text[heredoc[0].length] === '"';
    return { value: heredoc[2], length: heredoc[0].length + (closed ? 1 : 0) };
  }
  if (text.startsWith("'")) {
    let out = "";
    let i = 1;
    while (i < text.length) {
      if (text.startsWith("'\\''", i)) {
        out += "'";
        i += 4;
      } else if (text[i] === "'") {
        return { value: out, length: i + 1 };
      } else {
        out += text[i++];
      }
    }
    return { value: out, length: text.length };
  }
  if (text.startsWith('"')) {
    let out = "";
    for (let i = 1; i < text.length; i++) {
      if (text[i] === "\\" && i + 1 < text.length) out += text[++i];
      else if (text[i] === '"') return { value: out, length: i + 1 };
      else out += text[i];
    }
    return { value: out, length: text.length };
  }
  // Quotes inside a bare word stay in it, so `--machine="my vps"` is one word.
  const bare = text.match(/^(?:[^\s'";&|]|'[^']*'|"(?:\\[\s\S]|[^"\\])*")*/)![0];
  return { value: bare, length: bare.length };
}

/// A heredoc from its `<<` through its closing word, as `$(cat <<EOF …)` puts
/// one inside a quoted word. Sticky, so it is tried only where the scan stands.
const HEREDOC = /<<-?[ \t]*(['"]?)(\w+)\1[^\n]*\n[\s\S]*?\n[ \t]*\2(?=[ \t]*(?:\n|\)|$))/y;
/// A `$(cat ` that may open a heredoc inside double quotes, sticky as above.
const SUBSHELL = /\$\(\s*\w+\s+/y;
/// A heredoc's `<<WORD` alone: its body starts at the next newline, and the
/// rest of its own line is still commands. Never a `<<<` herestring.
const OPENER = /(?<!<)<<(?!<)-?[ \t]*(?:'([^'\n]+)'|"([^"\n]+)"|([^\s'"<>;&|()]+))/y;

/// The length of the match of sticky `re` at `at`, or 0.
function stuck(re: RegExp, cmd: string, at: number): number {
  re.lastIndex = at;
  return re.exec(cmd)?.[0].length ?? 0;
}

/// `cmd` with every quoted string, escape and heredoc blanked to spaces, so a
/// `dray … send` spelled inside a message is never read as a command — a brief
/// that named `dray session send` drew a send to nobody. One pass left to right,
/// so a `<<` inside quotes opens nothing. Same length, so an index into it is
/// an index into `cmd`.
function unquoted(cmd: string): string {
  let out = "";
  let i = 0;
  const blank = (end: number) => {
    out += cmd.slice(i, end).replace(/[^\n]/g, " ");
    i = end;
  };
  /// Heredocs opened on the current line, whose bodies follow it in order.
  const bodies: string[] = [];
  while (i < cmd.length) {
    const c = cmd[i];
    OPENER.lastIndex = i;
    const open = c === "<" ? OPENER.exec(cmd) : null;
    if (open) {
      bodies.push(open[1] ?? open[2] ?? open[3]);
      blank(i + open[0].length);
    } else if (c === "\n" && bodies.length > 0) {
      out += cmd[i++];
      for (const word of bodies.splice(0)) {
        const escaped = word.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
        const close = new RegExp(`^[ \\t]*${escaped}[ \\t]*$\\n?`, "m").exec(cmd.slice(i));
        // Unclosed, bash reads the body to the end of input and runs none of it.
        blank(close ? i + close.index + close[0].length : cmd.length);
      }
    } else if (c === "\\") blank(Math.min(i + 2, cmd.length));
    else if (c === "'") {
      const end = cmd.indexOf("'", i + 1);
      blank(end < 0 ? cmd.length : end + 1);
    } else if (c === '"') {
      let j = i + 1;
      while (j < cmd.length && cmd[j] !== '"') {
        const sub = cmd[j] === "$" ? stuck(SUBSHELL, cmd, j) : 0;
        const inner = sub ? stuck(HEREDOC, cmd, j + sub) : 0;
        j += cmd[j] === "\\" ? 2 : inner ? sub + inner : 1;
      }
      blank(Math.min(j + 1, cmd.length));
    } else out += cmd[i++];
  }
  return out;
}

/// The words of the one `dray` command whose arguments start at `at`, with the
/// send commands' options taken out wherever clap lets them sit: the global
/// `--machine <name>` or `--machine=<name>` (apps/cli/src/main.rs), `bot
/// send`'s `--ask` (apps/cli/src/bot.rs), and a `--` ending them. Stops at the
/// command's end or once it holds a send's target and message, never reading
/// past the message; `null` for `--help`, which sends nothing.
function drayWords(cmd: string, at: number): string[] | null {
  const words: string[] = [];
  let options = true;
  let machine = false;
  // `send <target> <message>`, or `session send …` and `bot send …`.
  while (words.length < (words[0] === "send" ? 3 : 4)) {
    // A `\` line continuation is space to the shell.
    while (cmd[at] === " " || cmd[at] === "\t" || cmd.startsWith("\\\n", at)) at += cmd[at] === "\\" ? 2 : 1;
    if (at >= cmd.length || ";&|\n".includes(cmd[at])) break;
    const word = shellWord(cmd.slice(at));
    if (word.length === 0) break;
    at += word.length;
    const v = word.value;
    if (machine) machine = false;
    else if (!options) words.push(v);
    else if (v === "--") options = false;
    else if (v === "--machine") machine = true;
    else if (v === "-h" || v === "--help") return null;
    else if (v !== "--ask" && !v.startsWith("--machine=")) words.push(v);
  }
  return words;
}

/// Every `dray session send` and `dray bot send` in one command the bot ran —
/// one command often carries several, joined by `&&` — each with who to, what
/// it said, and whether it went to a bot. A task is named by its id or an id
/// prefix, so a session send to anything else — a loop's `"$id"`, a word
/// misread — is skipped rather than drawn as a task that opens nothing.
export function sentMessages(cmd: string): { target: string; text: string; bot?: true }[] {
  const out: { target: string; text: string; bot?: true }[] = [];
  for (const m of unquoted(cmd).matchAll(DRAY)) {
    const words = drayWords(cmd, m.index + m[0].length);
    if (!words) continue;
    // `dray send` is `dray session send` spelled short.
    const bot = words[0] === "bot";
    const path = words[0] === "send" ? 1 : (bot || words[0] === "session") && words[1] === "send" ? 2 : 0;
    const [target, text] = words.slice(path);
    if (!path || text === undefined || (!bot && !SESSION_ID.test(target))) continue;
    out.push(bot ? { target, text, bot: true } : { target, text });
  }
  return out;
}

function command(input: JsonValue): string | null {
  if (!input || typeof input !== "object" || Array.isArray(input)) return null;
  const value = (input as Record<string, JsonValue>).command;
  if (typeof value === "string") return value;
  if (Array.isArray(value)) return value.filter((v) => typeof v === "string").join(" ");
  return null;
}

/// Where unread replies begin: the first of the bot's replies after the
/// reader's own last message, the point they had read up to.
export function firstUnread(items: readonly BotItem[]): string | null {
  let mark: string | null = null;
  for (const item of items) {
    if (item.kind === "user") {
      mark = null;
    } else if (item.kind === "assistant" && mark === null) {
      mark = item.event.id;
    }
  }
  return mark;
}

/// Where unread replies begin among the items the chat held when it opened,
/// `upTo` being the last of them. `undefined` while not yet known: the reader's
/// last message may sit above what is loaded, so it is settled once one of
/// theirs is loaded or the whole chat is (`complete`).
export function unreadStart(items: readonly BotItem[], upTo: string | null, complete: boolean): string | null | undefined {
  if (upTo === null) return null;
  const end = items.findIndex((i) => itemKey(i) === upTo);
  const seen = end < 0 ? items : items.slice(0, end + 1);
  if (!complete && !seen.some((i) => i.kind === "user")) return undefined;
  return firstUnread(seen);
}

/// Messages between the bot and its tasks, one way or the other.
export type TalkItem = Extract<BotItem, { kind: "report" | "sent" }>;
/// What a bot's chat draws: its items, with each run of messages between the
/// bot and its tasks that nothing else interrupts folded into one line.
export type BotRow = Exclude<BotItem, TalkItem> | { kind: "talk"; key: string; items: TalkItem[] };

/// Folds each uninterrupted run of messages between the bot and its tasks into
/// one row, the way a chat collapses a burst of messages to several people.
export function botRows(items: readonly BotItem[]): BotRow[] {
  const rows: BotRow[] = [];
  for (const item of items) {
    if (item.kind !== "report" && item.kind !== "sent") {
      rows.push(item);
      continue;
    }
    const last = rows[rows.length - 1];
    if (last?.kind === "talk") last.items.push(item);
    else rows.push({ kind: "talk", key: item.kind === "report" ? item.event.id : item.key, items: [item] });
  }
  return rows;
}

/// Whether `text` holds anything a reader could see: whitespace and format
/// characters (zero-width spaces and joiners) alone are no reply. Keep in step
/// with `has_text` in events.rs, which decides Done, unread and the preview.
export function hasText(text: string): boolean {
  return !/^[\p{White_Space}\p{Cf}]*$/u.test(text);
}

/// The rows of a bot's chat, in log order.
///
/// A task is the `task_started` the server logs as it creates one. A log from
/// before that event has only the bot's `dray session new` call and the id it
/// prints alone on its first stdout line, read as a fallback for an id no
/// event names, so no task draws twice.
export function botItems(events: readonly AgentEvent[]): BotItem[] {
  const starts = new Set<string>();
  const sends = new Map<string, ReturnType<typeof sentMessages>>();
  const items: BotItem[] = [];
  const undone = undoneLessons(events);
  const reactions = reactionsOf(events);
  // Merging from a card settles the task, which takes it off the active index
  // `taskOf` reads, so its start line is named from the card.
  const cardTitles = new Map(
    events.flatMap(({ payload }) => (payload.type === "merge_card" ? [[payload.taskId, payload.title] as const] : [])),
  );
  const announced = new Set(events.flatMap(({ payload }) => (payload.type === "task_started" ? [payload.taskId] : [])));
  // Inside a turn Dray's review opened, whose words are for nobody: told to
  // write no reply, the bot sometimes explains itself anyway. It ends with
  // that turn, since a hand-back's turn logs no prompt to end it (#2239).
  let review = false;
  // Asks this turn will answer, and where each landed: the server passes the
  // turn's last reply back unless the bot wrote to the asker itself, by bot
  // or into its chat by session id (`talk::answered`).
  let asks: (AskingBot & { at: number; chat: string })[] = [];
  for (const event of events) {
    if (event.subagent) continue;
    const p = event.payload;
    if (p.type === "user_message") {
      review = !!p.kickoff && p.text.startsWith(REVIEW);
      if (p.from?.botId && p.from.ask) {
        asks.push({ botId: p.from.botId, title: p.from.title, at: items.length, chat: p.from.sessionId.toLowerCase() });
      }
      // A task's report-back is the bot's input, not the reader's: the bot's
      // reply carries what it said, so the chat names who wrote and folds the rest.
      if (p.from?.botId) items.push({ kind: "botMessage", event, botId: p.from.botId, title: p.from.title });
      else if (p.from) items.push({ kind: "report", event, sessionId: p.from.sessionId, title: p.from.title });
      else if (!p.kickoff) items.push({ kind: "user", event, reaction: reactions.get(event.id) });
    } else if (p.type === "assistant_text") {
      if (hasText(p.text) && !review) items.push({ kind: "assistant", event });
    } else if (p.type === "error" || p.type === "notice") {
      items.push({ kind: "notice", event });
    } else if (p.type === "merge_card" || p.type === "issue_card") {
      items.push({ kind: "card", event });
    } else if (p.type === "secret_answered" && drawsSecretAnswer(p.outcome)) {
      items.push({ kind: "notice", event });
    } else if (p.type === "task_started") {
      const title = cardTitles.get(p.taskId) ?? p.title;
      items.push({ kind: "task", key: event.id, sessionId: p.taskId, ts: event.ts, title });
    } else if (p.type === "learned") {
      for (const file of p.files) {
        items.push({
          kind: "learned",
          key: `${event.id}:${file.path}`,
          sessionId: event.sessionId,
          commit: p.commit,
          file,
          undone: undone.has(lessonKey(p.commit, file.path)),
          ts: event.ts,
        });
      }
    } else if (p.type === "turn_completed" && drawsFailure(p)) {
      // The harness says the failure twice, as text and on the turn; the red
      // row wins, as in the transcript.
      const last = items[items.length - 1];
      const sentence = p.finalText?.trim();
      if (
        sentence &&
        last?.kind === "assistant" &&
        last.event.payload.type === "assistant_text" &&
        last.event.payload.text.trim() === sentence
      ) {
        items.pop();
      }
      items.push({ kind: "notice", event });
    } else if (p.type === "tool_call_started") {
      const cmd = command(p.input);
      if (cmd && STARTS_SESSION.test(unquoted(cmd))) starts.add(p.callId);
      const sent = cmd ? sentMessages(cmd) : [];
      if (sent.length > 0) sends.set(p.callId, sent);
    } else if (p.type === "tool_call_completed" && !p.result.isError) {
      // One command can both start a task and send, so each is read on its own.
      if (starts.has(p.callId)) {
        // `dray session new` prints the id alone on its line, unlike a send's.
        const id = p.result.text.match(TASK_ID)?.[1];
        if (id && !announced.has(id)) items.push({ kind: "task", key: p.callId, sessionId: id, ts: event.ts, title: cardTitles.get(id) });
      }
      // `dray bot send` names the bot it reached on a line of its own, one per
      // send in order; its id still names the bot after a rename. Matched on
      // that line alone, since anything else in the command may print ids.
      const ids = [...p.result.text.matchAll(BOT_SENT)].map((m) => m[1]);
      sends.get(p.callId)?.forEach(({ bot, target, text }, i) => {
        const key = `${p.callId}:${i}`;
        if (bot) {
          const botId = ids.shift();
          const to = target.toLowerCase();
          asks = asks.filter((a) => a.botId !== botId && a.botId !== target && a.title.toLowerCase() !== to);
          items.push({ kind: "botSent", key, bot: target, botId, text, ts: event.ts });
        } else {
          asks = asks.filter((a) => !a.chat.startsWith(target.toLowerCase()));
          items.push({ kind: "sent", key, target, text, ts: event.ts });
        }
      });
    }
    if (p.type === "turn_completed") {
      review = false;
      let last = items.length - 1;
      while (last >= 0 && items[last].kind !== "assistant") last--;
      const reply = items[last];
      const answered = asks.filter((a) => a.at <= last);
      if (reply?.kind === "assistant" && answered.length > 0 && !drawsFailure(p)) {
        items[last] = { ...reply, repliedTo: answered.map(({ botId, title }) => ({ botId, title })) };
      }
      asks = [];
    }
  }
  return items;
}

/// The bot's reaction on each message it reacted to, by message id. Read whole
/// before the rows, since a reaction lands after its message; the newest wins.
function reactionsOf(events: readonly AgentEvent[]): Map<string, string> {
  const reactions = new Map<string, string>();
  for (const { payload } of events) {
    if (payload.type === "reaction" && !payload.byUser) reactions.set(payload.messageId, payload.emoji);
  }
  return reactions;
}

const lessonKey = (commit: string, path: string) => `${commit}\0${path}`;

const LESSON_KINDS: Record<string, string> = { instructions: "Rule", skill: "Skill", memory: "Memory" };

/// The grey word a Learned line opens with: Rule, New skill, Removed memory.
/// A kind a later server adds reads as a plain Lesson rather than nothing.
export function lessonKind(file: LearnedFile): string {
  const kind = LESSON_KINDS[file.kind] ?? "Lesson";
  if (file.change === "added") return `New ${kind.toLowerCase()}`;
  if (file.change === "removed") return `Removed ${kind.toLowerCase()}`;
  return kind;
}

/// Every lesson the reader undid, by commit and path. Read whole before the
/// rows, since the undo lands after the row it takes back.
function undoneLessons(events: readonly AgentEvent[]): Set<string> {
  const undone = new Set<string>();
  for (const { payload } of events) {
    if (payload.type === "learned_undone") undone.add(lessonKey(payload.commit, payload.path));
  }
  return undone;
}

/// What a stalled task's row in the "Waiting on you" card scrolls the chat to,
/// by item key: the bot's reply to the task's last report, everything it did
/// before the next message came in. The report itself stays folded, since the
/// reply already says what it held. A stall nudge is Dray's, not the task's, so
/// it is skipped. Empty where there is no reply to point at, and the card opens
/// the task instead.
export function taskContext(items: readonly BotItem[], sessionId: string): Set<string> {
  let at = items.length - 1;
  for (; at >= 0; at--) {
    const i = items[at];
    if (
      i.kind === "report" &&
      i.sessionId === sessionId &&
      i.event.payload.type === "user_message" &&
      !stripSenderPrefix(i.event.payload.text, i.event.payload.from).startsWith(NUDGE)
    ) {
      break;
    }
  }
  const keys = new Set<string>();
  for (const item of at < 0 ? [] : items.slice(at + 1)) {
    if (item.kind === "user" || item.kind === "report" || item.kind === "botMessage") break;
    keys.add(itemKey(item));
  }
  return keys;
}

/// An item's React key, as the chat draws it.
export const itemKey = (item: BotItem): string => ("key" in item ? item.key : item.event.id);

/// How Dray opens every review it sends (`learn::REVIEW`).
const REVIEW = "Review:";

/// Whether the turn now open was started by Dray's review, whose reply is
/// hidden, so nothing it streams may draw a bubble either. A turn closed since
/// the newest prompt means this one opened with none, like a hand-back's.
export function inReviewTurn(events: readonly AgentEvent[]): boolean {
  for (let i = events.length - 1; i >= 0; i--) {
    const { payload, subagent } = events[i];
    if (subagent) continue;
    if (payload.type === "turn_completed") return false;
    if (payload.type === "user_message") return !!payload.kickoff && payload.text.startsWith(REVIEW);
  }
  return false;
}

/// How `nudge_bot` opens every nudge it sends.
const NUDGE = "Stall nudge:";
