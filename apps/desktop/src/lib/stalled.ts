import { botChat } from "@/lib/bots";
import { crewRows, type CrewRow } from "@/lib/crew";
import { prStatus, type PrStatusKey } from "@/lib/pr";
import type { BackgroundTask, Bot, PrMark, SessionIndexItem, SessionStatus } from "@/types/events";

/// How long a bot's task sits untouched before the reader hears of it. What
/// the task can mend itself waits for none of it.
export const STALL_MS = 2 * 60_000;

/// A task of a bot's that has stalled. `ready`: its pull request has been
/// able to land for [STALL_MS], and the reader merges it from the card. `fix`:
/// something the task can mend on its own is in the way, said in `problem`, and
/// the bot is told at once rather than the reader. `waiting`: the task has sat
/// idle on the reader for [STALL_MS];
/// the bot reads it and either answers it or writes the line the card draws.
/// `key` names this one stall, so it is acted on once and comes back only
/// after the task moves.
export type Stall = {
  row: CrewRow;
  pr?: PrMark;
  kind: "ready" | "fix" | "waiting";
  problem?: string;
  /// The PR status a `fix` stall is about.
  status?: PrStatusKey;
  /// A `ready` stall whose PR GitHub is working out again, as it does for every
  /// open PR after a merge: listed so the card holds still, and not mergeable.
  checking?: boolean;
  since: number;
  key: string;
  /// Set on a stall the bot's server judged (`serverCard`): the need line as
  /// it read it, and the repo a row whose machine is down merges through.
  judged?: { need: string | null; repo: string | null };
  /// Why the row has nothing to open, where the server said so rather than
  /// this app's own server list.
  offline?: string;
  /// A task this app holds no connection to merges through the bot's server,
  /// by repo, which also settles it on the task's own machine.
  via?: { server: string; repo: string };
};

/// What a task can mend itself, by PR status: `problem` as its bot is told
/// it, `fixing` as the Tasks row says it while the task is on it.
const FIXABLE: Partial<Record<PrStatusKey, { problem: (n: number) => string; fixing: string }>> = {
  conflict: { problem: (n) => `PR #${n} has merge conflicts.`, fixing: "Fixing merge conflicts" },
  checksFailing: { problem: (n) => `PR #${n} has failing checks.`, fixing: "Fixing failing checks" },
  behind: { problem: (n) => `PR #${n} is behind its base branch.`, fixing: "Updating from base" },
  changesRequested: { problem: (n) => `A review on PR #${n} asked for changes.`, fixing: "Addressing review" },
};

/// A task asked to mend its PR: which PR, the status it was asked about, and
/// when, in ms.
export type FixAsk = { pr: number; status: PrStatusKey; at: number };

/// Whether `pr` has moved off what `ask` was about, so the ask is done with.
/// `unknown` holds: it is GitHub's recompute after a push, not an answer.
export function fixAskDone(ask: FixAsk, pr: PrMark): boolean {
  const key = stallStatus(pr);
  return pr.number !== ask.pr || (key !== ask.status && key !== "unknown");
}

/// A Tasks row's line while its task mends its PR: "Fixing merge conflicts ·
/// 3m", timed from the ask. Nothing once the PR has moved on.
export function fixLine(ask: FixAsk | undefined, pr: PrMark | undefined, now: number): string | undefined {
  const fixing = ask && pr && !fixAskDone(ask, pr) && FIXABLE[ask.status]?.fixing;
  return fixing ? `${fixing} · ${compactAge(new Date(ask.at).toISOString(), now)}` : undefined;
}

/// A PR's status as a stall reads it: a draft's failing checks read as a draft.
/// A draft waits on the reader's look, with feedback committed locally and not
/// pushed, so its red check (often Greptile's first review) is stale by design.
/// Read as a fix, each poke of the bot's moved the task and nudged it again.
function stallStatus(pr: PrMark): PrStatusKey {
  const key = prStatus(pr).key;
  return pr.isDraft && key === "checksFailing" ? "draft" : key;
}

/// Whether a row still has work of its own going: a turn, a background job,
/// a card, or a usage-limit `continue` due.
const working = (row: CrewRow): boolean => row.busy || row.background || row.asking || !!row.item.continueAt;

