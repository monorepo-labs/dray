import { describe, expect, it } from "vitest";

import { crewRows, crewSeen, hiddenChildren, inSidebar, kidsByParent, leftToParent, ownPr, withHiddenAsks } from "@/lib/crew";
import type { BackgroundTask, PrMark, SessionIndexItem, SessionStatus } from "@/types/events";

const item = (
  sessionId: string,
  parentSessionId: string | null,
  extra: Partial<SessionIndexItem> = {},
): SessionIndexItem => ({
  sessionId,
  harness: "claude_code",
  cwd: `/work/${sessionId}`,
  projectPath: "/work",
  branch: null,
  worktreeName: null,
  worktreeRemoved: false,
  inPlace: false,
  title: sessionId,
  titleLocked: false,
  model: "opus",
  effort: null,
  permissionMode: "auto",
  fast: false,
  status: "idle",
  forkFrom: null,
  threadId: null,
  issues: [],
  parentSessionId,
  created: "2026-09-01T00:00:00Z",
  modified: "2026-09-01T00:00:00Z",
  archived: false,
  pinned: false,
  hidden: false,
  aside: false,
  continueOff: false,
  ...extra,
});

const quiet = { statusBySession: {} as Record<string, SessionStatus>, askingSessions: new Set<string>() };

const ids = (rows: { item: SessionIndexItem }[]) => rows.map((r) => r.item.sessionId);

describe("crewRows", () => {
  it("lists what the selected session started, and nothing else", () => {
    const items = [item("a", null), item("b", "a"), item("c", "a"), item("d", null), item("e", "d")];
    expect(ids(crewRows(items, "a", quiet))).toEqual(["b", "c"]);
  });

  it("answers empty for a session that spawned nothing", () => {
    const items = [item("a", null), item("b", "a")];
    expect(crewRows(items, "b", quiet)).toEqual([]);
    expect(crewRows(items, null, quiet)).toEqual([]);
  });

  // A grandchild's card must surface on the root too: a hidden parent is
  // never the selection, so it would otherwise be unanswerable.
  it("walks every depth, each child followed by its own", () => {
    const items = [
      item("a", null),
      item("b", "a", { created: "2026-09-02T00:00:00Z" }),
      item("c", "b"),
      item("d", "a", { created: "2026-09-01T00:00:00Z" }),
    ];
    expect(ids(crewRows(items, "a", quiet))).toEqual(["b", "c", "d"]);
    expect(ids(crewRows(items, "b", quiet))).toEqual(["c"]);
  });

  it("counts a bot chat's earlier sessions' tasks as its own", () => {
    const items = [
      item("old", null),
      item("new", null),
      item("t1", "old", { created: "2026-09-01T00:00:00Z" }),
      item("t2", "new", { created: "2026-09-02T00:00:00Z" }),
    ];
    expect(ids(crewRows(items, "new", quiet, ["old"]))).toEqual(["t2", "t1"]);
  });

  // A bot's task settled with a sub-task still running: the settled task is
  // on the other side of the index, so the adoption is the only way to the bot.
  it("lists a sub-task whose parent is settled under the session that adopted it", () => {
    const items = [
      item("bot", null),
      item("task", "bot", { created: "2026-09-02T00:00:00Z" }),
      item("sub", "task", { hidden: true }),
      item("orphan", "settled", { hidden: true, adoptedBy: "bot" }),
    ];
    expect(ids(crewRows(items, "bot", quiet))).toEqual(["task", "sub", "orphan"]);
  });

  it("survives a cycle in the index", () => {
    const items = [item("a", null), item("b", "a"), item("c", "b"), item("a", "c")];
    expect(ids(crewRows(items, "a", quiet))).toEqual(["b", "c"]);
  });

  it("refuses a session that names itself as its own parent", () => {
    const items = [item("a", null), item("a2", "a2"), item("b", "a")];
    expect(ids(crewRows(items, "a2", quiet))).toEqual([]);
  });

  it("drops archived sessions, and what sits under them", () => {
    const items = [
      item("a", null),
      item("b", "a", { archived: true }),
      item("b2", "b"),
      item("c", "a"),
    ];
    expect(ids(crewRows(items, "a", quiet))).toEqual(["c"]);
  });

  // Newest first, and read off `created`: `modified` moves every time a
  // session's turn ends, which would slide an open strip out from under
  // somebody reading it.
  it("puts the newest first and holds that order across a turn ending", () => {
    const items = [
      item("old", "a", { created: "2026-09-01T00:00:00Z", modified: "2026-09-09T00:00:00Z" }),
      item("a", null),
      item("new", "a", { created: "2026-09-05T00:00:00Z", modified: "2026-09-02T00:00:00Z" }),
    ];
    expect(ids(crewRows(items, "a", quiet))).toEqual(["new", "old"]);
  });

  it("reads live status over the index's", () => {
    const items = [item("a", null), item("b", "a", { status: "completed" })];
    const live = { statusBySession: { b: "idle" as SessionStatus }, askingSessions: new Set<string>() };
    expect(crewRows(items, "a", live)[0].unread).toBe(false);
    expect(crewRows(items, "a", quiet)[0].unread).toBe(true);
  });

  // The backend reports a session blocked on a card as `in_progress` and is
  // right to — the turn is still open. The row has to say the opposite thing.
  it("asking outranks the in_progress the backend still reports", () => {
    const items = [item("a", null), item("b", "a", { status: "in_progress" })];
    const live = { statusBySession: {}, askingSessions: new Set(["b"]) };
    const [row] = crewRows(items, "a", live);
    expect(row.asking).toBe(true);
    expect(row.busy).toBe(false);
  });

  // A turn over with a background shell still running reads as idle without
  // this, and the reader takes the task for finished.
  it("flags a background task only once no turn runs", () => {
    const items = [item("a", null), item("b", "a"), item("c", "a", { status: "in_progress" })];
    const task = { taskId: "t", toolUseId: "u", kind: "local_bash", description: "dev server" } as unknown as BackgroundTask;
    const live = { statusBySession: {}, askingSessions: new Set<string>(), tasksBySession: { b: [task], c: [task] } };
    const [b, c] = crewRows(items, "a", live);
    expect(b.background).toBe(true);
    expect(c.background).toBe(false);
    expect(crewRows(items, "a", quiet)[0].background).toBe(false);
  });

  // A task that ended its turn leaving a dev server up waits on the reader.
  it("reads a task left only serving as not in the background", () => {
    const items = [item("a", null), item("b", "a"), item("c", "a", { status: "in_progress" }), item("d", "a")];
    const task = { taskId: "t", taskType: "local_bash", description: "dev server" } as BackgroundTask;
    const live = {
      statusBySession: {},
      askingSessions: new Set<string>(),
      tasksBySession: { b: [task], c: [task] },
      servingBySession: { b: [5173], c: [5173], d: [5173] },
    };
    const [b, c, d] = crewRows(items, "a", live);
    expect([b.background, b.serving]).toEqual([false, [5173]]);
    expect([c.busy, c.serving]).toEqual([true, []]);
    expect(d.serving).toEqual([]);
  });
});

