import { useSyncExternalStore } from "react";

import { remoteServers, subscribeServers } from "@/lib/servers";
import { invoke, listen, LOCAL, serverOfPath, serverOfSession, type ServerId } from "@/lib/transport";
import type { Bot, BotPreview, SessionIndexItem, SessionStatus } from "@/types/events";

/// Every server's bots, held once for the app, in the reader's order: by each
/// bot's `order`, then This Mac's unplaced ones, then each remote's in the
/// server list's order. A remote's paths come back qualified, so a bot's
/// server is `serverOfPath(bot.path)`.
let bots: Bot[] = [];
const byServer = new Map<ServerId, Bot[]>();
const answered = new Set<ServerId>();
const listeners = new Set<() => void>();
let watching = false;

/// The flat list again, from each shown server's last answer. A remote that is
/// on but unreachable keeps its bots, drawn offline; one turned off or removed
/// takes them with it, as it does its projects.
function rebuild() {
  const next = inOrder([
    ...(byServer.get(LOCAL) ?? []),
    ...remoteServers().flatMap((s) => (s.on ? (byServer.get(s.id) ?? []) : [])),
  ]);
  if (next.length === bots.length && next.every((b, i) => b === bots[i])) return;
  bots = next;
  listeners.forEach((l) => l());
}

/// Placed bots by their `order`, then the rest as listed. The sort is stable,
/// so a tie or a new bot keeps the server order it came in.
export function inOrder(list: readonly Bot[]): Bot[] {
  const at = (b: Bot) => b.order ?? Number.MAX_SAFE_INTEGER;
  return [...list].sort((a, b) => at(a) - at(b));
}

/// Every bot's place once `bot` sits at `to` in `list`.
export function placesAfterMove(list: readonly Bot[], bot: Bot, to: number): Map<string, number> {
  const next = list.filter((b) => b.id !== bot.id);
  next.splice(to, 0, bot);
  return new Map(next.map((b, i) => [b.id, i]));
}

/// The sidebar's drag: moves `bot` to `to` and tells each server whose bots
/// moved where they sit now. The order lives on the bots' own servers, which
/// every client already reads, so a phone shows it too (#1670). Drawn at
/// once; a server that refuses is read again, which puts its bots back.
export async function moveBot(bot: Bot, to: number): Promise<void> {
  const places = placesAfterMove(bots, bot, to);
  const writes: [ServerId, Record<string, number>][] = [];
  for (const [server, list] of byServer) {
    const moved = list.filter((b) => places.has(b.id) && b.order !== places.get(b.id));
    if (moved.length === 0) continue;
    writes.push([server, Object.fromEntries(moved.map((b) => [b.id, places.get(b.id)!]))]);
    byServer.set(server, list.map((b) => (moved.includes(b) ? { ...b, order: places.get(b.id) } : b)));
  }
  rebuild();
  await Promise.all(
    writes.map(([server, at]) =>
      invoke("set_bot_order", { places: at }, server).catch(() => refreshBots(server)),
    ),
  );
}

/// Reads `server`'s list again, after a write or on its connect.
export async function refreshBots(server: ServerId = LOCAL): Promise<void> {
  try {
    byServer.set(server, await invoke<Bot[]>("list_bots", {}, server));
    answered.add(server);
  } catch (e) {
    // An older server answers `unknown command`: it has no bots to list. A
    // remote that cannot be reached keeps what it last said.
    if (server === LOCAL || String(e).includes("unknown command")) byServer.set(server, []);
  }
  rebuild();
}

/// A remote's bots as last kept on disk, standing in until it answers.
export function keepBots(server: ServerId, list: Bot[]): void {
  if (answered.has(server)) return;
  byServer.set(server, list);
  rebuild();
}

/// What `server` last said, this run or kept from an earlier one, for the
/// cache that outlives a restart.
export const botsOf = (server: ServerId): Bot[] | undefined => byServer.get(server);

