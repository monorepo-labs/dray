import { beforeAll, describe, expect, it, vi } from "vitest";

import {
  filterSessions,
  isNested,
  placeDrafts,
  sessionGroups,
  sessionRows,
  sessionUnits,
  sortSessions,
} from "@/components/Sidebar";
import type { LiveSessions } from "@/components/Sidebar";
import type { Draft } from "@/hooks/useDrafts";
import type { PrMark, Project, SessionIndexItem } from "@/types/events";

/// Only the fields the ordering reads. Everything else on the index item is
/// irrelevant here and spelling it out would make each case harder to read than
/// the rule it pins.
function item(
  sessionId: string,
  modified: string,
  parentSessionId: string | null = null,
  projectPath = "/repo",
  pinned = false,
): SessionIndexItem {
  return {
    sessionId,
    branch: sessionId,
    modified,
    parentSessionId,
    projectPath,
    pinned,
  } as unknown as SessionIndexItem;
}

/// The same row, pinned. A separate spelling rather than a fifth positional
/// argument at every call, since the project path in front of it is rarely the
/// thing the pinned cases are about.
const pin = (
  sessionId: string,
  modified: string,
  parentSessionId: string | null = null,
  projectPath = "/repo",
) => item(sessionId, modified, parentSessionId, projectPath, true);

const ids = (items: SessionIndexItem[]) => items.map((i) => i.sessionId);

/// Only the field the grouping reads. The list's *order* is the whole of what
/// it takes from a project, so the rest would be noise here.
const project = (path: string) => ({ path }) as unknown as Project;

/// What names each run — the project's own path, a stage, or the one word the
/// pinned group is drawn under.
const label = (group: ReturnType<typeof sessionGroups>[number]) =>
  group.kind === "pinned"
    ? "Pinned"
    : group.kind === "group"
      ? `Group ${group.id}`
      : group.kind === "stage"
        ? group.state
        : group.projectPath;

/// Each run as its heading and the rows drawn under it.
const shape = (groups: ReturnType<typeof sessionGroups>) =>
  groups.map((g) => [label(g), g.rows.map((r) => r.item.sessionId)] as const);

// Ahead of every fixture date, so three idle days never set a row aside here.
// The cases that are about that move the clock themselves.
beforeAll(() => {
  vi.useFakeTimers({ now: new Date("2026-01-01T00:00:00Z"), toFake: ["Date"] });
});

describe("sortSessions", () => {
  it("orders top-level sessions newest first", () => {
    const items = [
      item("old", "2026-01-01T00:00:00Z"),
      item("new", "2026-03-01T00:00:00Z"),
      item("mid", "2026-02-01T00:00:00Z"),
    ];

    expect(ids(sortSessions(items))).toEqual(["new", "mid", "old"]);
  });

  it("puts a spawned session directly under the one that spawned it", () => {
    // The child is the oldest row in the list, so recency alone would sort it
    // last — being under its parent is what this asserts.
    const items = [
      item("parent", "2026-02-01T00:00:00Z"),
      item("other", "2026-03-01T00:00:00Z"),
      item("child", "2026-01-01T00:00:00Z", "parent"),
    ];

    expect(ids(sortSessions(items))).toEqual(["other", "parent", "child"]);
  });

  it("orders siblings among themselves by recency", () => {
    const items = [
      item("parent", "2026-01-01T00:00:00Z"),
      item("younger", "2026-02-01T00:00:00Z", "parent"),
      item("older", "2026-01-15T00:00:00Z", "parent"),
    ];

    expect(ids(sortSessions(items))).toEqual(["parent", "younger", "older"]);
  });

  it("keeps a child whose parent is not on screen", () => {
    // The ordinary case, not an edge one: the parent may be archived, filtered
    // to another project, or deleted. A row that vanished with it would be
    // unreachable.
    const items = [
      item("orphan", "2026-01-01T00:00:00Z", "gone"),
      item("plain", "2026-02-01T00:00:00Z"),
    ];

    expect(ids(sortSessions(items))).toEqual(["plain", "orphan"]);
  });

  it("nests a grandchild under its own parent, not the root", () => {
    const items = [
      item("root", "2026-03-01T00:00:00Z"),
      item("child", "2026-02-01T00:00:00Z", "root"),
      item("grandchild", "2026-01-01T00:00:00Z", "child"),
    ];

    expect(ids(sortSessions(items))).toEqual(["root", "child", "grandchild"]);
  });

  it("returns every session exactly once", () => {
    // The flatMap builds the list from two collections, so a row belonging to
    // neither — or to both — is the failure worth pinning.
    const items = [
      item("a", "2026-03-01T00:00:00Z"),
      item("b", "2026-02-01T00:00:00Z", "a"),
      item("c", "2026-01-01T00:00:00Z", "missing"),
      item("d", "2026-04-01T00:00:00Z"),
    ];

    expect(ids(sortSessions(items)).sort()).toEqual(["a", "b", "c", "d"]);
  });

  it("still draws every row when the index holds a cycle", () => {
    // Nothing should be able to write one, but the walk recurses — so a cycle
    // that did exist would hang the sidebar rather than mis-sort it. Both rows
    // reach no root, so this also pins that they are appended, not dropped.
    const items = [
      item("a", "2026-01-01T00:00:00Z", "b"),
      item("b", "2026-02-01T00:00:00Z", "a"),
      item("free", "2026-03-01T00:00:00Z"),
    ];

    expect(ids(sortSessions(items)).sort()).toEqual(["a", "b", "free"]);
  });

  it("steps the pinned rows first, matching the order drawn", () => {
    // ⌘⇧↑/↓ walks this, so a pin that led the sidebar but sorted last here
    // would make the shortcut step an order nothing on screen shows.
    const items = [
      item("newest", "2026-04-01T00:00:00Z"),
      pin("pinned", "2026-01-01T00:00:00Z"),
      item("mid", "2026-02-01T00:00:00Z"),
    ];

    expect(ids(sortSessions(items))).toEqual(["pinned", "newest", "mid"]);
  });

  it("returns every session exactly once with pins in the list", () => {
    // Three collections build the list now, so a row belonging to none — or to
    // two of them — is still the failure worth pinning.
    const items = [
      pin("a", "2026-03-01T00:00:00Z"),
      item("b", "2026-02-01T00:00:00Z", "a"),
      pin("c", "2026-01-01T00:00:00Z", "b"),
      item("d", "2026-04-01T00:00:00Z"),
    ];

    expect(ids(sortSessions(items)).sort()).toEqual(["a", "b", "c", "d"]);
  });

  it("does not mutate the array it was given", () => {
    const items = [
      item("a", "2026-01-01T00:00:00Z"),
      item("b", "2026-02-01T00:00:00Z"),
    ];
    sortSessions(items);

    expect(ids(items)).toEqual(["a", "b"]);
  });
});

