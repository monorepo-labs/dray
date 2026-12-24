import { describe, expect, it } from "vitest";

import { keep, keepRows, keepValues, overtaken, patchRow, retitled, stillRunning, withEntry, withRow } from "@/lib/keep";
import type { SessionIndexItem, SessionSnapshot } from "@/types/events";

type Row = { sessionId: string; title: string; issues: { id: string }[]; continueAt?: string };
const row = (sessionId: string, title = "one", issues: { id: string }[] = []): Row => ({ sessionId, title, issues });

describe("keep", () => {
  it("keeps the old object where a fresh copy says the same", () => {
    const was = row("a", "one", [{ id: "x" }]);
    expect(keep(was, row("a", "one", [{ id: "x" }]))).toBe(was);
  });

  it("takes the new one where any field moved, nested ones too", () => {
    const was = row("a", "one", [{ id: "x" }]);
    for (const next of [row("a", "two", [{ id: "x" }]), row("a", "one", [{ id: "y" }]), row("a", "one")]) {
      expect(keep(was, next)).toBe(next);
    }
  });

  it("sees a field that came or went, and reads undefined as left out", () => {
    const was = row("a");
    const gained = { ...was, continueAt: "now" };
    expect(keep(was, gained)).toBe(gained);
    expect(keep(gained, was)).toBe(was);
    expect(keep(was, { ...was, continueAt: undefined })).toBe(was);
  });
});

describe("patchRow", () => {
  const rows = [row("a"), row("b"), row("c")];

  it("changes one row and leaves the others the objects they were", () => {
    const next = patchRow(rows, "b", (r) => ({ ...r, title: "two" }));
    expect(next.map((r) => r.title)).toEqual(["one", "two", "one"]);
    expect(next[0]).toBe(rows[0]);
    expect(next[2]).toBe(rows[2]);
    expect(rows[1].title).toBe("one");
  });

  it("answers the same list where nothing moved or the row is not here", () => {
    expect(patchRow(rows, "b", (r) => ({ ...r }))).toBe(rows);
    expect(patchRow(rows, "z", () => row("z"))).toBe(rows);
  });
});

describe("fresh reads", () => {
  it("keeps unmoved rows and follows the read's order and members", () => {
    const prev = [row("a"), row("b"), row("c")];
    const next = keepRows(prev, [row("c"), row("a", "two"), row("d")]);
    expect(next.map((r) => r.sessionId)).toEqual(["c", "a", "d"]);
    expect(next[0]).toBe(prev[2]);
    expect(next[1].title).toBe("two");
  });

  it("keeps unmoved values and drops the ones that left", () => {
    const prev = { a: { text: "hi" }, b: { text: "yo" } };
    const next = keepValues(prev, { a: { text: "hi" } });
    expect(next.a).toBe(prev.a);
    expect(next).toEqual({ a: { text: "hi" } });
  });

  it("answers the same record for a value it already holds", () => {
    const statuses = { a: "idle" };
    expect(withEntry(statuses, "a", "idle")).toBe(statuses);
    expect(withEntry(statuses, "a", "in_progress")).toEqual({ a: "in_progress" });
  });
});

describe("a read its server's newer events overtook", () => {
  const ids = (rows: Row[]) => rows.map((r) => r.sessionId).sort();

  it("keeps a task made since, and never brings back one that left", () => {
    const moved = (id: string) => id === "made" || id === "gone";
    expect(ids(overtaken([row("a"), row("made")], [row("a"), row("gone")], moved))).toEqual(["a", "made"]);
  });

  it("keeps the newer row of one that moved since, and the read's of the rest", () => {
    const kept = overtaken([row("a", "old"), row("b", "new")], [row("a", "read"), row("b", "read")], (id) => id === "b");
    expect(kept.map((r) => r.title)).toEqual(["read", "new"]);
  });

  it("lets a running task outrank a read mark made on its older row", () => {
    const read = [{ sessionId: "a", status: "in_progress" }, { sessionId: "b", status: "idle" }];
    expect(stillRunning({ a: "idle", b: "idle" }, read, {})).toEqual({ a: "in_progress", b: "idle" });
  });

  it("leaves a status with a live word since, and the same record where none moved", () => {
    const status = { a: "idle" };
    expect(stillRunning(status, [{ sessionId: "a", status: "in_progress" }], { a: "idle" })).toBe(status);
  });
});

describe("a title given elsewhere", () => {
  it("reaches the open chat with the rest of its row", () => {
    const open = { sessionId: "a", title: "old", titleLocked: false, archived: false, events: [] } as unknown as SessionSnapshot;
    const row = { sessionId: "a", title: "new", titleLocked: true, archived: true } as unknown as SessionIndexItem;
    expect(withRow(open, row)).toMatchObject({ title: "new", titleLocked: true, archived: true, events: [] });
  });

  it("stands over a row read before it, and only then", () => {
    const [was, read] = [{ title: "one", titleLocked: true }, { title: "two", titleLocked: true }];
    const heard = { title: "three", titleLocked: true };
    expect(retitled(read, was, heard).title).toBe("three");
    expect(retitled(read, was, was)).toBe(read);
    expect(retitled(read, was, { title: "made up", titleLocked: false })).toBe(read);
  });
});