export function useBots(): Bot[] {
  return useSyncExternalStore(
    (l) => {
      if (!watching) {
        watching = true;
        subscribeServers(rebuild);
      }
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => bots,
  );
}

/// The server a bot runs on.
export const serverOfBot = (bot: Bot): ServerId => serverOfPath(bot.path);

/// Lets `bot` merge pull requests itself, or takes that back: a permission in
/// its agent's own settings, written by its server.
export async function setAutoMerge(bot: Bot, on: boolean): Promise<void> {
  const server = serverOfBot(bot);
  await invoke("set_bot_auto_merge", { id: bot.id, on }, server);
  await refreshBots(server);
}

/// Each remote's inbox rows as last read, so a stopped machine's bots keep
/// their last line, this run and, through the server cache, the next.
const keptPreviews = new Map<ServerId, Record<string, BotPreview>>();
const previewListeners = new Set<() => void>();
let previewsVersion = 0;

export const previewsOf = (server: ServerId): Record<string, BotPreview> | undefined => keptPreviews.get(server);

/// Ticks whenever a remote's kept rows move, for the cache that writes them.
export const subscribePreviews = (l: () => void): (() => void) => {
  previewListeners.add(l);
  return () => previewListeners.delete(l);
};
export const previewsSeen = (): number => previewsVersion;

/// A remote's rows as kept on disk, standing in until it answers.
export function keepPreviews(server: ServerId, previews: Record<string, BotPreview>): void {
  if (!keptPreviews.has(server)) keptPreviews.set(server, previews);
}

/// Each chat's inbox row, asked of the server that chat runs on. A remote that
/// can't answer gives its last answer instead.
export async function readPreviews(sessionIds: string[]): Promise<Record<string, BotPreview>> {
  const by = new Map<ServerId, string[]>();
  for (const id of sessionIds) {
    const server = serverOfSession(id);
    by.set(server, [...(by.get(server) ?? []), id]);
  }
  const answers = await Promise.all(
    [...by].map(([server, ids]) =>
      invoke<Record<string, BotPreview>>("bot_previews", { sessionIds: ids }, server).then(
        (read) => {
          if (server !== LOCAL) {
            keptPreviews.set(server, { ...keptPreviews.get(server), ...read });
            previewsVersion++;
            previewListeners.forEach((l) => l());
          }
          return read;
        },
        () => {
          const kept = keptPreviews.get(server) ?? {};
          return Object.fromEntries(ids.flatMap((id) => (kept[id] ? [[id, kept[id]]] : [])));
        },
      ),
    ),
  );
  return Object.assign({}, ...answers);
}

/// Bots with a turn running, their chat's or a run of one of their routines',
/// by id: `App` holds the statuses, and what moves a bot is off while one runs.
let working: ReadonlySet<string> = new Set();
const workingListeners = new Set<() => void>();

export function noteWorking(
  items: readonly SessionIndexItem[],
  statusBySession: Readonly<Record<string, SessionStatus>>,
): void {
  const at = new Set(
    items
      .filter((i) => !i.archived && (statusBySession[i.sessionId] ?? i.status) === "in_progress")
      .map((i) => trimmed(i.cwd)),
  );
  const next = new Set(bots.filter((b) => at.has(trimmed(b.path))).map((b) => b.id));
  if (next.size === working.size && [...next].every((id) => working.has(id))) return;
  working = next;
  workingListeners.forEach((l) => l());
}

/// Whether bot `id` has a turn running, so it stays where it is.
export const useBotWorking = (id: string | undefined): boolean =>
  useSyncExternalStore(
    (l) => {
      workingListeners.add(l);
      return () => workingListeners.delete(l);
    },
    () => !!id && working.has(id),
  );

/// Keeps each server's list current while `dray bot` changes it from outside
/// the app. A connect needs nothing here: `readServer` reads every server's
/// bots on its `live_state`, which covers a change made while it was down.
export function listenForBots(): () => void {
  const changed = listen("bots_changed", ({ server }) => void refreshBots(server));
  // A greeting is worded from the signed-in account's name.
  const account = listen("account_changed", ({ server }) => void refreshBots(server));
  return () => {
    void changed.then((off) => off());
    void account.then((off) => off());
  };
}

/// The bot `key` names, the way `dray bot send` reads it: its id, else its
/// name in any case, where only one bot has it.
export function botNamed(list: readonly Bot[], key: string): Bot | undefined {
  const byId = list.find((b) => b.id === key);
  if (byId) return byId;
  const name = key.trim().toLowerCase();
  const matches = list.filter((b) => b.name.trim().toLowerCase() === name);
  return matches.length === 1 ? matches[0] : undefined;
}

const trimmed = (path: string) => path.replace(/\/+$/, "");

/// The bot whose chat runs in `cwd`. A bot's session is known by where it
/// runs — its own folder — and by nothing on the index.
export function botAt(list: readonly Bot[], cwd: string): Bot | undefined {
  const at = trimmed(cwd);
  return list.find((b) => trimmed(b.path) === at);
}

/// Whether `id` names a bot, for code outside React. What tells a bot tag from
/// a file mention followed by some id in parentheses.
export function isBotId(id: string): boolean {
  return bots.some((b) => b.id === id);
}

/// Whether `cwd` is a bot's folder, for code outside React.
export function isBotPath(cwd: string | null | undefined): boolean {
  return !!cwd && !!botAt(bots, cwd);
}

/// Whether `sessionId` is a bot's chat or anything it started, at any depth.
/// Bounded, so an index pointing a session at its own ancestor costs a wrong
/// answer rather than a hung render.
export function inBotTree(
  list: readonly Bot[],
  items: readonly SessionIndexItem[],
  sessionId: string,
): boolean {
  return botOf(list, items, sessionId) !== undefined;
}

/// The bot whose chat `sessionId` is part of, or descends from.
export function botOf(
  list: readonly Bot[],
  items: readonly SessionIndexItem[],
  sessionId: string,
): Bot | undefined {
  if (list.length === 0) return undefined;
  const byId = new Map(items.map((i) => [i.sessionId, i]));
  let at = byId.get(sessionId);
  for (let hops = 0; at && hops < 8; hops++) {
    const bot = botAt(list, at.cwd);
    if (bot) return bot;
    // A settled or deleted parent is not held: the adoption bridges it.
    const parent: SessionIndexItem | undefined = at.parentSessionId ? byId.get(at.parentSessionId) : undefined;
    at = parent ?? (at.adoptedBy ? byId.get(at.adoptedBy) : undefined);
  }
  return undefined;
}

/// The session whose browser a bot chat's `sessionId` uses, as the server's
/// `bots::browser_owner` resolves it: the chat's oldest session, since an
/// agent switch adds a newer one and the pages must outlive it (#878). A
/// bot's tasks have browsers of their own, so anything else is `undefined`.
export function botBrowser(
  list: readonly Bot[],
  items: readonly SessionIndexItem[],
  sessionId: string,
): string | undefined {
  const cwd = items.find((i) => i.sessionId === sessionId)?.cwd;
  const bot = cwd === undefined ? undefined : botAt(list, cwd);
  return bot && botChat(items, bot)[0]?.sessionId;
}

/// A bot, its ongoing chat, and the chat's inbox row, for the sidebar.
export type BotEntry = { bot: Bot; session: SessionIndexItem | undefined; preview?: BotPreview };

export function botEntries(
  list: readonly Bot[],
  items: readonly SessionIndexItem[],
  previews: Readonly<Record<string, BotPreview>> = {},
): BotEntry[] {
  return list.map((bot) => {
    const session = botSession(items, bot);
    return { bot, session, preview: session && previews[session.sessionId] };
  });
}

/// The messages a bot's chat opens on before it has a session: Dray Bot's
/// welcome, then the question for the reader's name while no bot knows it. A
/// server from before the greeting sends the welcome alone.
export function greetingOf(bot: Bot): string[] {
  return bot.greeting ?? (bot.welcome ? [bot.welcome] : []);
}

/// One line of a reply for an inbox row: markdown marks and line breaks out.
export function previewLine(text: string): string {
  return text
    .replace(/```[\s\S]*?```/g, " ")
    // Headings and quotes by their line-start marks alone: `#908` mid-line is a PR.
    .replace(/^\s*(?:#{1,6}\s+|>\s?)+/gm, "")
    // Underscores stay: `parse_args` is a name, and agents bold with `*`.
    .replace(/[*`]+/g, "")
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\s+/g, " ")
    .trim();
}

/// What a bot row's face carries in its corner. Unread with no reply counted
/// — its last act a reaction, or a turn that said nothing — is a dot in the
/// count's colour: the count's own badge with no number read as an alert (#2041).
export type BotBadge = { kind: "asking" } | { kind: "count"; replies: number } | { kind: "unread" } | null;

export function botBadge(asking: boolean, unread: boolean, replies: number | undefined): BotBadge {
  if (asking) return { kind: "asking" };
  if (!unread) return null;
  return replies && replies > 0 ? { kind: "count", replies } : { kind: "unread" };
}

/// The bot's chat: its newest session not settled. One ongoing conversation.
export function botSession(
  items: readonly SessionIndexItem[],
  bot: Bot,
): SessionIndexItem | undefined {
  return botChat(items, bot).at(-1);
}

/// Every session of the bot's one conversation, oldest first. Switching agent
/// starts a new session, since each CLI resumes only its own, so the chat the
/// reader sees spans all of them.
export function botChat(items: readonly SessionIndexItem[], bot: Bot): SessionIndexItem[] {
  const at = trimmed(bot.path);
  return items
    // A routine's run shares the folder and is never the conversation.
    .filter((i) => !i.archived && !i.routineRun && trimmed(i.cwd) === at)
    .sort((a, b) => Date.parse(a.created) - Date.parse(b.created));
}

/// The sessions `bot`'s chat draws above the one on screen, oldest first. One not
/// listed yet was just started, so all come before it; a settled chat is over
/// and draws alone.
export function earlierChats(
  items: readonly SessionIndexItem[],
  bot: Bot,
  sessionId: string | null,
  settled: boolean,
): string[] {
  if (settled) return [];
  const chat = botChat(items, bot).map((i) => i.sessionId);
  const at = chat.indexOf(sessionId ?? "");
  return at >= 0 ? chat.slice(0, at) : chat;
}