describe("sessionRows", () => {
  /// The layout of one row, in the shape the assertions read most plainly.
  const layout = (rows: ReturnType<typeof sessionRows>) =>
    rows.map((r) => [r.item.sessionId, r.depth, r.guides, r.opens] as const);

  it("draws a grandchild one step further in than its parent", () => {
    // Depth is drawn rather than flattened, so the chain reads as a tree and
    // not as one rail with everything below the root hanging off it.
    const rows = sessionRows([
      item("root", "2026-03-01T00:00:00Z"),
      item("child", "2026-02-01T00:00:00Z", "root"),
      item("grandchild", "2026-01-01T00:00:00Z", "child"),
    ]);

    expect(layout(rows)).toEqual([
      ["root", 0, [], true],
      ["child", 1, [false], true],
      ["grandchild", 2, [false, false], false],
    ]);
  });

  it("keeps an ancestor's rail open past its later descendants", () => {
    // `younger`'s subtree is drawn between `younger` and `older`, so the root's
    // rail has to pass straight through those rows — and close on the last row
    // of the subtree it belongs to, which is `older` itself.
    const rows = sessionRows([
      item("root", "2026-04-01T00:00:00Z"),
      item("younger", "2026-03-01T00:00:00Z", "root"),
      item("older", "2026-01-01T00:00:00Z", "root"),
      item("leaf", "2026-02-01T00:00:00Z", "younger"),
    ]);

    expect(layout(rows)).toEqual([
      ["root", 0, [], true],
      // The root's rail carries on: `older` is still to come.
      ["younger", 1, [true], true],
      // Sits under an open root rail *and* an open `younger` rail.
      ["leaf", 2, [true, false], false],
      // Last of the root's children, so the line ends at this elbow.
      ["older", 1, [false], false],
    ]);
  });

  it("draws a child whose parent is not on screen at the top level", () => {
    // The parent may be archived, filtered to another project, or deleted, so
    // the row draws as a root — a rail reaching for it would point at nothing.
    const rows = sessionRows([
      item("orphan", "2026-01-01T00:00:00Z", "gone"),
      item("plain", "2026-02-01T00:00:00Z"),
    ]);

    expect(layout(rows)).toEqual([
      ["plain", 0, [], false],
      ["orphan", 0, [], false],
    ]);
  });

  it("opens no rail on a row with nothing drawn under it", () => {
    // `opens` is read off what was emitted, not off what the index claims: a
    // cycle can list a child that was already drawn elsewhere, and a rail
    // opened for it would hang below the last row with nothing to reach.
    const rows = sessionRows([
      item("a", "2026-01-01T00:00:00Z", "b"),
      item("b", "2026-02-01T00:00:00Z", "a"),
    ]);

    expect(rows.at(-1)?.opens).toBe(false);
  });
});

describe("a second walk over the same list", () => {
  it("hands each row the guides it had, so a memoised row holds still", () => {
    const items = [
      item("root", "2026-03-01T00:00:00Z"),
      item("child", "2026-02-02T00:00:00Z", "root"),
      item("grandchild", "2026-02-03T00:00:00Z", "child"),
      item("last", "2026-02-01T00:00:00Z", "root"),
    ];
    const [once, again] = [sessionRows(items), sessionRows([...items])];
    expect(once.map((r) => r.guides)).toEqual([[], [true], [true, false], [false]]);
    again.forEach((row, i) => expect(row.guides).toBe(once[i].guides));
  });
});

