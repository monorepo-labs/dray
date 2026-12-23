import { act } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import {
  commentIssue,
  forgetIssues,
  updateIssue,
  useIssues,
  useSessionIssues,
} from "@/hooks/useIssues";
import { useIssueSearch } from "@/hooks/useIssueSearch";
import { ISSUE_PAGE } from "@/lib/issuePages";
import { renderHook } from "@/test/renderHook";
import type { Issue, IssueDetail, IssuePriority, IssueQuery, IssueState } from "@/types/events";

type Call = {
  cmd: string;
  args: Record<string, unknown>;
  ok: (answer: unknown) => Promise<void>;
  fail: (error: unknown) => Promise<void>;
};

const { calls, invoke, pushNotice } = vi.hoisted(() => {
  const calls: Call[] = [];
  const invoke = (cmd: string, args: Record<string, unknown>) =>
    new Promise((resolve, reject) => {
      calls.push({
        cmd,
        args,
        ok: (answer) => act(async () => resolve(answer)),
        fail: (error) => act(async () => reject(error)),
      });
    });
  return { calls, invoke, pushNotice: vi.fn() };
});

vi.mock("@/lib/transport", () => ({ invoke, listen: () => Promise.resolve(() => {}) }));
vi.mock("@/hooks/useNotices", () => ({ pushNotice }));

const TODO: IssueState = { id: "todo", name: "Todo", color: "", kind: "unstarted", position: 0 } as IssueState;
const DOING: IssueState = { id: "doing", name: "Doing", color: "", kind: "started", position: 1 } as IssueState;
const DONE: IssueState = { id: "done", name: "Done", color: "", kind: "completed", position: 2 } as IssueState;

const issue = (n: number, state = TODO, priority: IssuePriority = "none") =>
  ({ id: `id-${n}`, identifier: `DRA-${n}`, title: `Issue ${n}`, tracker: "linear", state, priority, createdAt: "" }) as Issue;
const detail = (n: number, state = TODO, comments: unknown[] = []) =>
  ({ ...issue(n, state), description: "", comments }) as unknown as IssueDetail;
const page = (issues: Issue[], next: string | null = null) => ({ issues, next, missing: [] });

/// A page as long as one read asks for, so the hook stops there.
const full = (from: number) => page(Array.from({ length: ISSUE_PAGE }, (_, i) => issue(from + i)), "2");

const tick = (ms = 0) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));

/// The oldest call to `cmd` nobody has answered, waited for.
async function next(cmd: string, match: (args: Record<string, unknown>) => boolean = () => true): Promise<Call> {
  await tick(1);
  const at = calls.findIndex((c) => c.cmd === cmd && match(c.args));
  if (at < 0) throw new Error(`no ${cmd} is out: ${calls.map((c) => c.cmd).join(", ")}`);
  return calls.splice(at, 1)[0];
}
const list = (settled = false) =>
  next("list_issues_page", (a) => (a.query as IssueQuery).settled === settled && a.after === null);
const states = (rows: Issue[]) => rows.map((r) => `${r.identifier} ${r.state.name}`);

let open: { unmount: () => Promise<void> }[] = [];

async function issuesPage(tracker: IssueQuery["tracker"] = "linear") {
  const hook = await renderHook(
    (props: { active: boolean; tracker: IssueQuery["tracker"] }) => useIssues(props.active, props.tracker),
    { active: true, tracker },
  );
  open.push(hook);
  return hook;
}

beforeEach(() => {
  vi.useFakeTimers();
  pushNotice.mockClear();
});

afterEach(async () => {
  for (const hook of open) await hook.unmount();
  open = [];
  // Writes queue per issue, so one left unanswered would hold up the next test's.
  for (let call = calls.shift(); call; call = calls.shift()) await call.fail("over");
  forgetIssues();
  vi.useRealTimers();
});

test("a pick stays up while another issue's write settles", async () => {
  const hook = await issuesPage();
  await (await list()).ok(page([issue(1), issue(2)]));

  await act(async () => {
    void updateIssue(issue(1), { state: DOING });
    void updateIssue(issue(2), { state: DOING });
  });
  await (await next("update_issue", (a) => a.id === "id-1")).ok(detail(1, DOING));
  // The tracker has not been told about the second pick yet.
  await (await list()).ok(page([issue(1, DOING), issue(2)]));
  expect(states(hook.now().issues)).toEqual(["DRA-1 Doing", "DRA-2 Doing"]);

  await (await next("update_issue")).ok(detail(2, DOING));
  await (await list()).ok(page([issue(1, DOING), issue(2, DOING)]));
  expect(states(hook.now().issues)).toEqual(["DRA-1 Doing", "DRA-2 Doing"]);
});

