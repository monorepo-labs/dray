import { describe, expect, it } from "vitest";

import { CHUNK_ROWS, cutChunks } from "./liveChunks";

const names = (from: number, to: number) => Array.from({ length: to - from }, (_, i) => `r${from + i}`);

/// Which chunk each row is in, checking on the way that the cut covers every
/// row once, in order, with no chunk drawn twice.
function placed(given: Map<string, number>, keys: string[], newest = keys.length) {
  const chunks = cutChunks(given, keys, newest);
  expect(chunks.map((c) => c.from)).toEqual([0, ...chunks.map((c) => c.to)].slice(0, chunks.length));
  expect(chunks[chunks.length - 1]?.to ?? 0).toBe(keys.length);
  expect(new Set(chunks.map((c) => c.id)).size).toBe(chunks.length);
  return new Map(chunks.flatMap((c) => keys.slice(c.from, c.to).map((key) => [key, c.id] as const)));
}

describe("cutChunks", () => {
  it("cuts first where the rows shown begin, in full chunks above it", () => {
    const chunks = cutChunks(new Map(), names(0, 105), 100);
    expect(chunks.map((c) => [c.from, c.to])).toEqual([[0, 4], [4, 36], [36, 68], [68, 100], [100, 105]]);
  });

  it("keeps every row in its chunk as rows land, and fills one before the next", () => {
    const given = new Map<string, number>();
    let before = placed(given, names(0, 3), 0);
    for (let n = 4; n <= 3 * CHUNK_ROWS; n++) {
      const now = placed(given, names(0, n));
      for (const [key, id] of before) expect(now.get(key)).toBe(id);
      before = now;
    }
    expect(new Set(before.values()).size).toBe(3);
  });

  it("puts older rows read in above into chunks of their own", () => {
    const given = new Map<string, number>();
    const before = placed(given, names(100, 140), 35);
    const now = placed(given, names(20, 140));
    for (const [key, id] of before) expect(now.get(key)).toBe(id);
    const older = new Set(names(20, 100).map((key) => now.get(key)));
    expect(older.size).toBe(3);
    for (const id of before.values()) expect(older.has(id)).toBe(false);
  });

  it("keeps a group with the rows it formed among", () => {
    const given = new Map<string, number>();
    const keys = names(0, 70);
    const before = placed(given, keys, 65);
    const at = CHUNK_ROWS + 1;
    const grouped = [...keys.slice(0, at), `group-r${at}`, ...keys.slice(at + 3)];
    const now = placed(given, grouped);
    for (const key of grouped) if (before.has(key)) expect(now.get(key)).toBe(before.get(key));
    expect(now.get(`group-r${at}`)).toBe(before.get(`r${at - 1}`));
  });

  it("takes a turn whose first row became a group", () => {
    const given = new Map<string, number>();
    const before = placed(given, names(0, 10), 5);
    const now = placed(given, ["group-r0", ...names(3, 10)]);
    for (const key of names(3, 10)) expect(now.get(key)).toBe(before.get(key));
  });

  it("answers nothing for no rows", () => {
    expect(cutChunks(new Map(), [], 0)).toEqual([]);
  });
});
