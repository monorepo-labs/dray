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
/// How long a hidden terminal keeps its GPU renderer. A renderer made again on
/// every show leaked ~22MB of WebKit graphics memory each time, so a quick
/// look at the chat and back keeps the one it has.
const HIDDEN_GRACE = 20_000;

/// Gives a canvas's WebGL context back now: dropping the canvas leaves it to
/// the collector, and WebKit held each one's graphics memory until then.
function loseContexts(canvases: HTMLCanvasElement[]) {
  for (const canvas of canvases) {
    const gl = (canvas.getContext("webgl2") ?? canvas.getContext("webgl")) as WebGLRenderingContext | null;
    gl?.getExtension("WEBGL_lose_context")?.loseContext();
    canvas.width = 0;
    canvas.height = 0;
  }
}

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
  let release: ReturnType<typeof setTimeout> | undefined;
  // A WebGL context and its glyph atlas cost tens of MB each, so a terminal
  // hidden a while gives its up; xterm's DOM renderer stands in until shown.
  const drop = () => {
    if (!webgl) return;
    const canvases = [...el.querySelectorAll("canvas")];
    webgl.dispose();
    webgl = null;
    loseContexts(canvases);
  };
  const gpu = (on: boolean) => {
    clearTimeout(release);
    if (!on) {
      release = setTimeout(drop, HIDDEN_GRACE);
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
      clearTimeout(release);
      drop();
      term.dispose();
    },
  };
}