describe("crewSeen", () => {
  const items = [item("a", null), item("b", "a"), item("c", "a")];

  // The regression. `announce` used to read a set filtered by `asking`, which
  // the very event being announced is what sets — so a child raising a card was
  // judged off screen, given a notice, and then drew the card a render later
  // anyway.
  it("names every row, whatever it is doing", () => {
    expect(crewSeen(crewRows(items, "a", quiet), true)).toEqual(["b", "c"]);
    const live = { statusBySession: {}, askingSessions: new Set(["b"]) };
    expect(crewSeen(crewRows(items, "a", live), true)).toEqual(["b", "c"]);
  });

  // Behind another view tab, on the issues page or beside a split: a child
  // whose card cannot be seen must still announce.
  it("names nobody where the column is not drawn", () => {
    expect(crewSeen(crewRows(items, "a", quiet), false)).toEqual([]);
  });
});

describe("hidden sessions", () => {
  const items = [
    item("a", null),
    item("review", "a", { hidden: true }),
    item("shown", "a"),
    item("orphan", "gone", { hidden: true }),
  ];

  it("leaves a hidden child out of the sidebar while its parent is listed", () => {
    expect(inSidebar(items).map((i) => i.sessionId)).toEqual(["a", "shown", "orphan"]);
  });

  it("leaves a bot's own chat to the Bots section", () => {
    const bot = { id: "b", name: "Ops", path: "/h/bots/b", created: "" };
    const withBot = [...items, item("chat", null, { cwd: "/h/bots/b" })];
    expect(inSidebar(withBot, [bot]).map((i) => i.sessionId)).toEqual(["a", "shown", "orphan"]);
  });

  it("leaves a hidden child out when a filter has dropped its parent", () => {
    const filtered = items.filter((i) => i.sessionId !== "a");
    expect(inSidebar(filtered, [], items).map((i) => i.sessionId)).toEqual(["shown", "orphan"]);
  });

  it("keeps a bot's settled chat in the history", () => {
    const bot = { id: "b", name: "Ops", path: "/h/bots/b", created: "" };
    const settled = [item("old", null, { cwd: "/h/bots/b", archived: true })];
    expect(inSidebar(settled, [bot]).map((i) => i.sessionId)).toEqual(["old"]);
  });

  // Its parent task settled, a bot's sub-task belongs to the bot: never loose.
  it("leaves out a hidden child adopted by a listed session", () => {
    const adopted = [...items, item("sub", "settled-task", { hidden: true, adoptedBy: "a" })];
    expect(inSidebar(adopted).map((i) => i.sessionId)).toEqual(["a", "shown", "orphan"]);
  });

  it("lights the adopter of a hidden asker", () => {
    const adopted = [...items, item("sub", "settled-task", { hidden: true, adoptedBy: "review" })];
    expect([...withHiddenAsks(adopted, new Set(["sub"]))].sort()).toEqual(["a", "review", "sub"]);
  });

  it("carries an adopted child along with its adopter", () => {
    const adopted = [...items, item("sub", "gone-task", { hidden: true, adoptedBy: "a" })];
    expect(hiddenChildren(adopted, "a").map((i) => i.sessionId)).toEqual(["review", "sub"]);
  });

  it("leaves a settled hidden child out of the settled list too", () => {
    const settled = [item("a", null, { archived: true }), item("review", "a", { hidden: true, archived: true })];
    expect(inSidebar(settled).map((i) => i.sessionId)).toEqual(["a"]);
  });

  it("still lists it under the parent", () => {
    expect(ids(crewRows(items, "a", quiet))).toContain("review");
  });

  it("lights the parent of a hidden asker, and no one else's", () => {
    const deep = [...items, item("sub", "review", { hidden: true })];
    expect([...withHiddenAsks(deep, new Set(["sub"]))].sort()).toEqual(["a", "review", "sub"]);
    expect([...withHiddenAsks(deep, new Set(["shown"]))]).toEqual(["shown"]);
  });

  it("names only the hidden children for a cascade", () => {
    expect(hiddenChildren(items, "a").map((i) => i.sessionId)).toEqual(["review"]);
  });
});

