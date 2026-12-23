import { describe, expect, it } from "vitest";

import { CHUNK_ROWS, cutChunks, heldRow, newCut, type Cut } from "./liveChunks";

const names = (from: number, to: number) => Array.from({ length: to - from }, (_, i) => `r${from + i}`);

/// Which chunk each row is in, checking on the way that the cut covers every
/// row once, in order, with no chunk drawn twice.
function placed(cut: Cut, keys: string[], newest = keys.length) {
  const chunks = cutChunks(cut, keys, newest);
  expect(chunks.map((c) => c.from)).toEqual([0, ...chunks.map((c) => c.to)].slice(0, chunks.length));
  expect(chunks[chunks.length - 1]?.to ?? 0).toBe(keys.length);
  expect(new Set(chunks.map((c) => c.id)).size).toBe(chunks.length);
  return new Map(chunks.flatMap((c) => keys.slice(c.from, c.to).map((key) => [key, c.id] as const)));
}

describe("cutChunks", () => {
  it("cuts first where the rows shown begin, in full chunks above it", () => {
    const chunks = cutChunks(newCut(), names(0, 105), 100);
    expect(chunks.map((c) => [c.from, c.to])).toEqual([[0, 4], [4, 36], [36, 68], [68, 100], [100, 105]]);
  });

  it("keeps every row in its chunk as rows land, and fills one before the next", () => {
    const cut = newCut();
    let before = placed(cut, names(0, 3), 0);
    for (let n = 4; n <= 3 * CHUNK_ROWS; n++) {
      const now = placed(cut, names(0, n));
      for (const [key, id] of before) expect(now.get(key)).toBe(id);
      before = now;
    }
    expect(new Set(before.values()).size).toBe(3);
  });

  it("puts older rows read in above into chunks of their own", () => {
    const cut = newCut();
    const before = placed(cut, names(100, 140), 35);
    const now = placed(cut, names(20, 140));
    for (const [key, id] of before) expect(now.get(key)).toBe(id);
    const older = new Set(names(20, 100).map((key) => now.get(key)));
    expect(older.size).toBe(3);
    for (const id of before.values()) expect(older.has(id)).toBe(false);
  });

  it("keeps a group with the rows it formed among", () => {
    const cut = newCut();
    const keys = names(0, 70);
    const before = placed(cut, keys, 65);
    const at = CHUNK_ROWS + 1;
    const grouped = [...keys.slice(0, at), `group-r${at}`, ...keys.slice(at + 3)];
    const now = placed(cut, grouped);
    for (const key of grouped) if (before.has(key)) expect(now.get(key)).toBe(before.get(key));
    expect(now.get(`group-r${at}`)).toBe(before.get(`r${at - 1}`));
  });

  it("takes a turn whose first row became a group", () => {
    const cut = newCut();
    const before = placed(cut, names(0, 10), 5);
    const now = placed(cut, ["group-r0", ...names(3, 10)]);
    for (const key of names(3, 10)) expect(now.get(key)).toBe(before.get(key));
  });

  it("keeps a chunk in one piece when a group splits again", () => {
    const cut = newCut();
    placed(cut, ["a", "b"], 0);
    placed(cut, ["x", "a", "b"]);
    placed(cut, ["x", "group-a", "y"]);
    placed(cut, ["x", "a", "b", "c", "y"]);
  });

  it("never gives a chunk the id of one that is gone", () => {
    const cut = newCut();
    const gone = placed(cut, names(0, CHUNK_ROWS + 1), 0).get(`r${CHUNK_ROWS}`);
    placed(cut, names(0, CHUNK_ROWS));
    expect(placed(cut, [...names(0, CHUNK_ROWS), "later"]).get("later")).not.toBe(gone);
  });

  it("holds through any order of landing, grouping, splitting and older rows", () => {
    let seed = 7;
    const roll = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
    const cut = newCut();
    let rows = names(1000, 1040).map((name) => [name]);
    let [low, high] = [1000, 1040];
    for (let step = 0; step < 2000; step++) {
      const at = roll(rows.length);
      const kind = roll(12);
      if (kind === 0) rows = [...names(low - 9, low).map((name) => [name]), ...rows];
      else if (kind < 4) rows = [...rows.slice(0, at), rows.slice(at, at + 3).flat(), ...rows.slice(at + 3)];
      else if (kind < 7) rows = [...rows.slice(0, at), ...rows[at].map((name) => [name]), ...rows.slice(at + 1)];
      else rows = [...rows, [`r${high++}`]];
      if (kind === 0) low -= 9;
      placed(cut, rows.map((row) => (row.length > 1 ? `group-${row[0]}` : row[0])));
    }
  });

  it("answers nothing for no rows", () => {
    expect(cutChunks(newCut(), [], 0)).toEqual([]);
  });
});

describe("heldRow", () => {
  const keys = names(0, 8);
  const sat = new Map(keys.map((key, i) => [key, i * 36]));

  it("is the first row that was on screen, not one above it", () => {
    expect(heldRow(keys, 0, sat, 3 * 36)).toBe(3);
  });

  it("is still that row once newer ones have pushed it out", () => {
    expect(heldRow([...keys, "new1", "new2"], 0, sat, 3 * 36)).toBe(3);
  });

  it("takes the window's top as rounded", () => {
    const half = new Map(keys.map((key, i) => [key, i * 36.5]));
    expect(heldRow(keys, 0, half, Math.round(3 * 36.5))).toBe(3);
  });

  it("is the next one on screen where the first joined a group", () => {
    expect(heldRow(["r0", "r1", "group-r2", "r5", "r6"], 0, sat, 3 * 36)).toBe(3);
  });

  it("falls back to a row above where a group took every one on screen", () => {
    expect(heldRow(["r0", "r1", "group-r2"], 0, sat, 3 * 36)).toBe(0);
  });

  it("is never a row out of layout, nor one never measured", () => {
    expect(heldRow(["r0", "r1", "new"], 1, sat, 3 * 36)).toBe(1);
    expect(heldRow(["r0", "new"], 1, sat, 3 * 36)).toBe(-1);
    expect(heldRow([], 0, new Map(), 0)).toBe(-1);
  });
});
