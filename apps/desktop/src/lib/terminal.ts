// Terminal tabs (#1988). The shell runs on a server (terminal.rs); this keeps
// which tabs each row holds, and one emulator per terminal, alive across tab
// switches, session switches and a hidden view, so nothing is replayed but on
// a first attach or a reconnect.

import { useSyncExternalStore } from "react";

import { openLink, openLinkOutside } from "@/lib/openLink";
import { onServerConnected, remoteServers } from "@/lib/servers";
import { pushClosedTab } from "@/lib/tabOrder";
import { createEngine, type Engine, type EngineTheme } from "@/lib/terminalEngine";
import { invoke, listen, LOCAL, serverOfSession, type ServerId } from "@/lib/transport";

/// A terminal in a row: the session's own, in its directory on its machine,
/// or one at `server`'s home directory. `n` numbers it among the row's
/// terminals of its kind on that machine, and names its tab. `session` is a
/// task's own terminal held in its bot's row: the task it runs for, on that
/// task's machine and in its folder; absent where that is the row itself.
export type TermTab = { key: string; server: ServerId; home: boolean; n: number; session?: string };

export const OWN_TERMINAL = "terminal";
/// The New task page's row, which holds terminals at each machine's home.
export const NEW_TASK_ROW = "new-task";
// The first keeps the key it had when a row held one, as terminal.rs's ids do.
const numbered = (base: string, n: number) => (n > 1 ? `${base}#${n}` : base);
export const ownTerminal = (n = 1) => numbered(OWN_TERMINAL, n);
export const homeTerminal = (server: ServerId, n = 1) => numbered(`terminal:home:${server}`, n);
const TASK_TERMINAL = "terminal:task:";
export const taskTerminal = (session: string, n = 1) => numbered(`${TASK_TERMINAL}${session}`, n);
export const isTerminalKey = (key: string) =>
  key === OWN_TERMINAL || key.startsWith(`${OWN_TERMINAL}#`) || key.startsWith("terminal:");
/// What its tab says, and what `dray terminal --tab` names it by.
export const terminalLabel = (tab: TermTab) => (tab.n > 1 ? `Terminal ${tab.n}` : "Terminal");

/// What a key stands for, for a row session; null for a key that is no terminal.
export function tabOf(row: string, key: string): TermTab | null {
  const m = /^(.*)#(\d+)$/.exec(key);
  const base = m ? m[1] : key;
  const n = m ? Number(m[2]) : 1;
  if (base === OWN_TERMINAL) return { key, server: serverOfSession(row), home: false, n };
  if (base.startsWith("terminal:home:")) return { key, server: base.slice("terminal:home:".length), home: true, n };
  if (base.startsWith(TASK_TERMINAL)) {
    const session = base.slice(TASK_TERMINAL.length);
    return { key, server: serverOfSession(session), home: false, n, session };
  }
  return null;
}

/// Whether `server` keeps a row's terminals apart by number. An older one
/// ignores `n`, so a second tab there joined the first one's shell and its
/// close ended it. This computer's server is this build's own.
const numbersTerminals = (server: ServerId) =>
  server === LOCAL || !!remoteServers().find((s) => s.id === server)?.terminalTabs;

/// The session a tab's shell belongs to on its server, which keys it there.
const shellOf = (row: string, tab: TermTab) => tab.session ?? row;

/// A new tab of a kind on `server`, on the lowest number the shell's tabs
/// leave free in any row, as the server numbers one an agent opens. On a
/// server that cannot number them, the one tab it can hold. `session` opens
/// a task's own terminal in another row: its bot's, with the task lit there.
export function newTerminal(row: string, server: ServerId, home: boolean, session?: string): TermTab {
  const task = !home && session && session !== row ? session : undefined;
  const shell = task ?? row;
  const taken = new Set<number>();
  for (const [r, tabs] of rows) {
    for (const t of tabs) {
      if (t.server === server && t.home === home && (home ? r : shellOf(r, t)) === shell) taken.add(t.n);
    }
  }
  let n = 1;
  while (taken.has(n) && numbersTerminals(server)) n++;
  if (task) return { key: taskTerminal(task, n), server, home, n, session: task };
  return { key: home ? homeTerminal(server, n) : ownTerminal(n), server, home, n };
}

