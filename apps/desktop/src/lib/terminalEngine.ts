// The one module that names the terminal emulator. Everything else talks to
// `Engine`, which is xterm.js's own API narrowed to what Dray uses, so a
// drop-in with the same API — ghostty-web — swaps in here alone.

import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal, type ITheme } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";

export type EngineTheme = ITheme;

export type Engine = {
  /// The element the emulator draws into; moved between containers, never rebuilt.
  el: HTMLDivElement;
  /// `done` runs once the emulator has parsed `data`, which is what output
  /// is acknowledged by.
  write: (data: string, done?: () => void) => void;
  reset: () => void;
  focus: () => void;
  /// Sizes the grid to the element's box; false while it has none.
  fit: () => boolean;
  size: () => { rows: number; cols: number };
  setTheme: (theme: EngineTheme) => void;
  /// The GPU renderer, held only while the terminal is on screen.
  setVisible: (visible: boolean) => void;
  onData: (fn: (data: string) => void) => void;
  onResize: (fn: (size: { rows: number; cols: number }) => void) => void;
  dispose: () => void;
};

const FONT = "'Geist Mono Variable', ui-monospace, monospace";
/// Lines kept above the screen. Each is a row of cells in typed arrays; at
/// 5000 a wide terminal held several MB, and the server keeps its own tail.
const SCROLLBACK = 2000;

export function createEngine(theme: EngineTheme): Engine {
  const el = document.createElement("div");
  el.style.width = "100%";
  el.style.height = "100%";
  const term = new Terminal({
    fontFamily: FONT,
    fontSize: 12,
    lineHeight: 1.2,
    cursorBlink: true,
    scrollback: SCROLLBACK,
    allowProposedApi: true,
    theme,
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  let opened = false;
  let webgl: WebglAddon | null = null;
  // A WebGL context and its glyph atlas cost tens of MB each, so a hidden
  // terminal gives its up and draws nothing; xterm's DOM renderer stands in
  // until it is on screen again.
  const gpu = (on: boolean) => {
    if (!on) {
      webgl?.dispose();
      webgl = null;
      return;
    }
    if (webgl || !opened) return;
    try {
      const addon = new WebglAddon();
      // A lost context falls back to the DOM renderer rather than a blank grid.
      addon.onContextLoss(() => {
        addon.dispose();
        if (webgl === addon) webgl = null;
      });
      term.loadAddon(addon);
      webgl = addon;
    } catch {
      // No WebGL here: the DOM renderer draws instead.
    }
  };
  // xterm measures its font on open, so it opens on first fit, once the
  // element is in the document.
  const open = () => {
    if (opened || !el.isConnected) return opened;
    term.open(el);
    opened = true;
    gpu(true);
    return true;
  };
  return {
    el,
    write: (data, done) => term.write(data, done),
    reset: () => term.reset(),
    focus: () => term.focus(),
    fit: () => {
      if (!open() || el.clientWidth === 0 || el.clientHeight === 0) return false;
      fit.fit();
      return true;
    },
    size: () => ({ rows: term.rows, cols: term.cols }),
    setTheme: (next) => {
      term.options.theme = next;
    },
    setVisible: gpu,
    onData: (fn) => void term.onData(fn),
    onResize: (fn) => void term.onResize(fn),
    dispose: () => {
      gpu(false);
      term.dispose();
    },
  };
}
