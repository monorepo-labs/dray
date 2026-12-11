// Terminal tabs (#1988). The shell runs on a server (terminal.rs); this keeps
// which tabs each row holds, and one emulator per terminal, alive across tab
// switches, session switches and a hidden view, so nothing is replayed but on
// a first attach or a reconnect.

import { useSyncExternalStore } from "react";

import { onServerConnected } from "@/lib/servers";
import { pushClosedTab } from "@/lib/tabOrder";
import { createEngine, type Engine, type EngineTheme } from "@/lib/terminalEngine";
import { invoke, listen, serverOfSession, type ServerId } from "@/lib/transport";

/// A terminal in a row: the session's own, in its directory on its machine,
/// or one at `server`'s home directory.
export type TermTab = { key: string; server: ServerId; home: boolean };

export const OWN_TERMINAL = "terminal";
/// The New task page's row, which holds terminals at each machine's home.
export const NEW_TASK_ROW = "new-task";
export const homeTerminal = (server: ServerId) => `terminal:home:${server}`;
export const isTerminalKey = (key: string) => key === OWN_TERMINAL || key.startsWith("terminal:");

/// What a key stands for, for a row session; null for a key that is no terminal.
export function tabOf(row: string, key: string): TermTab | null {
  if (key === OWN_TERMINAL) return { key, server: serverOfSession(row), home: false };
  if (key.startsWith("terminal:home:")) return { key, server: key.slice("terminal:home:".length), home: true };
  return null;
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
  if (!list.some((t) => t.key === tab.key)) rows.set(row, [...list, tab]);
  if (!quiet) lit.set(row, tab.key);
  changed();
}

export function lightTerminal(row: string, key: string) {
  lit.set(row, key);
  changed();
}

/// Puts the keyboard in the row's lit terminal. A menu that opened it calls
/// this as it closes: its focus trap holds the keys until then, so the
/// terminal's own focus on mount lands nowhere.
export function focusTerminal(row: string) {
  const tab = litTerminal(row);
  if (tab) lives.get(liveKey(tab.server, terminalId(row, tab.home)))?.engine.focus();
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
  void invoke("terminal_close", { sessionId: row, home: tab.home }, tab.server).catch(() => {});
  endLive(liveKey(tab.server, terminalId(row, tab.home)));
}

function drop(row: string, key: string) {
  const left = (rows.get(row) ?? []).filter((t) => t.key !== key);
  if (left.length) rows.set(row, left);
  else rows.delete(row);
  if (lit.get(row) === key) lit.delete(row);
  changed();
}

// ── the emulators ────────────────────────────────────────────────────────────

/// The server's name for a terminal, `terminal.rs`'s `key`.
const terminalId = (row: string, home: boolean) => (home ? `${row}:home` : row);
const liveKey = (server: ServerId, terminal: string) => `${server}|${terminal}`;

type Live = {
  engine: Engine;
  server: ServerId;
  row: string;
  home: boolean;
  /// Bytes drawn so far, in the server's count; output before it is a repeat.
  end: number;
  /// Output arriving while an attach is out, applied once it answers.
  pending: { start: number; data: string }[] | null;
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
};

const lives = new Map<string, Live>();
const encoder = new TextEncoder();

export function liveFor(server: ServerId, row: string, home: boolean, theme: EngineTheme): Live {
  const key = liveKey(server, terminalId(row, home));
  const found = lives.get(key);
  if (found) return found;
  const engine = createEngine(theme);
  const live: Live = { engine, server, row, home, end: 0, pending: [], exited: false, attached: false, opening: null, queue: "", sending: false };
  engine.onData((data) => {
    // A key after the shell exited starts a fresh one, as a terminal app's does.
    if (live.exited) return void attach(live);
    live.queue += data;
    void flush(live);
  });
  engine.onResize(({ rows, cols }) => {
    clearTimeout(live.resizeTimer);
    live.resizeTimer = setTimeout(() => {
      void invoke("terminal_resize", { sessionId: row, home, rows, cols }, server).catch(() => {});
    }, 80);
  });
  lives.set(key, live);
  return live;
}

async function flush(live: Live) {
  if (live.sending || !live.queue) return;
  live.sending = true;
  if (live.opening) await live.opening;
  const data = live.queue;
  live.queue = "";
  try {
    await invoke("terminal_write", { sessionId: live.row, home: live.home, data }, live.server);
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
  live.opening = open(live).finally(() => {
    live.opening = null;
  });
  return live.opening;
}

async function open(live: Live) {
  live.pending = [];
  const { rows, cols } = live.engine.size();
  try {
    const snap = await invoke<{ data: string; end: number; exited: number | null }>(
      "terminal_open",
      { sessionId: live.row, home: live.home, rows, cols },
      live.server,
    );
    live.engine.reset();
    live.engine.write(snap.data);
    live.end = snap.end;
    live.exited = snap.exited !== null;
    const held = live.pending ?? [];
    live.pending = null;
    for (const chunk of held) apply(live, chunk.start, chunk.data);
  } catch (e) {
    live.pending = null;
    live.engine.write(`\r\n\x1b[2m${String(e)}\x1b[0m\r\n`);
  }
}

function apply(live: Live, start: number, data: string) {
  if (start < live.end) return;
  // Output skipped: the server let this client fall behind a flood rather
  // than drop it. The screen is fetched again whole.
  if (start > live.end) return void attach(live);
  live.engine.write(data);
  live.end = start + encoder.encode(data).length;
}

function endLive(key: string) {
  const live = lives.get(key);
  if (!live) return;
  lives.delete(key);
  live.engine.dispose();
}

let started = false;
function startEvents() {
  if (started) return;
  started = true;
  void listen<{ terminal: string; start: number; data: string }>("terminal_output", ({ payload, server }) => {
    const live = lives.get(liveKey(server, payload.terminal));
    if (!live) return;
    if (live.pending) live.pending.push({ start: payload.start, data: payload.data });
    else apply(live, payload.start, payload.data);
  });
  void listen<{ terminal: string; code: number }>("terminal_exit", ({ payload, server }) => {
    const live = lives.get(liveKey(server, payload.terminal));
    if (!live) return;
    live.exited = true;
    live.engine.write(`\r\n\x1b[2m[exited ${payload.code}]\x1b[0m\r\n`);
  });
  // An agent opening one puts its tab up, unlit, wherever its row is.
  void listen<{ terminal: string; sessionId: string; home: boolean }>("terminal_started", ({ payload, server }) => {
    const key = payload.home ? homeTerminal(server) : OWN_TERMINAL;
    if (!rows.get(payload.sessionId)?.some((t) => t.key === key)) {
      openTerminal(payload.sessionId, { key, server, home: payload.home }, true);
    }
  });
  // Closed anywhere, by another client or with its session.
  void listen<{ terminal: string }>("terminal_closed", ({ payload, server }) => {
    const home = payload.terminal.endsWith(":home");
    const row = home ? payload.terminal.slice(0, -":home".length) : payload.terminal;
    const key = home ? homeTerminal(server) : OWN_TERMINAL;
    if (rows.get(row)?.some((t) => t.key === key && t.server === server)) drop(row, key);
    endLive(liveKey(server, payload.terminal));
  });
  // A new socket heard nothing while it was down, and a restarted server
  // holds a fresh shell.
  onServerConnected((server) => {
    for (const live of lives.values()) if (live.server === server) void attach(live);
  });
}

// ── colours ──────────────────────────────────────────────────────────────────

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