// ponytail: in memory, the titlebar row's bargain: a restart closes the tabs, and the
// shells still running on a server are attached again by opening the tab.
const rows = new Map<string, TermTab[]>();
const lit = new Map<string, string>();
const listeners = new Set<() => void>();
let version = 0;
const changed = () => {
  version++;
  for (const l of listeners) l();
};

export function useTerminalTabs(row: string): { tabs: TermTab[]; lit: string | null } {
  startEvents();
  useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => version,
  );
  return { tabs: rows.get(row) ?? [], lit: lit.get(row) ?? null };
}

export const litTerminal = (row: string): TermTab | null =>
  rows.get(row)?.find((t) => t.key === lit.get(row)) ?? null;

/// Puts the tab in `row` where it is not, and lights it unless `quiet`.
export function openTerminal(row: string, tab: TermTab, quiet = false) {
  const list = rows.get(row) ?? [];
  keepShell(row, tab);
  if (!list.some((t) => t.key === tab.key)) rows.set(row, [...list, tab]);
  if (!quiet) {
    lit.set(row, tab.key);
    claimKeys(row);
  }
  changed();
}

export function lightTerminal(row: string, key: string) {
  lit.set(row, key);
  claimKeys(row);
  changed();
}

/// Keys typed between picking a terminal and its pane taking focus. The view
/// takes a render to switch, and meanwhile the chat composer's type-to-focus
/// took them, so the first word of a command landed in the chat instead.
let claim: {
  row: string;
  /// Held until the terminal is known; then each key goes straight to it.
  typed: string;
  live: Live | null;
  until: number;
  timer: ReturnType<typeof setTimeout>;
} | null = null;
let claimListening = false;

function claimKeys(row: string) {
  if (claim) clearTimeout(claim.timer);
  // A tab already on screen mounts nothing, so nothing would take the keys:
  // past this they go to the row's lit terminal, which takes focus.
  const timer = setTimeout(() => {
    const tab = litTerminal(row);
    const live = tab && lives.get(liveKey(tab.server, terminalId(shellOf(row, tab), tab.home, tab.n)));
    if (!live) {
      if (claim?.row === row) claim = null;
      return;
    }
    releaseKeys(row, live);
    live.engine?.focus();
  }, 400);
  claim = { row, typed: "", live: null, until: performance.now() + 1500, timer };
  if (claimListening) return;
  claimListening = true;
  // A click anywhere says where the reader's keys go next.
  window.addEventListener(
    "pointerdown",
    () => {
      if (claim?.live) {
        clearTimeout(claim.timer);
        claim = null;
      }
    },
    true,
  );
  // Capture, on the window: ahead of the composer's own listener on `document`.
  // The claim ends with the first key that reaches the terminal itself.
  window.addEventListener(
    "keydown",
    (e) => {
      if (!claim) return;
      if (performance.now() > claim.until || (e.target as Element | null)?.closest?.(".xterm")) {
        clearTimeout(claim.timer);
        claim = null;
        return;
      }
      if (e.isComposing || e.metaKey || e.ctrlKey || e.altKey) return;
      const data = e.key === "Enter" ? "\r" : e.key === "Backspace" ? "\x7f" : e.key.length === 1 ? e.key : null;
      if (data === null) return;
      e.preventDefault();
      e.stopPropagation();
      if (!claim.live) {
        claim.typed += data;
        return;
      }
      claim.live.queue += data;
      void flush(claim.live);
      claim.live.engine?.focus();
    },
    true,
  );
}

/// Hands the row's held keys to its terminal, which is on screen now; keys
/// still arriving before its focus settles follow them there.
export function releaseKeys(row: string, live: Live) {
  if (claim?.row !== row || claim.live) return;
  clearTimeout(claim.timer);
  claim.live = live;
  const typed = claim.typed;
  claim.typed = "";
  if (!typed) return;
  live.queue += typed;
  void flush(live);
}

/// Puts the keyboard in the row's lit terminal. A menu that opened it calls
/// this as it closes: its focus trap holds the keys until then, so the
/// terminal's own focus on mount lands nowhere.
export function focusTerminal(row: string) {
  const tab = litTerminal(row);
  if (tab) lives.get(liveKey(tab.server, terminalId(shellOf(row, tab), tab.home, tab.n)))?.engine?.focus();
}

