import { act } from "react";
import { expect, test, vi } from "vitest";

import CommentBox from "@/components/trackers/CommentBox";
import { find } from "@/test/find";
import { renderHook } from "@/test/renderHook";

const { commentIssue } = vi.hoisted(() => ({ commentIssue: vi.fn() }));

vi.mock("@/hooks/useIssues", () => ({
  commentIssue,
  asUnavailable: (e: unknown) => e,
  issueErrorText: (e: { detail: string }) => e.detail,
}));

type Box = { value: string; disabled: boolean; onChange: (e: unknown) => void };
type Post = { onClick: () => void };

const open = (id: string, tracker = "jira") =>
  renderHook(() => CommentBox({ issue: { tracker, identifier: `${tracker}:${id}`, id }, tracker }), undefined);
const box = (tree: unknown) => find(tree, (p) => p["aria-label"] === "Comment") as Box;
const button = (tree: unknown) => find(tree, (p) => p.size === "sm") as Post | null;

/// Writes "Hello" on `id`, posts it, and goes to another issue before it lands.
async function postAndLeave(id: string) {
  let answer!: { ok: () => void; fail: (e: unknown) => void };
  commentIssue.mockReturnValueOnce(new Promise<void>((ok, fail) => (answer = { ok, fail })));
  const first = await open(id);
  await act(async () => box(first.now()).onChange({ currentTarget: { value: "Hello" } }));
  await act(async () => button(first.now())!.onClick());
  await first.unmount();
  return answer;
}

test("a comment still being posted can't be posted again by leaving and coming back", async () => {
  const answer = await postAndLeave("A-1");
  const back = await open("A-1");
  expect(box(back.now()).disabled).toBe(true);

  await act(async () => answer.ok());
  expect(box(back.now())).toMatchObject({ value: "", disabled: false });
  await back.unmount();
});

test("a comment that failed while the reader was away keeps its text and says why", async () => {
  const answer = await postAndLeave("A-2");
  await act(async () => answer.fail({ kind: "other", detail: "No." }));
  const back = await open("A-2");
  expect(box(back.now())).toMatchObject({ value: "Hello", disabled: false });
  expect(find(back.now(), (p) => p.children === "No.")).not.toBeNull();
  await back.unmount();
});

test("another tracker's issue with the same id has its own box", async () => {
  const answer = await postAndLeave("1");
  const other = await open("1", "trello");
  expect(box(other.now())).toMatchObject({ value: "", disabled: false });
  await act(async () => answer.ok());
  await other.unmount();
});