describe("isNested", () => {
  it("is true only when the parent is in the same list", () => {
    const parent = item("parent", "2026-02-01T00:00:00Z");
    const child = item("child", "2026-01-01T00:00:00Z", "parent");
    const orphan = item("orphan", "2026-01-01T00:00:00Z", "gone");

    // Judged the same way `sortSessions` places the row, so the marker can
    // never point at a parent that isn't drawn.
    const drawn = new Set([parent, child, orphan].map((i) => i.sessionId));
    expect(isNested(child, drawn)).toBe(true);
    expect(isNested(orphan, drawn)).toBe(false);
    expect(isNested(parent, drawn)).toBe(false);
  });
});

describe("sessionGroups", () => {
  const paths = (groups: ReturnType<typeof sessionGroups>) => groups.map(label);

  it("gathers each project's sessions into one run, in the project list's order", () => {
    const items = [
      item("a1", "2026-01-01T00:00:00Z", null, "/a"),
      item("b1", "2026-03-01T00:00:00Z", null, "/b"),
      item("a2", "2026-02-01T00:00:00Z", null, "/a"),
    ];

    // `/a` leads because the project list says so, even though `/b` holds the
    // newest session — and `a2` joins `a1` rather than sitting between the two
    // projects where plain recency would put it.
    expect(shape(sessionGroups(items, [project("/a"), project("/b")]))).toEqual([
      ["/a", ["a2", "a1"]],
      ["/b", ["b1"]],
    ]);
  });

  it("holds the group order still while a session works", () => {
    // The whole reason the order is the project list's: a reply to any session
    // used to lift its project over the others, moving every heading under the
    // reader's eye mid-turn.
    const projects = [project("/a"), project("/b")];
    const before = [
      item("a1", "2026-01-01T00:00:00Z", null, "/a"),
      item("b1", "2026-02-01T00:00:00Z", null, "/b"),
    ];
    const after = [
      item("a1", "2026-01-01T00:00:00Z", null, "/a"),
      item("b1", "2026-09-01T00:00:00Z", null, "/b"),
    ];

    expect(paths(sessionGroups(before, projects))).toEqual(
      paths(sessionGroups(after, projects)),
    );
  });

  it("puts a project nobody attached after the ones that are", () => {
    // A detached project still has sessions to draw; it just has no place in
    // the list that orders the rest.
    const items = [
      item("loose", "2026-03-01T00:00:00Z", null, "/loose"),
      item("known", "2026-01-01T00:00:00Z", null, "/a"),
    ];

    expect(paths(sessionGroups(items, [project("/a")]))).toEqual(["/a", "/loose"]);
  });

  it("keeps a spawned session under its parent's project", () => {
    // A fork can run in another repo, and following its own path would file the
    // child under a second heading with no parent above it.
    const items = [
      item("parent", "2026-02-01T00:00:00Z", null, "/a"),
      item("child", "2026-01-01T00:00:00Z", "parent", "/b"),
    ];

    expect(shape(sessionGroups(items))).toEqual([["/a", ["parent", "child"]]]);
  });

  it("opens no group for a project with no session", () => {
    // Headings come from the rows present, so nothing here can draw one for a
    // project that has no work in the list.
    expect(sessionGroups([]).length).toBe(0);
    expect(
      shape(sessionGroups([item("only", "2026-01-01T00:00:00Z", null, "/a")])),
    ).toEqual([["/a", ["only"]]]);
  });

  it("leaves a single-project list in the order it already had", () => {
    // What keeps the ⌘⇧↑/↓ walk unchanged under a project filter.
    const items = [
      item("old", "2026-01-01T00:00:00Z"),
      item("new", "2026-03-01T00:00:00Z"),
      item("mid", "2026-02-01T00:00:00Z"),
    ];

    expect(ids(sortSessions(items))).toEqual(ids(sessionRows(items).map((r) => r.item)));
  });

  it("leads with the pinned group, above every project", () => {
    // `/a` leads the project list and holds the newest session, and the pin
    // still comes out first — it is the reader's own pick, not another repo.
    const items = [
      item("a1", "2026-03-01T00:00:00Z", null, "/a"),
      pin("b1", "2026-01-01T00:00:00Z", null, "/b"),
    ];

    expect(shape(sessionGroups(items, [project("/a"), project("/b")]))).toEqual([
      ["Pinned", ["b1"]],
      ["/a", ["a1"]],
    ]);
  });

  it("draws a pinned session once, not again under its project", () => {
    // The whole cost of drawing it twice: the reader has to work out which of
    // the two copies is the one they pinned.
    const items = [
      pin("pinned", "2026-02-01T00:00:00Z"),
      item("plain", "2026-01-01T00:00:00Z"),
    ];

    expect(shape(sessionGroups(items))).toEqual([
      ["Pinned", ["pinned"]],
      ["/repo", ["plain"]],
    ]);
  });

  it("opens no pinned group when nothing is pinned", () => {
    // What makes the group disappear under a project filter holding no pins:
    // the caller narrows the list, and an empty half draws no heading.
    expect(paths(sessionGroups([item("only", "2026-01-01T00:00:00Z")]))).toEqual([
      "/repo",
    ]);
  });

  it("orders pinned sessions among themselves by recency", () => {
    const items = [
      pin("older", "2026-01-01T00:00:00Z"),
      pin("newer", "2026-02-01T00:00:00Z"),
    ];

    expect(shape(sessionGroups(items))).toEqual([["Pinned", ["newer", "older"]]]);
  });

  it("opens no Pinned group in the settled list", () => {
    // A pin is what the reader keeps in reach while they work, and a history has
    // nothing left to reach for.
    const items = [
      pin("kept", "2026-02-01T00:00:00Z"),
      item("plain", "2026-01-01T00:00:00Z"),
    ];

    expect(shape(sessionGroups(items, [], undefined, true))).toEqual([
      ["/repo", ["kept", "plain"]],
    ]);
  });

  it("takes a pinned session's children with it", () => {
    // Leaving them behind would split one nest across two headings, drawing a
    // child under a parent that isn't there.
    const items = [
      pin("parent", "2026-02-01T00:00:00Z"),
      item("child", "2026-01-01T00:00:00Z", "parent"),
      item("other", "2026-03-01T00:00:00Z"),
    ];

    expect(shape(sessionGroups(items))).toEqual([
      ["Pinned", ["parent", "child"]],
      ["/repo", ["other"]],
    ]);
  });

  it("nests a grandchild of a pinned session under its own parent", () => {
    const groups = sessionGroups([
      pin("root", "2026-03-01T00:00:00Z"),
      item("child", "2026-02-01T00:00:00Z", "root"),
      item("grandchild", "2026-01-01T00:00:00Z", "child"),
    ]);

    expect(groups[0].rows.map((r) => [r.item.sessionId, r.depth])).toEqual([
      ["root", 0],
      ["child", 1],
      ["grandchild", 2],
    ]);
  });

  it("draws a pinned child at the top of the pinned group, its parent left behind", () => {
    // Pinning a spawned session has to do something. The row moves out on its
    // own and draws as a root there — a rail reaching for a parent drawn under
    // another heading would point at nothing.
    const groups = sessionGroups([
      item("parent", "2026-02-01T00:00:00Z"),
      pin("child", "2026-01-01T00:00:00Z", "parent"),
    ]);

    expect(shape(groups)).toEqual([
      ["Pinned", ["child"]],
      ["/repo", ["parent"]],
    ]);
    expect(groups[0].rows[0].depth).toBe(0);
    // The parent keeps no rail either: the row it opened for is drawn in
    // another group entirely.
    expect(groups[1].rows[0].opens).toBe(false);
  });

  it("draws a pinned child of a pinned parent once, still nested", () => {
    // Both are pinned-side, so the child must not be lifted out beside its
    // parent — and it must not be emitted twice for holding a pin of its own.
    const groups = sessionGroups([
      pin("parent", "2026-02-01T00:00:00Z"),
      pin("child", "2026-01-01T00:00:00Z", "parent"),
    ]);

    expect(shape(groups)).toEqual([["Pinned", ["parent", "child"]]]);
    expect(groups[0].rows.map((r) => r.depth)).toEqual([0, 1]);
  });

  it("keeps a pinned session out of its project's group even in another repo", () => {
    // Pinned spans projects, which is why it can hold no path of its own.
    const items = [
      pin("a1", "2026-01-01T00:00:00Z", null, "/a"),
      pin("b1", "2026-02-01T00:00:00Z", null, "/b"),
      item("a2", "2026-03-01T00:00:00Z", null, "/a"),
    ];

    expect(shape(sessionGroups(items, [project("/a"), project("/b")]))).toEqual([
      ["Pinned", ["b1", "a1"]],
      ["/a", ["a2"]],
    ]);
  });
});