/// Puts the row back on its own view: the New task page's composer.
export function unlightTerminal(row: string) {
  if (!lit.delete(row)) return;
  changed();
}

/// Closes the tab and ends its shell.
export function closeTerminal(row: string, key: string) {
  const tab = rows.get(row)?.find((t) => t.key === key);
  if (!tab) return;
  pushClosedTab(row, { key });
  drop(row, key);
  endShell(row, tab);
}

/// Ends a session's shells on machines other than its own, which that
/// server's settle or delete never reaches. A task's terminal in its row is
/// only dropped, being that task's; the session's own held in a bot's row
/// goes with it, as its server ends that shell.
export function closeElsewhere(row: string) {
  const own = serverOfSession(row);
  for (const tab of rows.get(row) ?? []) {
    if (tab.session) drop(row, tab.key);
    if (tab.session || tab.server === own) continue;
    drop(row, tab.key);
    endShell(row, tab);
  }
  for (const [r, tabs] of [...rows]) {
    for (const tab of tabs) if (tab.session === row) drop(r, tab.key);
  }
}

// Closes a machine refused while it was away, sent again once it is back, or
// the shell runs on there with no tab left to reach it.
const unclosed = new Map<string, { row: string; tab: TermTab }>();
// The newest close per shell. An open takes it back, so a close that fails
// after the tab came back is not queued to end the shell now wanted.
const closing = new Map<string, number>();
let closeSeq = 0;

function endShell(row: string, tab: TermTab) {
  const shell = shellOf(row, tab);
  const key = liveKey(tab.server, terminalId(shell, tab.home, tab.n));
  const token = ++closeSeq;
  closing.set(key, token);
  unclosed.delete(key);
  endLive(key);
  void invoke("terminal_close", { sessionId: shell, home: tab.home, n: tab.n }, tab.server).then(
    () => {
      if (closing.get(key) === token) closing.delete(key);
    },
    () => {
      if (closing.get(key) !== token) return;
      unclosed.set(key, { row, tab });
      retryOnReconnect();
    },
  );
}

let retrying = false;
function retryOnReconnect() {
  if (retrying) return;
  retrying = true;
  onServerConnected((server) => {
    for (const { row, tab } of [...unclosed.values()]) if (tab.server === server) endShell(row, tab);
  });
}

/// Drops any close still out or queued for this shell, which is wanted again.
function keepShell(row: string, tab: TermTab) {
  const key = liveKey(tab.server, terminalId(shellOf(row, tab), tab.home, tab.n));
  closing.delete(key);
  unclosed.delete(key);
}

function drop(row: string, key: string) {
  const left = (rows.get(row) ?? []).filter((t) => t.key !== key);
  if (left.length) rows.set(row, left);
  else rows.delete(row);
  if (lit.get(row) === key) lit.delete(row);
  changed();
}

/// The server's name for a terminal, `terminal.rs`'s `key`.
const terminalId = (row: string, home: boolean, n: number) => numbered(home ? `${row}:home` : row, n);
const liveKey = (server: ServerId, terminal: string) => `${server}|${terminal}`;

export type Live = {
  /// The emulator, while the tab is on screen or was lately; null asleep.
  engine: Engine | null;
  /// Links leave for the system browser: the pane sits where no session's
  /// browser is on screen.
  outside?: boolean;
  /// Puts it to sleep once the tab has been off screen `SLEEP_AFTER`.
  sleepTimer?: ReturnType<typeof setTimeout>;
  server: ServerId;
  /// The session the shell is keyed by on its server.
  row: string;
  home: boolean;
  n: number;
  /// Bytes drawn so far, in the server's count; output before it is a repeat.
  end: number;
  /// Output arriving while an attach is out, applied once it answers.
  pending: { start: number; end: number; data: string }[] | null;
  exited: boolean;
  /// An attach went out: a pane mounting again joins what it drew.
  attached: boolean;
  /// The attach in flight. Keys typed meanwhile wait on it: sent first they
  /// reach a server with no shell yet, and are lost.
  opening: Promise<void> | null;
  /// Keystrokes waiting for the write ahead of them, sent as one so they
  /// cannot overtake each other on the wire.
  queue: string;
  sending: boolean;
  resizeTimer?: ReturnType<typeof setTimeout>;
  /// Bytes the emulator has parsed, and the last count told to the server,
  /// which sends no further than a window past it (`TERMINAL_WINDOW`).
  parsed: number;
  acked: number;
  /// A gap was reported while an attach was out: fetch again once it lands,
  /// since that attach may have read the screen before the hole.
  regap: boolean;
  /// A fresh shell's first output, which keys wait for: sent sooner, the tty
  /// echoed them above the prompt and the shell drew them again after it.
  prompt: Promise<void> | null;
  prompted: (() => void) | null;
};

