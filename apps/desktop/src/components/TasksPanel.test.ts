import { describe, expect, it } from "vitest";

import { nestRows, taskCounts, taskRuns, type TaskGroup } from "@/components/TasksPanel";
import type { CrewRow } from "@/lib/crew";
import type { PrMark, SessionIndexItem } from "@/types/events";

const row = (sessionId: string, state: Partial<CrewRow> = {}, flags: Partial<SessionIndexItem> = {}): CrewRow => ({
  item: { sessionId, ...flags } as SessionIndexItem,
  busy: false,
  asking: false,
  unread: false,
  background: false,
  serving: [],
  ...state,
});

const mark = (over: Partial<PrMark> = {}): PrMark => ({
  number: 1,
  url: "",
  headRefName: "b",
  isDraft: false,
  state: "OPEN",
  checksState: "CLEAR",
  mergeable: "MERGEABLE",
  mergeStateStatus: "CLEAN",
  reviewDecision: null,
  ...over,
});

const ids = (groups: TaskGroup[]) => groups.map((g) => [g.state, ...g.rows.map((r) => r.item.sessionId)]);

const none = () => undefined;

describe("nestRows", () => {
  it("files subtasks under their parent, at any depth, and an orphan as a task", () => {
    const rows = [
      row("t"),
      row("sub", { nested: true, parent: "t" }),
      row("deep", { nested: true, parent: "sub" }),
      row("orphan", { nested: true, parent: "gone" }),
    ];
    const { top, kids } = nestRows(rows);
    expect(top.map((r) => r.item.sessionId)).toEqual(["t", "orphan"]);
    expect(kids.get("t")?.map((r) => r.item.sessionId)).toEqual(["sub"]);
    expect(kids.get("sub")?.map((r) => r.item.sessionId)).toEqual(["deep"]);
  });
});

describe("taskRuns", () => {
  it("splits even a two-row list, a waiting task above a newer idle one", () => {
    const { groups } = taskRuns([row("idle"), row("ask", { asking: true })], none);
    expect(ids(groups)).toEqual([["asking", "ask"], ["idle", "idle"]]);
  });

  it("groups by state, idle above working, set aside last", () => {
    const { groups } = taskRuns([
      row("idle1"),
      row("busy", { busy: true }),
      row("idle2"),
      row("ask", { asking: true }),
      row("old", {}, { aside: true }),
    ], none);
    expect(ids(groups)).toEqual([["asking", "ask"], ["idle", "idle1", "idle2"], ["busy", "busy"], ["aside", "old"]]);
  });

  it("files a task with background work under working", () => {
    const { groups } = taskRuns([row("idle1"), row("idle2"), row("bg", { background: true }), row("busy", { busy: true })], none);
    expect(ids(groups)).toEqual([["idle", "idle1", "idle2"], ["busy", "bg", "busy"]]);
  });

  it("draws no group for a state with no rows", () => {
    expect(taskRuns([], none).groups).toEqual([]);
    expect(ids(taskRuns([row("busy", { busy: true })], none).groups)).toEqual([["busy", "busy"]]);
  });

  it("leads pinned rows out of the groups", () => {
    const { pinned, groups } = taskRuns([
      row("pin", {}, { pinned: true }),
      row("idle"),
      row("busy", { busy: true }),
    ], none);
    expect(pinned.map((r) => r.item.sessionId)).toEqual(["pin"]);
    expect(ids(groups)).toEqual([["idle", "idle"], ["busy", "busy"]]);
  });

  it("leads with needs you, then ready to merge, then about to be ready, then idle, then working", () => {
    const prs: Record<string, PrMark> = {
      ready: mark(),
      readyBusy: mark(),
      running: mark({ checksState: "RUNNING", mergeStateStatus: "BLOCKED" }),
      review: mark({ reviewDecision: "REVIEW_REQUIRED", mergeStateStatus: "BLOCKED" }),
      failing: mark({ checksState: "FAILING", mergeStateStatus: "BLOCKED" }),
      draft: mark({ isDraft: true, checksState: "RUNNING" }),
      merged: mark({ state: "MERGED", mergeable: null, mergeStateStatus: null }),
    };
    const { groups } = taskRuns(
      [
        row("busy", { busy: true }),
        row("failing"),
        row("merged"),
        row("running"),
        row("draft"),
        row("readyBusy", { busy: true }),
        row("ready"),
        row("review"),
        row("ask", { asking: true }),
      ],
      (r) => prs[r.item.sessionId],
    );
    expect(ids(groups)).toEqual([
      ["asking", "ask"],
      ["ready", "readyBusy", "ready"],
      ["soon", "running", "review"],
      ["idle", "failing", "merged", "draft"],
      ["busy", "busy"],
    ]);
  });
});

describe("taskCounts", () => {
  it("counts working, ready and checks running apart and files the rest as extras, aside left out", () => {
    const prs: Record<string, PrMark> = {
      ready: mark(),
      readyBusy: mark(),
      running: mark({ checksState: "RUNNING", mergeStateStatus: "BLOCKED" }),
      runningBusy: mark({ checksState: "RUNNING", mergeStateStatus: "BLOCKED" }),
      failing: mark({ checksState: "FAILING", mergeStateStatus: "BLOCKED" }),
    };
    const counts = taskCounts(
      [
        row("busy", { busy: true }),
        row("readyBusy", { busy: true }),
        row("ready"),
        row("running"),
        row("runningBusy", { busy: true }),
        row("failing"),
        row("ask", { asking: true, busy: true }),
        row("bg", { background: true }),
        row("idle"),
        row("aside", { busy: true }, { aside: true }),
      ],
      (r) => prs[r.item.sessionId],
    );
    expect(counts).toEqual({ working: 1, ready: 2, checks: 2, other: 4 });
  });

  it("counts nothing for no tasks, or only set-aside ones", () => {
    expect(taskCounts([row("a", {}, { aside: true })], none)).toEqual({ working: 0, ready: 0, checks: 0, other: 0 });
  });
});