describe("sessionGroups by stage", () => {
  /// The live reading the sidebar hands in. A session named in `asking` is one
  /// holding a permission card or a question, whatever the backend calls it.
  /// `prs` marks a session's branch — every test item's branch is its own id.
  const live = (
    statusBySession: Record<string, string>,
    asking: string[] = [],
    prs: Record<string, Partial<PrMark>> = {},
  ) =>
    ({
      statusBySession,
      asking: new Set(asking),
      prFor: (_repo: string, branch: string | null) =>
        branch && prs[branch]
          ? ({
              state: "OPEN",
              isDraft: false,
              checksState: "CLEAR",
              mergeable: "MERGEABLE",
              mergeStateStatus: "BLOCKED",
              ...prs[branch],
            } as PrMark)
          : undefined,
    }) as unknown as LiveSessions;

  const ready: Partial<PrMark> = { mergeStateStatus: "CLEAN" };
  const running: Partial<PrMark> = { checksState: "RUNNING" };

  it("splits the list into stages, strongest first", () => {
    const items = [
      item("idle", "2026-01-09T00:00:00Z"),
      item("busy", "2026-01-08T00:00:00Z"),
      item("checks", "2026-01-07T00:00:00Z"),
      item("pr", "2026-01-06T00:00:00Z"),
      item("done", "2026-01-05T00:00:00Z"),
      item("donePr", "2026-01-04T00:00:00Z"),
      item("ready", "2026-01-03T00:00:00Z"),
      item("ask", "2026-01-02T00:00:00Z"),
      item("merged", "2026-01-01T00:00:00Z"),
      item("ask2", "2026-01-01T00:00:00Z"),
      item("done2", "2026-01-01T00:00:00Z"),
      item("busyPr", "2026-01-01T00:00:00Z"),
      item("busyChecks", "2026-01-01T00:00:00Z"),
      item("doneMerged", "2026-01-01T00:00:00Z"),
      item("busyMerged", "2026-01-01T00:00:00Z"),
    ];

    // Mid-turn files where it would rest: its row already says so where the
    // timestamp would be — under a PR too, and running checks outrank it.
    // Ready to merge is an open PR like any other. A merged PR holds its
    // session unread or working; only needs-you takes it out.
    expect(
      shape(
        sessionGroups(
          items,
          [],
          live(
            {
              done: "completed",
              done2: "completed",
              donePr: "completed",
              busy: "in_progress",
              busyPr: "in_progress",
              busyChecks: "in_progress",
              doneMerged: "completed",
              busyMerged: "in_progress",
            },
            ["ask", "ask2"],
            {
              checks: running,
              pr: {},
              donePr: {},
              ready,
              merged: { state: "MERGED" },
              ask2: running,
              busyPr: {},
              busyChecks: running,
              doneMerged: { state: "MERGED" },
              busyMerged: { state: "MERGED" },
            },
          ),
        ),
      ),
    ).toEqual([
      ["asking", ["ask", "ask2"]],
      ["completed", ["done", "done2"]],
      ["idle", ["idle", "busy"]],
      ["unreadPr", ["donePr"]],
      ["pr", ["pr", "ready", "busyPr"]],
      ["checks", ["checks", "busyChecks"]],
      ["merged", ["merged", "doneMerged", "busyMerged"]],
    ]);
  });

  it("folds neighbouring single-row PR stages under one break", () => {
    // `pr` holds two rows, so it keeps its own break and cuts the run; the lone
    // stages either side of the empty one still touch on screen.
    const items = [
      item("donePr", "2026-01-06T00:00:00Z"),
      item("pr", "2026-01-05T00:00:00Z"),
      item("pr2", "2026-01-04T00:00:00Z"),
      item("checks", "2026-01-03T00:00:00Z"),
      item("merged", "2026-01-02T00:00:00Z"),
      item("idle", "2026-01-01T00:00:00Z"),
    ];
    const reading = live({ donePr: "completed" }, [], {
      donePr: {},
      pr: {},
      pr2: {},
      checks: running,
      merged: { state: "MERGED" },
    });

    expect(shape(sessionGroups(items, [], reading))).toEqual([
      ["idle", ["idle"]],
      ["unreadPr", ["donePr"]],
      ["pr", ["pr", "pr2"]],
      ["checks", ["checks", "merged"]],
    ]);

    // Without the middle stage the three lone ones run together.
    expect(
      shape(sessionGroups(items.filter((i) => !i.sessionId.startsWith("pr")), [], reading)),
    ).toEqual([
      ["idle", ["idle"]],
      ["unreadPr", ["donePr", "checks", "merged"]],
    ]);
  });

  it("shares one break where needs-you and unread are a single row each", () => {
    const items = [
      item("ask", "2026-01-04T00:00:00Z"),
      item("done", "2026-01-03T00:00:00Z"),
      item("idle", "2026-01-02T00:00:00Z"),
    ];

    expect(shape(sessionGroups(items, [], live({ done: "completed" }, ["ask"])))).toEqual([
      ["asking", ["ask", "done"]],
      ["idle", ["idle"]],
    ]);
  });

  it("reads asking over a PR, and unread over running checks", () => {
    const items = [
      item("a", "2026-01-03T00:00:00Z"),
      item("b", "2026-01-02T00:00:00Z"),
      item("c", "2026-01-01T00:00:00Z"),
    ];

    expect(
      shape(
        sessionGroups(
          items,
          [],
          live({ b: "completed" }, ["a"], { a: ready, b: running, c: { isDraft: true } }),
        ),
      ),
    ).toEqual([
      ["asking", ["a"]],
      // Two lone PR stages, so they share a break; `b` leads as the unread one.
      ["unreadPr", ["b", "c"]],
    ]);
  });

  it("puts every project's rows in one stage, under no project", () => {
    const items = [
      item("a-idle", "2026-01-03T00:00:00Z", null, "/a"),
      item("b-ask", "2026-01-02T00:00:00Z", null, "/b"),
      item("a-ask", "2026-01-01T00:00:00Z", null, "/a"),
    ];

    expect(
      shape(
        sessionGroups(items, [project("/a"), project("/b")], live({}, ["b-ask", "a-ask"])),
      ),
    ).toEqual([
      ["asking", ["b-ask", "a-ask"]],
      ["idle", ["a-idle"]],
    ]);
  });

  it("sinks set-aside and stale rows to the end", () => {
    vi.setSystemTime(new Date("2026-01-10T00:00:00Z"));
    const items = [
      // Set aside by the reader: goes, and its fresh child stays behind.
      { ...item("parked", "2026-01-09T00:00:00Z"), aside: true },
      item("parkedKid", "2026-01-09T00:00:00Z", "parked"),
      item("fresh", "2026-01-08T00:00:00Z"),
      // Stale, but one child moved yesterday, so it stays; its stale child goes.
      item("old", "2026-01-01T00:00:00Z"),
      item("kid", "2026-01-09T00:00:00Z", "old"),
      item("oldKid", "2026-01-01T00:00:00Z", "old"),
      item("stale", "2026-01-02T00:00:00Z"),
      // Stale, its child set aside, but a grandchild is working: stays.
      item("gran", "2026-01-01T00:00:00Z"),
      { ...item("mid", "2026-01-09T00:00:00Z", "gran"), aside: true },
      item("leaf", "2026-01-09T00:00:00Z", "mid"),
    ];
    try {
      expect(shape(sessionGroups(items, [], live({ parked: "completed" })))).toEqual([
        ["idle", ["parkedKid", "leaf", "fresh", "old", "kid", "gran"]],
        ["aside", ["parked", "mid", "stale", "oldKid"]],
      ]);
      // The settled list is a history, and draws no stage at all.
      expect(sessionGroups(items, [], undefined, true).map((g) => g.kind)).not.toContain(
        "stage",
      );
    } finally {
      vi.setSystemTime(new Date("2026-01-01T00:00:00Z"));
    }
  });

  it("carries a whole nest into the strongest stage anything in it holds", () => {
    // The parent is idle and the child is blocked. Ranking on the root alone
    // would leave the run that says "these want you" without the only session
    // in it that does — and split the nest besides.
    const items = [
      item("parent", "2026-01-02T00:00:00Z"),
      item("child", "2026-01-01T00:00:00Z", "parent"),
      item("other", "2026-01-03T00:00:00Z"),
    ];

    expect(shape(sessionGroups(items, [], live({}, ["child"])))).toEqual([
      ["asking", ["parent", "child"]],
      ["idle", ["other"]],
    ]);
  });

  it("falls back to the item's own status where the live map is empty", () => {
    // What a restart leaves: nothing heard this run, `completed` on the index.
    const items = [
      { ...item("unread", "2026-01-01T00:00:00Z"), status: "completed" },
    ] as SessionIndexItem[];

    expect(shape(sessionGroups(items, [], live({})))).toEqual([["completed", ["unread"]]]);
  });

  it("leaves a list under three rows as one run", () => {
    // The split earns its break by making a long list quicker to scan, and
    // there is nothing to scan in two rows.
    const items = [
      item("ask", "2026-01-02T00:00:00Z"),
      item("idle", "2026-01-01T00:00:00Z"),
    ];

    expect(shape(sessionGroups(items, [], live({}, ["ask"])))).toEqual([
      ["asking", ["ask", "idle"]],
    ]);
  });

  it("counts rows rather than nests against the threshold", () => {
    // Two nests, three rows. The count is what the reader sees down the left
    // edge, so a nest of two counts as the two rows it draws.
    const items = [
      item("parent", "2026-01-03T00:00:00Z"),
      item("child", "2026-01-02T00:00:00Z", "parent"),
      item("done", "2026-01-01T00:00:00Z"),
    ];

    expect(shape(sessionGroups(items, [], live({ done: "completed" })))).toEqual([
      ["completed", ["done"]],
      ["idle", ["parent", "child"]],
    ]);
  });

  it("leaves the pinned run whole", () => {
    // Pinned is a set the reader made by hand; splitting it by stage would be
    // the app taking that pick apart.
    const items = [
      pin("p-ask", "2026-01-02T00:00:00Z"),
      pin("p-idle", "2026-01-01T00:00:00Z"),
    ];

    expect(shape(sessionGroups(items, [], live({}, ["p-ask"])))).toEqual([
      ["Pinned", ["p-ask", "p-idle"]],
    ]);
  });

  it("collapses to one run per project with no live reading", () => {
    // The settled list passes none, and keeps its project headings.
    const items = [
      { ...item("done", "2026-01-02T00:00:00Z"), status: "completed" },
      item("plain", "2026-01-01T00:00:00Z"),
    ] as SessionIndexItem[];

    expect(shape(sessionGroups(items))).toEqual([["/repo", ["done", "plain"]]]);
  });

  it("steps the same order it draws", () => {
    const items = [
      item("idle", "2026-01-03T00:00:00Z"),
      item("idle2", "2026-01-02T00:00:00Z"),
      item("ask", "2026-01-01T00:00:00Z"),
    ];
    const reading = live({}, ["ask"]);

    expect(ids(sortSessions(items, [], reading))).toEqual([
      "ask",
      "idle",
      "idle2",
    ]);
  });
});

