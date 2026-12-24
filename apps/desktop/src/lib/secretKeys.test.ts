import { describe, expect, it } from "vitest";

import { afterKey, type Typing } from "./secretKeys";

const key = (k: string, mods: Partial<Record<"metaKey" | "ctrlKey" | "altKey" | "shiftKey" | "altGraph", boolean>> = {}) => ({
  key: k,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  ...mods,
});
const typed: Typing = { at: 1000, sent: false };
const sent: Typing = { at: 1000, sent: true };

describe("afterKey", () => {
  it("leaves every key in a secret field alone", () => {
    expect(afterKey(null, key("a"), "field", 1000)).toEqual({ typing: typed, drop: false });
    expect(afterKey(typed, key("Enter"), "field", 1000)).toEqual({ typing: sent, drop: false });
  });

  it("drops what is typed on after the field closed, until a pause", () => {
    const first = afterKey(typed, key("b"), "gone", 2500);
    expect(first).toEqual({ typing: { at: 2500, sent: false }, drop: true });
    const enter = afterKey(first.typing, key("Enter"), "gone", 4000);
    expect(enter).toEqual({ typing: { at: 4000, sent: true }, drop: true });
    expect(afterKey(typed, key("b"), "gone", 3000)).toEqual({ typing: null, drop: false });
  });

  it("drops a space, a shifted key and a paste as well", () => {
    expect(afterKey(typed, key(" "), "gone", 1100).drop).toBe(true);
    expect(afterKey(typed, key("A", { shiftKey: true }), "gone", 1100).drop).toBe(true);
    expect(afterKey(typed, key("@", { ctrlKey: true, altKey: true, altGraph: true }), "gone", 1100, false).drop).toBe(true);
    expect(afterKey(typed, key("v", { metaKey: true }), "gone", 1100, true).drop).toBe(true);
    expect(afterKey(typed, key("v", { ctrlKey: true }), "gone", 1100, false).drop).toBe(true);
  });

  it("lets a message start soon after the Enter that answered the card", () => {
    expect(afterKey(sent, key("h"), "gone", 1400).drop).toBe(true);
    expect(afterKey(sent, key("h"), "gone", 1500).drop).toBe(false);
  });

  it("steps aside once the reader moves on", () => {
    expect(afterKey(typed, key("Tab"), "field", 1100).typing).toBeNull();
    expect(afterKey(typed, key("k", { metaKey: true }), "field", 1100, true).typing).toBeNull();
    expect(afterKey(typed, key("k", { metaKey: true }), "gone", 1100, true)).toEqual({ typing: null, drop: false });
    expect(afterKey(typed, key("b"), "elsewhere", 1100)).toEqual({ typing: null, drop: false });
    expect(afterKey(null, key("b"), "gone", 1100).drop).toBe(false);
  });

  it("reads a modifier on its own as no key at all", () => {
    expect(afterKey(typed, key("Shift", { shiftKey: true }), "gone", 1100)).toEqual({ typing: typed, drop: false });
  });
});