/// Parsed bytes between acks. A quarter of the server's 512KB window, so a
/// flood keeps flowing while the emulator keeps up.
const ACK_EVERY = 128 * 1024;

/// Tells the server how far the emulator has got: every `ACK_EVERY` bytes,
/// and once it has caught up with all that arrived.
function parsedTo(live: Live, end: number) {
  live.parsed = Math.max(live.parsed, end);
  if (live.parsed - live.acked < ACK_EVERY && live.parsed < live.end) return;
  if (live.parsed === live.acked) return;
  live.acked = live.parsed;
  void invoke("terminal_ack", { sessionId: live.row, home: live.home, n: live.n, end: live.parsed }, live.server).catch(() => {});
}

/// How long a terminal off screen keeps its emulator. Past it the emulator
/// goes — its screen, scrollback and GPU renderer, 60–80MB with a flood behind
/// it — and the server stops sending; showing it again draws the server's copy.
const SLEEP_AFTER = 20_000;

const lives = new Map<string, Live>();

export function liveFor(server: ServerId, row: string, home: boolean, n: number): Live {
  const key = liveKey(server, terminalId(row, home, n));
  const found = lives.get(key);
  if (found) return found;
  const live: Live = { engine: null, server, row, home, n, end: 0, pending: [], exited: false, attached: false, opening: null, queue: "", sending: false, parsed: 0, acked: 0, regap: false, prompt: null, prompted: null };
  lives.set(key, live);
  return live;
}

/// The terminal's emulator, made again where it slept.
export function wake(live: Live, theme: EngineTheme): Engine {
  clearTimeout(live.sleepTimer);
  if (live.engine) return live.engine;
  const engine = createEngine(theme, (url, event) =>
    live.outside ? openLinkOutside(url, live.server) : openLink(url, event, live.server),
  );
  live.engine = engine;
  engine.onData((data) => {
    // A key after the shell exited starts a fresh one, as a terminal app's does.
    // Once: every key while the reopen is out sent an open of its own.
    if (live.exited) return void (live.opening || attach(live));
    live.queue += data;
    void flush(live);
  });
  engine.onResize(({ rows, cols }) => {
    clearTimeout(live.resizeTimer);
    live.resizeTimer = setTimeout(() => {
      void invoke("terminal_resize", { sessionId: live.row, home: live.home, n: live.n, rows, cols }, live.server).catch(() => {});
    }, 80);
  });
  return engine;
}

/// The tab went off screen: its emulator sleeps unless it comes back first.
export function rest(live: Live) {
  clearTimeout(live.sleepTimer);
  live.sleepTimer = setTimeout(() => sleep(live), SLEEP_AFTER);
}

function sleep(live: Live) {
  if (live.opening) return rest(live);
  const key = liveKey(live.server, terminalId(live.row, live.home, live.n));
  if (lives.get(key) !== live) return;
  endLive(key);
  void invoke("terminal_unwatch", { sessionId: live.row, home: live.home, n: live.n }, live.server).catch(() => {});
}

async function flush(live: Live) {
  if (live.sending || !live.queue) return;
  live.sending = true;
  if (live.opening) await live.opening;
  if (live.prompt) await live.prompt;
  const data = live.queue;
  live.queue = "";
  try {
    await invoke("terminal_write", { sessionId: live.row, home: live.home, n: live.n, data }, live.server);
  } catch {
    // Gone with its server; the reconnect attaches again.
  } finally {
    live.sending = false;
  }
  void flush(live);
}

/// Opens the shell where none runs, or joins the one running, and draws what
/// it drew so far.
export function attach(live: Live): Promise<void> {
  live.attached = true;
  live.regap = false;
  live.opening = open(live).finally(() => {
    live.opening = null;
    if (live.regap) void attach(live);
  });
  return live.opening;
}

