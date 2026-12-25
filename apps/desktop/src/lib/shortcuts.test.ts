import { afterEach, describe, expect, it, vi } from "vitest";

import { IS_MAC } from "./platform";
import {
  chordFromKey,
  FOLD,
  formatChords,
  isReserved,
  mayShareChord,
  offered,
  sameChord,
  SHARED_CHORDS,
  SHORTCUTS,
} from "./shortcuts";

const META = IS_MAC ? "⌘" : "Ctrl";

const press = (over: Partial<Parameters<typeof chordFromKey>[0]>) =>
  chordFromKey({
    key: "",
    code: "",
    metaKey: false,
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    ...over,
  });

describe("SHORTCUTS", () => {
  it("gives no two ids one default chord, bar the documented pair", () => {
    for (const a of SHORTCUTS)
      for (const b of SHORTCUTS)
        if (a.id !== b.id && sameChord(a.chord, b.chord) && !mayShareChord(a.id, b.id))
          throw new Error(`${a.id} and ${b.id} share a chord`);
  });

  // An entry that stops existing, or stops sharing, leaves the exception
  // standing over nothing — and the next real collision between those two ids
  // would then be waved through by a rule nobody meant to still apply.
  it("shares a chord only where the exception says so", () => {
    for (const [a, b] of SHARED_CHORDS) {
      const one = SHORTCUTS.find((s) => s.id === a);
      const two = SHORTCUTS.find((s) => s.id === b);
      if (!one || !two) throw new Error(`${a}/${b} names an id that is gone`);
      if (!sameChord(one.chord, two.chord))
        throw new Error(`${a} and ${b} no longer share a chord`);
    }
  });

  // A reserved default fires but cannot be rebound, since the settings tab
  // refuses to record one — so the two lists disagreeing is a shortcut the
  // reader can use and cannot change, with nothing on screen saying why.
  it("ships no default the settings tab would refuse", () => {
    for (const shortcut of SHORTCUTS)
      if (offered(shortcut.id) && isReserved(shortcut.chord)) throw new Error(`${shortcut.id} is reserved`);
  });
});

describe("isReserved", () => {
  it("keeps quit and the editing set, and nothing wider", () => {
    expect(isReserved({ key: "q", meta: true, shift: false, alt: false })).toBe(true);
    expect(isReserved({ key: "c", meta: true, shift: false, alt: false })).toBe(true);
    expect(isReserved({ key: "z", meta: true, shift: true, alt: false })).toBe(true);
    expect(isReserved({ key: "w", meta: true, shift: false, alt: true })).toBe(false);
    // ⌘W is the app's — the menu ships no Close Window item to claim it.
    expect(isReserved({ key: "w", meta: true, shift: false, alt: false })).toBe(false);
    expect(isReserved({ key: "c", meta: true, shift: true, alt: false })).toBe(false);
  });
});

describe("quit", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.resetModules();
  });

  const on = async (platform: string, app = true) => {
    vi.stubGlobal("navigator", { platform });
    vi.stubGlobal("window", app ? { __TAURI_INTERNALS__: {} } : {});
    vi.resetModules();
    return import("./shortcuts");
  };
  const q = { key: "q", meta: true, shift: false, alt: false };

  it("is a row of Linux's app, whose key can be moved", async () => {
    const linux = await on("Linux x86_64");
    expect(linux.offered("quit")).toBe(true);
    expect(linux.isReserved(q)).toBe(false);
  });

  it("is nobody else's, where Q stays reserved", async () => {
    for (const [platform, app] of [["MacIntel", true], ["Win32", true], ["Linux x86_64", false]] as const) {
      const other = await on(platform, app);
      expect(other.offered("quit")).toBe(false);
      expect(other.isReserved(q)).toBe(true);
    }
  });
});

describe("chordFromKey", () => {
  it("refuses a bare printable, shifted or not", () => {
    expect(press({ key: "a", code: "KeyA" })).toBeNull();
    expect(press({ key: "A", code: "KeyA", shiftKey: true })).toBeNull();
  });

  it("takes a non-character key under Shift, never bare", () => {
    expect(press({ key: "Tab", code: "Tab", shiftKey: true })).toEqual({
      key: "Tab", meta: false, shift: true, alt: false,
    });
    expect(press({ key: "Tab", code: "Tab" })).toBeNull();
    expect(press({ key: "ArrowDown", code: "ArrowDown" })).toBeNull();
  });

  it("reads the letter off the physical key under Option", () => {
    expect(press({ key: "ø", code: "KeyO", altKey: true, metaKey: true })).toEqual({
      key: "o", meta: true, shift: false, alt: true, code: "KeyO",
    });
  });

  it("keeps the physical key beside shifted punctuation", () => {
    expect(press({ key: "{", code: "BracketLeft", shiftKey: true, metaKey: true })).toEqual({
      key: "{", meta: true, shift: true, alt: false, code: "BracketLeft",
    });
  });

  it("ignores a modifier pressed alone and Escape", () => {
    expect(press({ key: "Meta", code: "MetaLeft", metaKey: true })).toBeNull();
    expect(press({ key: "Escape", code: "Escape" })).toBeNull();
  });
});

describe("formatChords", () => {
  it("folds keys under shared modifiers into one cap", () => {
    expect(
      formatChords([
        { key: "ArrowUp", meta: true, shift: true, alt: false },
        { key: "ArrowDown", meta: true, shift: true, alt: false },
      ]),
    ).toEqual([[META, "Shift", "↑\u2009↓"]]);
  });

  it("keeps folded brackets apart, so the cap can split them", () => {
    const [caps] = formatChords([
      { key: "{", meta: true, shift: true, alt: false, code: "BracketLeft" },
      { key: "}", meta: true, shift: true, alt: false, code: "BracketRight" },
    ]);
    expect(caps.at(-1)!.split(FOLD)).toEqual(["[", "]"]);
  });

  it("draws a bracket chord by its physical key", () => {
    expect(formatChords([{ key: "{", meta: true, shift: true, alt: false, code: "BracketLeft" }]))
      .toEqual([[META, "Shift", "["]]);
  });
});
