import { describe, expect, it } from "vitest";

import type { CrewRow } from "@/lib/crew";
import {
  STALL_MS,
  cardRows,
  compactAge,
  fixAskDone,
  fixLine,
  freshStalls,
  needLine,
  onCard,
  stalledTasks,
  waitingOnChildren,
  type Stall,
} from "@/lib/stalled";
import type { PrMark, SessionIndexItem } from "@/types/events";

const T0 = Date.parse("2026-11-12T10:00:00Z");

/// Marks read since the task last moved.
const fresh = () => true;

function row(id: string, over: Partial<CrewRow> = {}, item: Partial<SessionIndexItem> = {}): CrewRow {
  return {
    item: { sessionId: id, title: id, modified: new Date(T0).toISOString(), ...item } as SessionIndexItem,
    busy: false,
    background: false,
    serving: [],
    asking: false,
    unread: false,
    ...over,
  };
}

function pr(over: Partial<PrMark> = {}): PrMark {
  return {
    number: 908,
    url: "",
    headRefName: "b",
    isDraft: false,
    state: "OPEN",
    checksState: "CLEAR",
    mergeable: "MERGEABLE",
    mergeStateStatus: "CLEAN",
    reviewDecision: null,
    ...over,
  };
}

describe("stalledTasks", () => {
  it("waits two minutes before calling an idle task stalled", () => {
    expect(STALL_MS).toBe(2 * 60_000);
    const rows = [row("a")];
    expect(stalledTasks(rows, () => undefined, new Map(), T0 + STALL_MS - 1, fresh)).toEqual([]);
    const [s] = stalledTasks(rows, () => undefined, new Map(), T0 + STALL_MS, fresh);
    expect(s.kind).toBe("waiting");
  });

  it("skips a task that is working, asking or set aside", () => {
    const rows = [
      row("a", { busy: true }),
      row("b", { asking: true }),
      row("c", {}, { aside: true }),
      row("d", { background: true }),
    ];
    expect(stalledTasks(rows, () => undefined, new Map(), T0 + 2 * STALL_MS, fresh)).toEqual([]);
    const conflict = () => pr({ mergeable: "CONFLICTING" });
    expect(stalledTasks(rows, conflict, new Map(), T0 + 2 * STALL_MS, fresh)).toEqual([]);
  });

  // "The dev app is running, try it": the server is for the reader, so the
  // task waits on them like any idle one.
  it("calls a task left only serving stalled", () => {
    const [s] = stalledTasks([row("a", { serving: [1420] })], () => undefined, new Map(), T0 + STALL_MS, fresh);
    expect(s.kind).toBe("waiting");
  });

  it("counts a PR already ready from the task's last activity", () => {
    expect(stalledTasks([row("a")], () => pr(), new Map(), T0 + STALL_MS - 1, fresh)).toEqual([]);
    const [s] = stalledTasks([row("a")], () => pr(), new Map(), T0 + STALL_MS, fresh);
    expect(s.kind).toBe("ready");
    expect(s.since).toBe(T0);
  });

  it("counts a PR seen turning ready from when it turned", () => {
    const seen = new Map<string, number>();
    const rows = [row("a")];
    // Blocked but idle long enough: waiting on the reader, not ready.
    expect(stalledTasks(rows, () => pr({ mergeStateStatus: "BLOCKED" }), seen, T0 + STALL_MS, fresh)[0].kind).toBe("waiting");
    const turned = T0 + STALL_MS + 1000;
    expect(stalledTasks(rows, () => pr(), seen, turned, fresh)).toEqual([]);
    const [s] = stalledTasks(rows, () => pr(), seen, turned + STALL_MS, fresh);
    expect(s.kind).toBe("ready");
    expect(s.since).toBe(turned);
  });

  // A draft waits on the reader's look, so the bot hears "waiting", never "ready to merge".
  it("never calls a draft PR ready, even once it is clean", () => {
    const draft = () => pr({ isDraft: true, mergeStateStatus: "DRAFT" });
    const [s] = stalledTasks([row("a")], draft, new Map(), T0 + STALL_MS, fresh);
    expect(s.kind).toBe("waiting");
    const [clean] = stalledTasks([row("a")], () => pr({ isDraft: true }), new Map(), T0 + STALL_MS, fresh);
    expect(clean.kind).toBe("waiting");
  });

  it("keeps a ready PR on the card, checking, while GitHub recomputes it", () => {
    const seen = new Map<string, number>();
    const [ready] = stalledTasks([row("a")], () => pr(), seen, T0 + STALL_MS, fresh);
    expect(ready).toMatchObject({ kind: "ready", checking: false });
    const [checking] = stalledTasks([row("a")], () => pr({ mergeable: "UNKNOWN" }), seen, T0 + STALL_MS, fresh);
    expect(checking).toMatchObject({ kind: "ready", checking: true, key: ready.key, since: T0 });
    const [back] = stalledTasks([row("a")], () => pr(), seen, T0 + STALL_MS, fresh);
    expect(back).toMatchObject({ checking: false, since: T0 });
  });

  it("draws nothing for a PR first seen while GitHub works it out, or last seen not ready", () => {
    const unknown = () => pr({ mergeable: "UNKNOWN" });
    expect(stalledTasks([row("a")], unknown, new Map(), T0 + STALL_MS, fresh)).toEqual([]);
    const seen = new Map<string, number>();
    stalledTasks([row("a")], () => pr({ mergeStateStatus: "BLOCKED" }), seen, T0 + STALL_MS, fresh);
    expect(stalledTasks([row("a")], unknown, seen, T0 + STALL_MS, fresh)).toEqual([]);
  });

  it("never carries one PR's readiness to another on the same task", () => {
    const seen = new Map<string, number>();
    expect(stalledTasks([row("a")], () => pr(), seen, T0 + STALL_MS, fresh)[0].kind).toBe("ready");
    const other = () => pr({ number: 909, mergeable: "UNKNOWN" });
    expect(stalledTasks([row("a")], other, seen, T0 + STALL_MS, fresh)).toEqual([]);
  });

  it("leaves a task whose checks are still running alone", () => {
    const running = () => pr({ checksState: "RUNNING", mergeStateStatus: "BLOCKED" });
    expect(stalledTasks([row("a")], running, new Map(), T0 + 2 * STALL_MS, fresh)).toEqual([]);
  });

  it("hands what the task can mend to the bot, with the problem, at once", () => {
    const at = T0;
    const [conflict] = stalledTasks([row("a")], () => pr({ mergeable: "CONFLICTING" }), new Map(), at, fresh);
    expect(conflict).toMatchObject({ kind: "fix", problem: "PR #908 has merge conflicts." });
    const [failing] = stalledTasks([row("a")], () => pr({ checksState: "FAILING" }), new Map(), at, fresh);
    expect(failing.kind).toBe("fix");
    expect(failing.key).not.toBe(conflict.key);
    const [behind] = stalledTasks([row("a")], () => pr({ mergeStateStatus: "BEHIND" }), new Map(), at, fresh);
    expect(behind).toMatchObject({ kind: "fix", problem: "PR #908 is behind its base branch." });
    const [changes] = stalledTasks([row("a")], () => pr({ reviewDecision: "CHANGES_REQUESTED", mergeStateStatus: "BLOCKED" }), new Map(), at, fresh);
    expect(changes).toMatchObject({ kind: "fix", problem: "A review on PR #908 asked for changes." });
    expect(stalledTasks([row("a")], () => pr({ state: "MERGED" }), new Map(), at, fresh)).toEqual([]);
    const blocked = () => pr({ reviewDecision: "REVIEW_REQUIRED", mergeStateStatus: "BLOCKED" });
    expect(stalledTasks([row("a")], blocked, new Map(), at, fresh)).toEqual([]);
    expect(stalledTasks([row("a")], blocked, new Map(), T0 + STALL_MS, fresh)[0].kind).toBe("waiting");
  });

  it("reads a draft's failing checks as the draft waiting on the reader, never a fix", () => {
    const draft = () => pr({ isDraft: true, checksState: "FAILING", mergeStateStatus: "DRAFT" });
    expect(stalledTasks([row("a")], draft, new Map(), T0, fresh)).toEqual([]);
    const [s] = stalledTasks([row("a")], draft, new Map(), T0 + STALL_MS, fresh);
    expect(s.kind).toBe("waiting");
    expect(s.problem).toBeUndefined();
    const conflict = () => pr({ isDraft: true, checksState: "FAILING", mergeable: "CONFLICTING" });
    expect(stalledTasks([row("a")], conflict, new Map(), T0, fresh)[0].kind).toBe("fix");
    expect(fixAskDone({ pr: 908, status: "checksFailing", at: T0 }, draft())).toBe(true);
  });

  it("waits out the stall on a fix judged by a mark older than the task's last move", () => {
    const failing = () => pr({ checksState: "FAILING" });
    const stale = () => false;
    expect(stalledTasks([row("a")], failing, new Map(), T0 + 60_000, stale)).toEqual([]);
    expect(stalledTasks([row("a")], failing, new Map(), T0 + STALL_MS, stale)[0].kind).toBe("fix");
  });

  it("reads a need only where the bot wrote it since the task moved", () => {
    const stall = (need?: { text: string; at: string }) =>
      stalledTasks([row("a", {}, { need })], () => undefined, new Map(), T0 + STALL_MS, fresh)[0];
    expect(onCard(stall())).toBe(false);
    expect(needLine(stall())).toBeUndefined();
    expect(onCard(stall({ text: "Pick one", at: new Date(T0 + 1000).toISOString() }))).toBe(true);
    expect(needLine(stall({ text: "Pick one", at: new Date(T0 + 1000).toISOString() }))).toBe("Pick one");
    expect(needLine(stall({ text: "Pick one", at: new Date(T0 - 1000).toISOString() }))).toBeUndefined();
    expect(onCard(stalledTasks([row("a")], () => pr(), new Map(), T0 + STALL_MS, fresh)[0])).toBe(true);
    expect(onCard(stalledTasks([row("a")], () => pr({ mergeable: "CONFLICTING" }), new Map(), T0, fresh)[0])).toBe(false);
  });

  it("counts the card's rows alone: no fix, no waiting row without a line, nothing dismissed", () => {
    const need = { need: { text: "Pick one", at: new Date(T0 + 1000).toISOString() } };
    const rows = [row("a", {}, need), row("b"), row("c"), row("e")];
    const prs: Record<string, PrMark> = { b: pr({ mergeable: "CONFLICTING" }), c: pr({ checksState: "FAILING" }) };
    const stalls = stalledTasks([...rows, row("d", {}, need)], (r) => prs[r.item.sessionId], new Map(), T0 + STALL_MS, fresh);
    expect(stalls).toHaveLength(5);
    const waiting = stalls.filter((s) => s.kind === "waiting" && s.row.item.sessionId !== "e");
    expect(cardRows(stalls, []).map((s) => s.row.item.sessionId)).toEqual(["a", "d"]);
    expect(cardRows(stalls, [waiting[0].key])).toEqual([waiting[1]]);
  });

  it("leaves out a task waiting on a child of its own, and its ancestors", () => {
    const child = (id: string, parent: string, over: Partial<CrewRow> = {}, at = T0) =>
      row(id, over, { parentSessionId: parent, modified: new Date(at).toISOString() });
    const later = T0 + 10 * STALL_MS;
    const judge = (rows: CrewRow[], now = later) =>
      stalledTasks(rows, () => undefined, new Map(), now, fresh).map((s) => s.row.item.sessionId);
    // The tester is working: the task waits on it, not on the reader.
    expect(judge([row("task"), child("tester", "task", { busy: true })])).toEqual([]);
    expect(judge([row("task"), child("tester", "task", { background: true })])).toEqual([]);
    // Two levels down: the task waits on its child's child.
    expect(judge([row("task"), child("sub", "task"), child("tester", "sub", { busy: true })])).toEqual([]);
    // The tester finished after the task last moved: its report is on its way.
    const done = T0 + 9 * STALL_MS;
    expect(judge([row("task"), child("tester", "task", {}, done)], done + STALL_MS - 1)).toEqual([]);
    // A report that never lands holds the task one stall wait at most.
    expect(judge([row("task"), child("tester", "task", {}, done)], done + STALL_MS)).toEqual(["task"]);
    // The report landed and the task moved since: judged as any idle task.
    // The tester, idle past its report, waits on the task and is never stalled.
    const moved = row("task", {}, { modified: new Date(done + 1).toISOString() });
    expect(judge([moved, child("tester", "task", {}, done)], done + 1 + STALL_MS)).toEqual(["task"]);
    // A sub-task's own PR to mend still goes to the bot; a ready one waits on
    // the task, never on the reader's card.
    const prs: Record<string, PrMark> = { c: pr({ mergeable: "CONFLICTING" }), r: pr({ number: 9 }) };
    const kinds = stalledTasks(
      [moved, child("c", "task"), child("r", "task")],
      (r) => prs[r.item.sessionId],
      new Map(),
      done + 1 + STALL_MS,
      fresh,
    ).map((s) => `${s.row.item.sessionId}:${s.kind}`);
    expect(kinds.sort()).toEqual(["c:fix", "task:waiting"]);
    expect([...waitingOnChildren([row("task"), child("tester", "task", { asking: true })], later)]).toEqual(["task"]);
  });

  it("hands each stall to the banner once", () => {
    const seen = new Set<string>();
    const stalls = stalledTasks([row("a"), row("b")], () => undefined, new Map(), T0 + STALL_MS, fresh);
    expect(freshStalls(seen, stalls)).toHaveLength(2);
    expect(freshStalls(seen, stalls)).toHaveLength(0);
  });

  it("says what a task is fixing and since when, while the PR still needs it", () => {
    const conflicting = pr({ mergeable: "CONFLICTING" });
    const [stall] = stalledTasks([row("a")], () => conflicting, new Map(), T0, fresh);
    expect(stall.status).toBe("conflict");
    const ask = { pr: 908, status: stall.status!, at: T0 };
    expect(fixLine(ask, conflicting, T0 + 3 * 60_000)).toBe("Fixing merge conflicts · 3m");
    expect(fixLine(ask, conflicting, T0 + 10_000)).toBe("Fixing merge conflicts · 1m");
    // GitHub recomputing after the task's push holds the line.
    expect(fixLine(ask, pr({ mergeable: "UNKNOWN" }), T0 + 60_000)).toBe("Fixing merge conflicts · 1m");
    for (const moved of [pr(), pr({ state: "MERGED" }), pr({ checksState: "FAILING" }), { ...conflicting, number: 909 }]) {
      expect(fixLine(ask, moved, T0)).toBeUndefined();
      expect(fixAskDone(ask, moved)).toBe(true);
    }
    expect(fixLine(undefined, conflicting, T0)).toBeUndefined();
    expect(fixLine(ask, undefined, T0)).toBeUndefined();
    const failing = { pr: 908, status: "checksFailing" as const, at: T0 };
    expect(fixLine(failing, pr({ checksState: "FAILING" }), T0 + 12 * 60_000)).toBe("Fixing failing checks · 12m");
    expect(fixLine(failing, pr({ checksState: "RUNNING" }), T0)).toBeUndefined();
  });

  it("says its age the way an inbox row does", () => {
    const at = new Date(T0).toISOString();
    expect(compactAge(at, T0 + 45 * 60_000)).toBe("45m");
    expect(compactAge(at, T0 + 2.5 * 3_600_000)).toBe("2h");
    expect(compactAge(at, T0 + 50 * 3_600_000)).toBe("2d");
  });

  it("names a new stall once the task moves", () => {
    const [a] = stalledTasks([row("a")], () => undefined, new Map(), T0 + STALL_MS, fresh);
    const later = new Date(T0 + 1000).toISOString();
    const [b] = stalledTasks([row("a", {}, { modified: later })], () => undefined, new Map(), T0 + 2 * STALL_MS, fresh);
    expect(a.key).not.toBe(b.key);
  });

  it("keeps one key for a fix across checks, so it is nudged once", () => {
    const conflict = () => pr({ mergeable: "CONFLICTING" });
    const [a] = stalledTasks([row("a")], conflict, new Map(), T0, fresh);
    const [b] = stalledTasks([row("a")], conflict, new Map(), T0 + 60_000, fresh);
    expect(a.key).toBe(b.key);
  });
});

describe("needLine", () => {
  // Built by hand rather than through `stalledTasks`, so the test pins the line
  // alone and not the stall timing.
  const stall = (kind: Stall["kind"], need?: string): Stall => ({
    row: row("a", {}, need ? { need: { text: need, at: new Date(T0 + 1000).toISOString() } } : {}),
    pr: pr(),
    kind,
    since: T0,
    key: `a:${kind}`,
  });

  it("draws a need on a ready PR, and nothing where the bot wrote none", () => {
    expect(needLine(stall("ready", "Try the ⌥ hints in the dev app first"))).toBe("Try the ⌥ hints in the dev app first");
    expect(needLine(stall("ready"))).toBeUndefined();
  });

  it("never draws one on a stall the card leaves out", () => {
    expect(needLine(stall("fix", "Fix the checks"))).toBeUndefined();
  });
});
