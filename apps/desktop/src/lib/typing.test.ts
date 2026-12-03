import { describe, expect, it } from "vitest";

import { RENEW_MS, typingDue } from "./typing";

describe("typingDue", () => {
  it("says a burst of keys once and renews inside the server's lease", () => {
    const last = new Map<string, number>();
    expect(typingDue(last, "s1", 0)).toBe(true);
    expect(typingDue(last, "s1", 500)).toBe(false);
    expect(typingDue(last, "s1", RENEW_MS - 1)).toBe(false);
    expect(typingDue(last, "s1", RENEW_MS)).toBe(true);
    // The renewal must land before the server's 30s lease lapses.
    expect(RENEW_MS).toBeLessThan(30_000);
  });

  it("keeps each chat apart", () => {
    const last = new Map<string, number>();
    expect(typingDue(last, "s1", 0)).toBe(true);
    expect(typingDue(last, "s2", 10)).toBe(true);
    expect(typingDue(last, "s1", 20)).toBe(false);
  });
});