describe("filterSessions", () => {
  /// The one field the search reads, on top of what the rows around it need to
  /// sit in a nest and under a project.
  const titled = (
    sessionId: string,
    title: string,
    parentSessionId: string | null = null,
    projectPath = "/repo",
  ): SessionIndexItem =>
    ({
      ...item(sessionId, "2026-01-01T00:00:00Z", parentSessionId, projectPath),
      title,
    }) as SessionIndexItem;

  /// The same row, pinned, spelled like `pin` is beside `item`.
  const titledPin = (
    sessionId: string,
    title: string,
    parentSessionId: string | null = null,
    projectPath = "/repo",
  ): SessionIndexItem =>
    ({ ...titled(sessionId, title, parentSessionId, projectPath), pinned: true }) as
      SessionIndexItem;

  it("matches a substring of the title, whatever the case", () => {
    const items = [
      titled("a", "Fix the parser"),
      titled("b", "PARSER rewrite"),
      titled("c", "Sidebar search"),
    ];

    expect(ids(filterSessions(items, "parser"))).toEqual(["a", "b"]);
    expect(ids(filterSessions(items, "PaRsEr"))).toEqual(["a", "b"]);
    expect(ids(filterSessions(items, "search"))).toEqual(["c"]);
  });

  it("hands a blank query the same array back", () => {
    // Identity, not just contents: the memo over this holds while nothing is
    // being searched for, so the rows below keep the objects they were drawn
    // from.
    const items = [titled("a", "Fix the parser")];

    expect(filterSessions(items, "")).toBe(items);
    expect(filterSessions(items, "   ")).toBe(items);
  });

  it("ignores the whitespace around a query", () => {
    const items = [titled("a", "Fix the parser")];

    expect(ids(filterSessions(items, "  parser "))).toEqual(["a"]);
  });

  it("comes back empty when nothing matches", () => {
    expect(filterSessions([titled("a", "Fix the parser")], "codex")).toEqual([]);
  });

  it("draws a child at the top level once its parent is filtered out", () => {
    // The same rule an archived or deleted parent already follows: the row has
    // to stay reachable, and a rail reaching for a parent that isn't drawn
    // would point at nothing.
    const items = [
      titled("parent", "Something else"),
      titled("child", "Fix the parser", "parent"),
    ];
    const found = filterSessions(items, "parser");

    expect(isNested(found[0], new Set(found.map((i) => i.sessionId)))).toBe(false);
    expect(sessionRows(found).map((r) => r.depth)).toEqual([0]);
  });

  it("leaves a project heading with nothing under it undrawn", () => {
    // Filtering happens before grouping, so a group only exists where the
    // search left it a row.
    const items = [
      titled("a1", "Fix the parser", null, "/a"),
      titled("b1", "Sidebar search", null, "/b"),
    ];
    const groups = sessionGroups(filterSessions(items, "parser"), [
      project("/a"),
      project("/b"),
    ]);

    expect(groups.map(label)).toEqual(["/a"]);
  });

  it("narrows the pinned group without emptying it out of the list", () => {
    // A pin that matches stays where the reader put it. Moving it into its
    // project's run under a query would say the pin had been dropped, and the
    // one thing the group exists to say is which rows the reader chose.
    const items = [
      titledPin("kept", "Fix the parser", null, "/a"),
      titledPin("gone", "Ship v2", null, "/a"),
      titled("plain", "parser rewrite", null, "/a"),
    ];
    const groups = sessionGroups(filterSessions(items, "parser"));

    expect(shape(groups)).toEqual([
      ["Pinned", ["kept"]],
      ["/a", ["plain"]],
    ]);
  });

  it("opens no pinned group when no pin matches", () => {
    // The heading follows the rows the same way a project's does — drawn from
    // what is present, never from the fact that pins exist somewhere.
    const items = [
      titledPin("gone", "Ship v2", null, "/a"),
      titled("plain", "parser rewrite", null, "/a"),
    ];

    expect(shape(sessionGroups(filterSessions(items, "parser")))).toEqual([
      ["/a", ["plain"]],
    ]);
  });

  it("draws a match whose pinned parent was filtered out under its project", () => {
    // `splitPinned` reads pinned-ness through ancestors, and the ancestor is
    // gone — so the row is not pinned-side any more and belongs with the rest,
    // the same answer `sessionRows` gives it about depth.
    const items = [
      titledPin("parent", "Ship v2", null, "/a"),
      titled("child", "Fix the parser", "parent", "/a"),
    ];

    expect(shape(sessionGroups(filterSessions(items, "parser")))).toEqual([
      ["/a", ["child"]],
    ]);
  });

  it("leaves the walk stepping exactly the rows drawn", () => {
    // Search narrows the one array both read, so the flattened order is still
    // the rows on screen and nothing else.
    const items = [
      titled("first", "parser one", null, "/a"),
      titled("skipped", "unrelated", null, "/a"),
      titled("second", "parser two", null, "/a"),
    ];
    const found = filterSessions(items, "parser");

    expect(ids(sortSessions(found))).toEqual(["first", "second"]);
  });
});