/// Fetches the screen again, after the attach in flight where there is one.
function refetch(live: Live) {
  if (live.opening) live.regap = true;
  else void attach(live);
}

async function open(live: Live) {
  live.pending = [];
  const engine = live.engine;
  if (!engine) return;
  const { rows, cols } = engine.size();
  try {
    const snap = await invoke<{ data: string; end: number; exited: number | null }>(
      "terminal_open",
      { sessionId: live.row, home: live.home, n: live.n, rows, cols },
      live.server,
    );
    engine.reset();
    live.end = snap.end;
    live.parsed = live.acked = 0;
    engine.replay(snap.data, () => parsedTo(live, snap.end));
    live.exited = snap.exited !== null;
    // A shell that has drawn nothing yet is still starting: keys wait for its
    // prompt, or 1.5s where it prints none.
    if (snap.end === 0 && !live.exited) {
      live.prompt = new Promise((resolve) => {
        live.prompted = resolve;
        setTimeout(resolve, 1500);
      });
    }
    const held = live.pending ?? [];
    live.pending = null;
    for (const chunk of held) apply(live, chunk.start, chunk.end, chunk.data);
  } catch (e) {
    live.pending = null;
    engine.write(`\r\n\x1b[2m${String(e)}\x1b[0m\r\n`);
  }
}

function apply(live: Live, start: number, end: number, data: string) {
  if (!live.engine || start < live.end) return;
  // Output skipped: the server let this client fall behind a flood rather
  // than drop it. The screen is fetched again whole.
  if (start > live.end) return refetch(live);
  if (live.prompted) {
    const done = live.prompted;
    live.prompted = null;
    // A prompt arrives in a few writes; the last lands within this.
    setTimeout(done, 150);
  }
  live.end = end;
  live.engine.write(data, () => parsedTo(live, end));
}

function endLive(key: string) {
  const live = lives.get(key);
  if (!live) return;
  lives.delete(key);
  clearTimeout(live.sleepTimer);
  clearTimeout(live.resizeTimer);
  if (claim?.live === live) {
    clearTimeout(claim.timer);
    claim = null;
  }
  live.engine?.dispose();
  live.engine = null;
}

let started = false;
function startEvents() {
  if (started) return;
  started = true;
  void listen<{ terminal: string; start: number; end: number; data: string }>("terminal_output", ({ payload, server }) => {
    const live = lives.get(liveKey(server, payload.terminal));
    if (!live?.engine) return;
    if (live.pending) live.pending.push(payload);
    else apply(live, payload.start, payload.end, payload.data);
  });
  void listen<{ terminal: string; code: number }>("terminal_exit", ({ payload, server }) => {
    const live = lives.get(liveKey(server, payload.terminal));
    if (!live) return;
    live.exited = true;
    live.engine?.write(`\r\n\x1b[2m[exited ${payload.code}]\x1b[0m\r\n`);
  });
  // The server skipped output this client was too far behind on.
  void listen<{ terminals: string[] }>("terminal_gap", ({ payload, server }) => {
    for (const terminal of payload.terminals ?? []) {
      const live = lives.get(liveKey(server, terminal));
      if (live?.engine) refetch(live);
    }
  });
  // An agent opening one puts its tab up, unlit, wherever its row is, unless
  // a bot's row already holds it for its task.
  void listen<{ terminal: string; sessionId: string; home: boolean; n?: number }>("terminal_started", ({ payload, server }) => {
    const n = payload.n ?? 1;
    const key = payload.home ? homeTerminal(server, n) : ownTerminal(n);
    const held = !payload.home && heldFor(payload.sessionId, server, n).length > 0;
    if (!held && !rows.get(payload.sessionId)?.some((t) => t.key === key)) {
      openTerminal(payload.sessionId, { key, server, home: payload.home, n }, true);
    }
  });
  // Closed anywhere, by another client or with its session.
  void listen<{ terminal: string; sessionId?: string; home?: boolean; n?: number }>("terminal_closed", ({ payload, server }) => {
    const { row, home, n } = closedTerminal(payload);
    const key = home ? homeTerminal(server, n) : ownTerminal(n);
    if (rows.get(row)?.some((t) => t.key === key && t.server === server)) drop(row, key);
    if (!home) for (const [r, tab] of heldFor(row, server, n)) drop(r, tab.key);
    endLive(liveKey(server, payload.terminal));
  });
  // A new socket heard nothing while it was down, and a restarted server
  // holds a fresh shell.
  onServerConnected((server) => {
    for (const live of lives.values()) if (live.server === server && live.engine) void attach(live);
  });
}

