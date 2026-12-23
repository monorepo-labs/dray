import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@/lib/transport", () => ({ invoke }));

import { groupIssues } from "@/lib/issue";
import { joinPages, readIssues, readMore } from "@/lib/issuePages";
import type { Issue, IssuePriority, IssueQuery, IssueStateKind } from "@/types/events";

const query = (tracker: string, settled = false): IssueQuery => ({
  tracker,
  text: null,
  scope: "all",
  teamId: null,
  projectId: null,
  label: null,
  issueType: null,
  settled,
});

const issue = (n: number, more: { kind?: IssueStateKind; priority?: IssuePriority; day?: number } = {}): Issue =>
  ({
    identifier: `T-${n}`,
    id: `${n}`,
    priority: more.priority ?? "none",
    createdAt: `2026-01-${String(more.day ?? 1).padStart(2, "0")}T00:00:00Z`,
    state: { id: "s", name: "s", kind: more.kind ?? "unstarted", color: "#fff" },
  }) as Issue;

const names = (issues: Issue[]) => issues.map((i) => i.identifier);

describe("joinPages", () => {
  it("lands a later row in its own status group", () => {
    const rows = joinPages(
      [issue(1, { kind: "started" }), issue(2)],
      [issue(3, { kind: "started" }), issue(4, { kind: "backlog" }), issue(5)],
      query("jira"),
    );
    expect(groupIssues(rows).map((g) => [g.key, names(g.issues)])).toEqual([
      ["started", ["T-1", "T-3"]],
      ["unstarted", ["T-2", "T-5"]],
      ["backlog", ["T-4"]],
    ]);
  });

  it("keeps one row for an issue two pages both hold", () => {
    expect(names(joinPages([issue(1), issue(2)], [issue(2), issue(3)], query("github")))).toEqual(["T-1", "T-2", "T-3"]);
  });

  it("orders Linear's open rows by priority across pages, its finished ones as they came", () => {
    const held = [issue(1, { priority: "high" }), issue(2, { priority: "low" })];
    const more = [issue(3, { priority: "urgent" }), issue(4, { priority: "low" })];
    expect(names(joinPages(held, more, query("linear")))).toEqual(["T-3", "T-1", "T-2", "T-4"]);
    expect(names(joinPages(held, more, query("linear", true)))).toEqual(["T-1", "T-2", "T-3", "T-4"]);
  });

  it("puts several GitLab hosts' pages back newest first", () => {
    const rows = joinPages([issue(1, { day: 9 }), issue(2, { day: 2 })], [issue(3, { day: 5 })], query("gitlab"));
    expect(names(rows)).toEqual(["T-1", "T-3", "T-2"]);
  });
});

describe("reading pages", () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it("reads as deep as the list already was, handing each cursor back", async () => {
    invoke.mockImplementation(async (_command: string, { after }: { after: string | null }) => {
      const at = Number(after ?? 0);
      return { issues: Array.from({ length: 100 }, (_, i) => issue(at + i)), next: at < 400 ? String(at + 100) : null, missing: [] };
    });
    const page = await readIssues(query("github"), 250);
    expect(page.issues).toHaveLength(300);
    expect(invoke.mock.calls.map(([, args]) => args.after)).toEqual([null, "100", "200"]);

    const more = await readMore(query("github"), page);
    expect([more.issues.length, more.next]).toEqual([400, "400"]);
  });

  it("falls back to the plain list on a server from before pages", async () => {
    invoke.mockRejectedValueOnce("unknown command: list_issues_page").mockResolvedValueOnce([issue(1)]);
    expect(await readIssues(query("github"))).toEqual({ issues: [issue(1)], next: null, missing: [] });
  });

  it("passes a tracker's own failure through", async () => {
    invoke.mockRejectedValue({ kind: "not_connected" });
    await expect(readIssues(query("github"))).rejects.toEqual({ kind: "not_connected" });
    expect(invoke).toHaveBeenCalledTimes(1);
  });
});
