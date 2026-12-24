// The one module that names the terminal emulator. Everything else talks to
// `Engine`, which is xterm.js's own API narrowed to what Dray uses, so a
// drop-in with the same API — ghostty-web — swaps in here alone.

import { FitAddon } from "@xterm/addon-fit";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal, type ITheme } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";

export type EngineTheme = ITheme;

/// What a clicked link is handed: its URL and the click, for its modifier keys.
/// Only a primary click reaches it.
export type LinkOpener = (url: string, event: MouseEvent) => void;

export type Engine = {
  /// The element the emulator draws into; moved between containers, never rebuilt.
  el: HTMLDivElement;
  /// `done` runs once the emulator has parsed `data`, which is what output
  /// is acknowledged by.
  write: (data: string, done?: () => void) => void;
  /// Draws output from before now, answering none of the questions in it:
  /// whatever asked has its answer, and a second one lands in the shell as typing.
  replay: (data: string, done: () => void) => void;
  reset: () => void;
  focus: () => void;
  /// Sizes the grid to the element's box; false while it has none.
  fit: () => boolean;
  size: () => { rows: number; cols: number };
  setTheme: (theme: EngineTheme) => void;
  onData: (fn: (data: string) => void) => void;
  onResize: (fn: (size: { rows: number; cols: number }) => void) => void;
  dispose: () => void;
};

/// The terminal's typeface, which the What's New picture draws its lines in too.
export const TERMINAL_FONT = "'Geist Mono Variable', ui-monospace, monospace";
/// Lines kept above the screen. Each is a row of cells in typed arrays; at
/// 5000 a wide terminal held several MB, and the server keeps its own tail.
const SCROLLBACK = 2000;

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

/// `onLink` answers both kinds of link: OSC 8 hyperlinks, which a CLI prints
/// around its own text, and bare URLs found in the screen's text.
/// xterm activates a link on any button's mouseup, so a right-click opened it.
const primary = (event: MouseEvent) => event.button === 0;

/// Every sequence xterm answers by itself: device attributes and status,
/// modes, the text area's size, settings and colours.
function holdAnswers({ parser }: Pick<Terminal, "parser">, held: () => boolean) {
  for (const id of [
    { final: "c" },
    { prefix: ">", final: "c" },
    { final: "n" },
    { prefix: "?", final: "n" },
    { final: "t" },
    { intermediates: "$", final: "p" },
    { prefix: "?", intermediates: "$", final: "p" },
  ]) {
    parser.registerCsiHandler(id, held);
  }
  parser.registerDcsHandler({ intermediates: "$", final: "q" }, held);
  for (const colour of [4, 10, 11, 12]) {
    parser.registerOscHandler(colour, (data) => held() && data.includes("?"));
  }
}

export function createEngine(theme: EngineTheme, onLink: LinkOpener): Engine {
  const el = document.createElement("div");
  el.style.width = "100%";
  el.style.height = "100%";
  const term = new Terminal({
    fontFamily: TERMINAL_FONT,
    fontSize: 12,
    lineHeight: 1.2,
    cursorBlink: true,
    scrollback: SCROLLBACK,
    allowProposedApi: true,
    theme,
    // xterm's own handler asks `confirm()` and then `window.open`s, which a
    // webview drops: the reader saw a warning and then nothing.
    linkHandler: { activate: (event, uri) => primary(event) && onLink(uri, event) },
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  // xterm's own table has every emoji one cell wide, where shells count two.
  term.loadAddon(new Unicode11Addon());
  term.unicode.activeVersion = "11";
  let replaying = false;
  holdAnswers(term, () => replaying);
  term.loadAddon(new WebLinksAddon((event, uri) => primary(event) && onLink(uri, event)));
  let opened = false;
  let webgl: WebglAddon | null = null;
  const gpu = () => {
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
    gpu();
    return true;
  };
  return {
    el,
    write: (data, done) => term.write(data, done),
    replay: (data, done) => {
      replaying = true;
      term.write(data, () => {
        replaying = false;
        done();
      });
    },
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
    onData: (fn) => void term.onData(fn),
    onResize: (fn) => void term.onResize(fn),
    dispose: () => {
      // Disposed focused, xterm kept a render callback scheduled that held the
      // whole terminal for good; removing a focused element fires no blur.
      term.textarea?.dispatchEvent(new FocusEvent("blur"));
      const canvases = [...el.querySelectorAll("canvas")];
      webgl?.dispose();
      webgl = null;
      loseContexts(canvases);
      term.dispose();
      el.remove();
    },
  };
}