describe("sessionUnits", () => {
  const live = (
    statusBySession: Record<string, string>,
    asking: string[] = [],
  ) =>
    ({ statusBySession, asking: new Set(asking) }) as unknown as LiveSessions;

  const unitIds = (units: SessionIndexItem[][]) => units.map(ids);

  it("steps projects with no split group in sight", () => {
    const items = [
      item("a", "2026-01-04T00:00:00Z", null, "/repo"),
      item("b", "2026-01-03T00:00:00Z", null, "/repo"),
      item("c", "2026-01-02T00:00:00Z", null, "/other"),
    ];
    expect(unitIds(sessionUnits(items, [project("/repo"), project("/other")]))).toEqual([
      ["a", "b"],
      ["c"],
    ]);
  });

  it("steps each stage, across projects", () => {
    const items = [
      item("idle", "2026-01-03T00:00:00Z"),
      item("done", "2026-01-02T00:00:00Z"),
      item("ask", "2026-01-01T00:00:00Z"),
      item("elsewhere", "2026-01-04T00:00:00Z", null, "/other"),
    ];
    const reading = live({ done: "completed", ask: "in_progress" }, ["ask"]);
    expect(unitIds(sessionUnits(items, [project("/repo"), project("/other")], reading))).toEqual([
      ["ask", "done"],
      ["elsewhere", "idle"],
    ]);
  });

  it("keeps a split group and the pins as steps of their own", () => {
    const items = [
      pin("kept", "2026-01-04T00:00:00Z"),
      item("a", "2026-01-03T00:00:00Z"),
      item("b", "2026-01-02T00:00:00Z"),
    ];
    const splits = [{ id: 1, columns: [["a"], ["b"]], space: null }];
    expect(unitIds(sessionUnits(items, [], undefined, false, splits))).toEqual([
      ["a", "b"],
      ["kept"],
    ]);
  });
});