test("a pick stays up over a refresh", async () => {
  const hook = await issuesPage();
  await (await list()).ok(page([issue(1)]));

  await act(async () => void updateIssue(issue(1), { state: DOING }));
  await act(async () => hook.now().refresh());
  await (await list()).ok(page([issue(1)]));
  expect(states(hook.now().issues)).toEqual(["DRA-1 Doing"]);
});

test("a failed status is said when a priority was picked after it", async () => {
  await issuesPage();
  await (await list()).ok(page([issue(1)]));

  await act(async () => {
    void updateIssue(issue(1), { state: DOING });
    void updateIssue(issue(1), { priority: "high" });
  });
  await (await next("update_issue")).fail({ kind: "other", detail: "No." });
  expect(pushNotice).toHaveBeenCalledTimes(1);
  await (await next("update_issue")).ok(detail(1));
});

test("a failed status says nothing once another was picked over it", async () => {
  const hook = await issuesPage();
  await (await list()).ok(page([issue(1)]));

  await act(async () => {
    void updateIssue(issue(1), { state: DONE });
    void updateIssue(issue(1), { state: DOING });
  });
  await (await next("update_issue")).fail({ kind: "other", detail: "No." });
  expect(pushNotice).not.toHaveBeenCalled();
  expect(states(hook.now().issues)).toEqual(["DRA-1 Doing"]);
  await (await next("update_issue")).ok(detail(1, DOING));
});

test("a failed pick goes back to what the tracker last said", async () => {
  const hook = await issuesPage();
  await (await list()).ok(page([issue(1)]));

  await act(async () => void updateIssue(issue(1), { state: DONE }));
  expect(hook.now().issues).toEqual([]);
  await (await next("update_issue")).fail({ kind: "offline", detail: "" });
  expect(states(hook.now().issues)).toEqual(["DRA-1 Todo"]);
  expect(pushNotice).toHaveBeenCalledTimes(1);
});

test("a landed pick stays up when the read behind it fails", async () => {
  const hook = await issuesPage();
  await (await list()).ok(page([issue(1)]));

  await act(async () => void updateIssue(issue(1), { state: DOING }));
  await (await next("update_issue")).ok(detail(1, DOING));
  await (await list()).fail({ kind: "offline", detail: "" });
  expect(states(hook.now().issues)).toEqual(["DRA-1 Doing"]);
});

test("Load more ends when the reader moves to a list already held", async () => {
  const hook = await issuesPage();
  await (await list()).ok(full(1));
  const mine = hook.now().query;
  await act(async () => hook.now().setQuery({ ...mine, scope: "all" } as IssueQuery));
  await (await list()).ok(full(201));

  await act(async () => hook.now().loadMore());
  expect(hook.now().loadingMore).toBe(true);
  await act(async () => hook.now().setQuery(mine));
  expect(hook.now().loadingMore).toBe(false);

  await (await next("list_issues_page")).ok(page([issue(401)]));
  expect(hook.now().issues.map((i) => i.identifier)).toEqual(full(1).issues.map((i) => i.identifier));
});

test("a page that failed is not said under another list", async () => {
  const hook = await issuesPage();
  await (await list()).ok(full(1));
  const mine = hook.now().query;
  await act(async () => hook.now().setQuery({ ...mine, scope: "all" } as IssueQuery));
  await (await list()).ok(full(201));

  await act(async () => hook.now().loadMore());
  await (await next("list_issues_page", (a) => a.after === "2")).fail({ kind: "other", detail: "No." });
  expect(hook.now().moreFailed).not.toBeNull();
  await act(async () => hook.now().setQuery(mine));
  expect(hook.now().moreFailed).toBeNull();
});

test("the spinner ends when a tracker with no Done group is picked mid-read", async () => {
  const hook = await issuesPage();
  await (await list()).ok(page([issue(1)]));
  await act(async () => hook.now().settled.request());
  await list(true);
  expect(hook.now().loading).toBe(true);

  await hook.rerender({ active: true, tracker: "github" });
  await (await list()).ok(page([]));
  expect(hook.now().loading).toBe(false);
});

test("a comment is read again when only a read from before it came back", async () => {
  const issues = [issue(1)] as never;
  const hook = await renderHook(() => useSessionIssues(issues, true), undefined);
  open.push(hook);
  const before = await next("get_issue");

  let posted!: Promise<void>;
  await act(async () => void (posted = commentIssue(issue(1), "Hello")));
  await (await next("comment_issue")).ok(null);
  await before.ok(detail(1));
  await (await next("get_issue")).fail({ kind: "offline", detail: "" });
  await act(() => posted);
  await (await next("get_issue")).ok(detail(1, TODO, ["Hello"]));
  expect(hook.now().details["DRA-1"].comments).toEqual(["Hello"]);
});