/// The tasks among `rows` waiting on a child they started rather than on
/// anyone: one under a child still working, or one that finished after its
/// parent last moved and whose report is on its way up, which lands as the
/// parent's next turn. A report that never lands holds its parent for one
/// [STALL_MS] at most. Ancestors are held too. `stalls.rs`'s
/// `waiting_on_children`.
export function waitingOnChildren(rows: readonly CrewRow[], now: number): Set<string> {
  const byId = new Map(rows.map((r) => [r.item.sessionId, r.item]));
  const held = new Set<string>();
  for (const row of rows) {
    const parent = row.item.parentSessionId ? byId.get(row.item.parentSessionId) : undefined;
    if (!parent) continue;
    const child = Date.parse(row.item.modified);
    const reporting = child > Date.parse(parent.modified) && now - child < STALL_MS;
    if (!working(row) && !reporting) continue;
    for (let up: SessionIndexItem | undefined = parent; up && !held.has(up.sessionId); up = byId.get(up.parentSessionId ?? ""))
      held.add(up.sessionId);
  }
  return held;
}

/// The bot's tasks that have stalled, oldest stall first.
///
/// `readySince` is kept by the caller across calls and updated here: when each
/// task's pull request was seen turning ready, `0` where it was ready the first
/// time it was seen, `-1` while it is not. Keyed by task and PR number, since a
/// branch can carry a second PR that was never ready. A PR found already ready
/// counts from the task's last activity — waiting another [STALL_MS] of
/// watching would hide one that has sat for a day.
///
/// `markFresh` says whether a task's PR mark was asked for after the task last
/// moved. A fix is called at once only on a fresh mark, and otherwise after
/// [STALL_MS]: a mark read before the task's push would nudge the bot about
/// checks the task had just fixed.
///
/// Left out: a task mid-turn or with a background shell or subagent still
/// running — bar one left only serving, which waits on the reader like any
/// idle task (`CrewRow.serving`) — one waiting on a child of its own
/// ([waitingOnChildren]), one behind a card (the card is in the chat already), one set aside
/// or waiting on its usage limit, one whose PR is running checks or still being
/// worked out by GitHub — those wait on CI, not on anyone — and one whose PR
/// has merged, which is done. A PR last seen ready stays a `ready` stall while
/// GitHub works it out again, marked `checking`.
export function stalledTasks(
  rows: readonly CrewRow[],
  prOf: (row: CrewRow) => PrMark | undefined,
  readySince: Map<string, number>,
  now: number,
  markFresh: (row: CrewRow) => boolean,
): Stall[] {
  const stalls: Stall[] = [];
  const onChild = waitingOnChildren(rows, now);
  // A task's sub-task waits on that task, which holds its report: never on the
  // reader, so it draws no card row and its bot hears of nothing but a fix to
  // a PR of its own. `prOf` already leaves out a PR it shares with its task.
  const ids = new Set(rows.map((r) => r.item.sessionId));
  const subTask = (row: CrewRow) => !!row.item.parentSessionId && ids.has(row.item.parentSessionId);
  for (const row of rows) {
    const { item } = row;
    const id = item.sessionId;
    const pr = prOf(row);
    const status = pr && stallStatus(pr);
    const prKey = `${id}:${pr?.number}`;
    // Ready by the same word the Tasks tab says, so failing checks on a clean
    // merge state never read as mergeable.
    const ready = status && (status === "unknown" ? null : status === "ready");
    if (ready === false) readySince.set(prKey, -1);
    if (ready === true) {
      const was = readySince.get(prKey);
      if (was === undefined) readySince.set(prKey, 0);
      else if (was === -1) readySince.set(prKey, now);
    }
    if (working(row) || item.aside || onChild.has(id)) continue;
    // A merge elsewhere drops every open PR there to unknown for a poll. One
    // last seen ready keeps its row, under the same key, so the card neither
    // empties nor raises a notice again; anything else waits it out, since a
    // waiting stall in that gap would be a new one.
    const was = readySince.get(prKey);
    const checking = ready === null && was !== undefined && was >= 0;
    if ((ready === null && !checking) || status === "checksRunning" || status === "merged") continue;

    const touched = Date.parse(item.modified) || now;
    if (pr && (ready || checking)) {
      if (subTask(row)) continue;
      const since = Math.max(was ?? 0, touched);
      if (now - since >= STALL_MS)
        stalls.push({ row, pr, kind: "ready", since, key: `${id}:ready:${pr.number}:${item.modified}`, checking });
      continue;
    }
    const idle = now - touched >= STALL_MS;
    const fix = pr && status && FIXABLE[status];
    if (fix) {
      if (idle || markFresh(row))
        stalls.push({
          row,
          pr,
          kind: "fix",
          problem: fix.problem(pr.number),
          status,
          since: touched,
          key: `${id}:${status}:${item.modified}`,
        });
    } else if (idle && !subTask(row)) stalls.push({ row, pr, kind: "waiting", since: touched, key: `${id}:waiting:${item.modified}` });
  }
  return stalls.sort((a, b) => a.since - b.since);
}