describe("split groups", () => {
  it("draws a group as its own run first, in grid order, with its members nowhere else", () => {
    const items = [
      pin("pinned-member", "2026-01-03T00:00:00Z"),
      item("newer", "2026-01-02T00:00:00Z", null, "/other"),
      item("older", "2026-01-01T00:00:00Z"),
      item("child", "2026-01-04T00:00:00Z", "older"),
    ];
    const splits = [{ id: 2, columns: [["older"], ["pinned-member"]], space: null }];

    // The pinned member sits in its group rather than under Pinned; the child
    // of a member stays under the project, since dragging a parent into the
    // grid did not open it there.
    expect(shape(sessionGroups(items, [], undefined, false, splits))).toEqual([
      ["Group 2", ["older", "pinned-member"]],
      ["/repo", ["child"]],
      ["/other", ["newer"]],
    ]);
    expect(ids(sortSessions(items, [], undefined, false, splits))).toEqual([
      "older",
      "pinned-member",
      "child",
      "newer",
    ]);
  });

  it("skips a member the list no longer holds and a group left with none", () => {
    const items = [item("a", "2026-01-01T00:00:00Z")];
    const splits = [
      { id: 1, columns: [["gone"], ["a"]], space: null },
      { id: 2, columns: [["x"], ["y"]], space: null },
    ];
    expect(shape(sessionGroups(items, [], undefined, false, splits))).toEqual([
      ["Group 1", ["a"]],
    ]);
  });
});

describe("placeDrafts", () => {
  const draft = (id: string, projectPath: string, created = "2026-10-01T00:00:00Z") =>
    ({ id, projectPath, created }) as unknown as Draft;
  const runs = (items: SessionIndexItem[], drafts: Draft[], projects: Project[]) =>
    placeDrafts(sessionGroups(items, projects), drafts, projects).map((g) =>
      g.kind === "drafts" ? `drafts ${g.projectPath}: ${g.drafts.map((d) => d.id)}` : label(g),
    );

  it("leads its project's runs, newest first", () => {
    expect(
      runs(
        [item("s1", "2026-09-01", null, "/a")],
        [draft("old", "/a", "2026-09-01"), draft("new", "/a", "2026-09-02")],
        [project("/a")],
      ),
    ).toEqual(["drafts /a: new,old", "/a"]);
  });

  it("gives a project with no sessions a run at its place in the project order", () => {
    expect(
      runs(
        [item("s1", "2026-09-01", null, "/a"), item("s2", "2026-09-01", null, "/c")],
        [draft("d", "/b"), draft("x", "/gone")],
        [project("/a"), project("/b"), project("/c")],
      ),
    ).toEqual(["/a", "drafts /b: d", "/c", "drafts /gone: x"]);
  });
});