/// The tabs other rows hold for `session`'s own terminal `n` on `server`.
function heldFor(session: string, server: ServerId, n: number): [string, TermTab][] {
  const found: [string, TermTab][] = [];
  for (const [r, tabs] of rows) {
    for (const t of tabs) if (t.session === session && t.server === server && t.n === n) found.push([r, t]);
  }
  return found;
}

/// Which terminal a `terminal_closed` names. A server from before numbering
/// sends its id alone, `<row>` or `<row>:home`.
function closedTerminal(p: { terminal: string; sessionId?: string; home?: boolean; n?: number }) {
  if (p.sessionId !== undefined) return { row: p.sessionId, home: !!p.home, n: p.n ?? 1 };
  const home = p.terminal.endsWith(":home");
  return { row: home ? p.terminal.slice(0, -":home".length) : p.terminal, home, n: 1 };
}

/// Any CSS colour as `#rrggbb`, which is what the emulator takes.
function hex(css: string): string {
  const ctx = document.createElement("canvas").getContext("2d");
  if (!ctx) return "#000000";
  ctx.fillStyle = css;
  ctx.fillRect(0, 0, 1, 1);
  const [r, g, b] = ctx.getImageData(0, 0, 1, 1).data;
  return `#${[r, g, b].map((n) => n.toString(16).padStart(2, "0")).join("")}`;
}

const lightness = (h: string) => {
  const n = parseInt(h.slice(1), 16);
  return (0.299 * ((n >> 16) & 255) + 0.587 * ((n >> 8) & 255) + 0.114 * (n & 255)) / 255;
};

// One Dark's and One Light's ANSI colours, readable on either kind of sheet.
const DARK = {
  black: "#3f4451", red: "#e06c75", green: "#98c379", yellow: "#e5c07b", blue: "#61afef", magenta: "#c678dd", cyan: "#56b6c2", white: "#d7dae0",
  brightBlack: "#5c6370", brightRed: "#ef7b86", brightGreen: "#a5d68a", brightYellow: "#f0cd8c", brightBlue: "#74bdf7", brightMagenta: "#d58ce8", brightCyan: "#6ac7d2", brightWhite: "#ffffff",
};
const LIGHT = {
  black: "#383a42", red: "#e45649", green: "#50a14f", yellow: "#c18401", blue: "#4078f2", magenta: "#a626a4", cyan: "#0184bc", white: "#a0a1a7",
  brightBlack: "#4f525e", brightRed: "#e06c75", brightGreen: "#3e953a", brightYellow: "#a86f00", brightBlue: "#2f6be0", brightMagenta: "#9a1d98", brightCyan: "#0077a8", brightWhite: "#202227",
};

/// The colour the sheet shows: the sheet's veil over the frame's over the
/// page, laid one on another as the page lays them. Transparent would be
/// truer under vibrancy, but WebGL draws a transparent grid black here.
function sheetColour(): string {
  const ctx = document.createElement("canvas").getContext("2d");
  if (!ctx) return "#000000";
  const root = getComputedStyle(document.documentElement);
  for (const layer of ["--background", "--surface-frame", "--surface-sheet"]) {
    const css = root.getPropertyValue(layer).trim();
    if (!css) continue;
    ctx.fillStyle = css;
    ctx.fillRect(0, 0, 1, 1);
  }
  const [r, g, b] = ctx.getImageData(0, 0, 1, 1).data;
  return `#${[r, g, b].map((n) => n.toString(16).padStart(2, "0")).join("")}`;
}

/// The sheet's own colours, read off the page so every palette and mode
/// carries over without a table of its own.
export function themeFor(el: HTMLElement): EngineTheme {
  const foreground = hex(getComputedStyle(el).color);
  const background = sheetColour();
  const dark = lightness(background) < 0.5;
  return {
    background,
    foreground,
    cursor: foreground,
    cursorAccent: background,
    selectionBackground: dark ? "#ffffff33" : "#00000026",
    ...(dark ? DARK : LIGHT),
  };
}