/// Whether a stall belongs in the bot's card: a PR ready to merge, or a task
/// idle on the reader once its line says what for. A waiting row with no line
/// was one nobody could act on, and often no wait on the reader at all; until
/// the triage or the bot writes one, it is the bot's alone, as a fix is.
export const onCard = (stall: Stall): boolean =>
  stall.kind === "ready" || (stall.kind === "waiting" && !!writtenNeed(stall));

/// Dismissed stalls, by key. A key names one stall, so the list only grows by
/// what the reader dismisses.
export const DISMISSED_KEY = "ade.dismissedStalls";

/// The rows the bot's card draws: what is on it and not dismissed. The card
/// and its notice both count from here, or the notice names rows nobody sees.
export const cardRows = (stalls: readonly Stall[], dismissed: readonly string[]): Stall[] =>
  stalls.filter((s) => onCard(s) && !dismissed.includes(s.key));

/// What a card row needs from the reader, as its bot wrote it since the task
/// last moved: an answer for a waiting task, something to try before a ready
/// PR is merged. Nothing while the bot is still on it, and for most ready PRs
/// nothing at all.
export const needLine = (stall: Stall): string | undefined => (stall.kind === "fix" ? undefined : writtenNeed(stall));

/// The need written for a stall's task since it last moved, as its server said
/// or off its own row.
function writtenNeed(stall: Stall): string | undefined {
  if (stall.judged) return stall.judged.need || undefined;
  const { need, modified } = stall.row.item;
  return need && Date.parse(need.at) >= Date.parse(modified) ? need.text : undefined;
}

/// Each bot that has a chat: the chat's session id and the bot's tasks.
export function botCrews(
  bots: readonly Bot[],
  items: SessionIndexItem[],
  live: {
    statusBySession: Record<string, SessionStatus>;
    askingSessions: ReadonlySet<string>;
    tasksBySession?: Record<string, BackgroundTask[]>;
    servingBySession?: Record<string, readonly number[]>;
  },
): { bot: Bot; chatId: string; rows: CrewRow[] }[] {
  return bots.flatMap((bot) => {
    const chat = botChat(items, bot).map((i) => i.sessionId);
    const chatId = chat.at(-1);
    return chatId ? [{ bot, chatId, rows: crewRows(items, chatId, live, chat.slice(0, -1)) }] : [];
  });
}

/// "45m", "2h", "3d": time since `iso`, as an inbox row says it.
export function compactAge(iso: string, now: number): string {
  const min = Math.max(1, Math.floor((now - (Date.parse(iso) || now)) / 60_000));
  if (min < 60) return `${min}m`;
  const h = Math.floor(min / 60);
  return h < 24 ? `${h}h` : `${Math.floor(h / 24)}d`;
}

/// The stalls in `stalls` not yet in `seen`, which takes them in.
export function freshStalls(seen: Set<string>, stalls: readonly Stall[]): Stall[] {
  const fresh = stalls.filter((s) => !seen.has(s.key));
  for (const s of fresh) seen.add(s.key);
  return fresh;
}