test("one issue's failure is not said under the next", async () => {
  const hook = await renderHook((n: number) => useSessionIssues([issue(n)] as never, true), 1 as number);
  open.push(hook);
  await (await next("get_issue")).fail({ kind: "other", detail: "No." });
  expect(hook.now().unavailable).not.toBeNull();
  await hook.rerender(2);
  expect(hook.now().unavailable).toBeNull();
});

test("a pick leaves another tracker's issue with the same id alone", async () => {
  const jira = { ...issue(1), tracker: "jira", identifier: "jira:WEB-1" } as Issue;
  const trello = { ...issue(1), tracker: "trello", identifier: "trello:1" } as Issue;
  const hook = await issuesPage("trello");
  await (await list()).ok(page([trello]));

  await act(async () => void updateIssue(jira, { state: DOING }));
  await act(async () => void updateIssue(trello, { priority: "high" }));
  expect(states(hook.now().issues)).toEqual(["trello:1 Todo"]);

  // Neither waits for the other.
  await (await next("update_issue", (a) => a.identifier === "trello:1")).ok({ ...detail(1), ...trello, priority: "high" });
  await (await next("update_issue")).ok({ ...detail(1, DOING), ...jira, state: DOING });
  expect(states(hook.now().issues)).toEqual(["trello:1 Todo"]);
});

test("a pick that lands after the filter changed stays on the rows still up", async () => {
  const hook = await issuesPage();
  await (await list()).ok(page([issue(1)]));

  await act(async () => void updateIssue(issue(1), { state: DOING }));
  await act(async () => hook.now().setQuery({ ...hook.now().query, scope: "created" }));
  await (await next("update_issue")).ok(detail(1, DOING));
  expect(states(hook.now().issues)).toEqual(["DRA-1 Doing"]);
});

/// The issue's pane, its first read answered.
async function pane() {
  const hook = await renderHook(() => useSessionIssues([issue(1)], true), null);
  open.push(hook);
  await (await next("get_issue")).ok(detail(1));
  return hook;
}

test("a status landing after a comment leaves the comment up", async () => {
  const hook = await pane();
  await act(async () => void updateIssue(issue(1), { state: DOING }));
  const write = await next("update_issue");
  await act(async () => void commentIssue(issue(1), "Looks right"));
  await (await next("comment_issue")).ok(null);
  await (await next("get_issue")).ok(detail(1, DOING, ["Looks right"]));
  await write.ok(detail(1, DOING));
  expect(hook.now().details["DRA-1"].comments).toEqual(["Looks right"]);
});

test("an issue changed from the list opens on what its write answered", async () => {
  await act(async () => void updateIssue(issue(1), { state: DOING }));
  await (await next("update_issue")).ok(detail(1, DOING, ["Seen"]));
  const hook = await renderHook(() => useSessionIssues([issue(1)], true), null);
  open.push(hook);
  expect(hook.now().details["DRA-1"].comments).toEqual(["Seen"]);
  expect(calls).toEqual([]);
});

test("a write that outlives its account leaves the next one's issue up", async () => {
  const hook = await pane();
  await act(async () => void updateIssue(issue(1), { state: DOING }));
  await act(async () => forgetIssues());
  await (await next("get_issue")).ok({ ...detail(1), id: "theirs", title: "The next account's" });
  await (await next("update_issue")).ok(detail(1, DOING));
  expect(hook.now().details["DRA-1"].title).toBe("The next account's");
});

test("# reads a list as deep as the page has it", async () => {
  const hook = await issuesPage();
  // What # asks for too.
  await act(async () => hook.now().setQuery({ ...hook.now().query, scope: "assigned", text: null }));
  await (await list()).ok(full(1));
  await act(async () => hook.now().loadMore());
  await (await next("list_issues_page")).ok(page([issue(500)]));
  expect(hook.now().issues).toHaveLength(ISSUE_PAGE + 1);

  await tick(61_000);
  open.push(await renderHook(() => useIssueSearch(""), null));
  await tick(1_000);
  await (await list()).ok(full(1));
  for (const more of calls.filter((c) => c.args.after === "2")) await more.ok(page([issue(500)]));

  // The page opened again, off what is held.
  const back = await issuesPage();
  expect(back.now().issues).toHaveLength(ISSUE_PAGE + 1);
});