describe("leftToParent", () => {
  it("quiets a hidden session's done and ready-to-merge, never its cards", () => {
    const hidden = item("h", "p", { hidden: true });
    expect(leftToParent(hidden, "completed")).toBe(true);
    expect(leftToParent(hidden, "pr")).toBe(true);
    expect(leftToParent(hidden, "asking")).toBe(false);
    expect(leftToParent(hidden, undefined)).toBe(false);
    expect(leftToParent(item("v", "p"), "completed")).toBe(false);
    expect(leftToParent(undefined, "completed")).toBe(false);
  });
});

describe("kidsByParent", () => {
  it("counts unsettled children and says whether one is mid-turn", () => {
    const items = [
      item("bot", null),
      item("t1", "bot"),
      item("t2", "bot"),
      item("c1", "t1", { hidden: true }),
      item("c2", "t1", { hidden: true }),
      item("c3", "t2", { hidden: true, archived: true }),
      item("r", "t2", { routineRun: "routine" }),
    ];
    const kids = kidsByParent(items, { statusBySession: { c2: "in_progress" }, askingSessions: new Set() });
    expect(kids.get("bot")).toEqual({ count: 2, working: false });
    expect(kids.get("t1")).toEqual({ count: 2, working: true });
    // Settled children and routine runs count for nothing.
    expect(kids.get("t2")).toBeUndefined();
  });

  it("reads a child standing on a card as not working", () => {
    const items = [item("t", null), item("c", "t")];
    const kids = kidsByParent(items, { statusBySession: { c: "in_progress" }, askingSessions: new Set(["c"]) });
    expect(kids.get("t")).toEqual({ count: 1, working: false });
  });

  it("narrows to the children `only` lets through", () => {
    const items = [item("t", null), item("shown", "t"), item("hid", "t", { hidden: true })];
    expect(kidsByParent(items, quiet, (i) => !!i.hidden).get("t")).toEqual({ count: 1, working: false });
  });

  it("counts a child of a settled parent under the session that adopted it", () => {
    const items = [item("bot", null), item("t", "bot", { archived: true }), item("c", "t", { adoptedBy: "bot" })];
    expect(kidsByParent(items, quiet).get("bot")).toEqual({ count: 1, working: false });
  });
});

describe("crewRows lineage", () => {
  it("names a nested row's parent", () => {
    const items = [item("bot", null), item("t", "bot"), item("c", "t", { hidden: true })];
    const [t, c] = crewRows(items, "bot", { statusBySession: { c: "in_progress" }, askingSessions: new Set() });
    expect(t.parent).toBeUndefined();
    expect(c.nested).toBe(true);
    expect(c.parent).toBe("t");
  });
});

describe("ownPr", () => {
  const pr = (number: number) => ({ number, url: `https://github.com/o/r/pull/${number}` }) as PrMark;
  const items = [item("bot", null), item("t", "bot"), item("same", "t"), item("own", "t")];
  const byId = new Map(items.map((i) => [i.sessionId, i]));
  const prs: Record<string, PrMark> = { t: pr(1), same: pr(1), own: pr(2) };
  const rows = crewRows(items, "bot", { statusBySession: {}, askingSessions: new Set() });
  const of = (id: string) => ownPr(rows.find((r) => r.item.sessionId === id)!, (i) => prs[i.sessionId], byId);

  it("leaves a subtask on its parent's branch no PR of its own", () => {
    expect(of("t")?.number).toBe(1);
    expect(of("same")).toBeUndefined();
  });

  it("keeps a subtask's own PR", () => {
    expect(of("own")?.number).toBe(2);
  });
});
