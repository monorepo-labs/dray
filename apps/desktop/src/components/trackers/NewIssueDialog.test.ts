import { act } from "react";
import { expect, test, vi } from "vitest";

import NewIssueDialog from "@/components/trackers/NewIssueDialog";
import { find } from "@/test/find";
import { renderHook } from "@/test/renderHook";

const { createIssue } = vi.hoisted(() => ({ createIssue: vi.fn() }));

vi.mock("@/lib/transport", () => ({
  invoke: () => Promise.resolve({ teams: [{ id: "t", name: "Team" }], projects: [], labels: [], issueTypes: [] }),
}));
vi.mock("@/hooks/useIssues", () => ({
  createIssue,
  heldIssueUrl: () => null,
  asUnavailable: (e: unknown) => e,
  issueErrorText: (e: { detail: string }) => e.detail,
}));

type Field = { value: string; onChange: (e: unknown) => void };

const open = () =>
  renderHook(
    () =>
      NewIssueDialog({
        rows: [{ id: "linear", account: "Me" }] as never,
        tracker: "linear",
        place: "t",
        onClose: () => {},
        onCreated: () => {},
      }),
    undefined,
  );
const title = (tree: unknown) => find(tree, (p) => p["aria-label"] === "Title") as Field;
const press = (tree: unknown, text: string) =>
  act(async () => (find(tree, (p) => p.children === text) as { onClick: () => void }).onClick());
const submit = (tree: unknown) =>
  act(async () =>
    (find(tree, (p) => "onSubmit" in p) as { onSubmit: (e: unknown) => void }).onSubmit({ preventDefault() {} }),
  );
const type = (tree: unknown, value: string) =>
  act(async () => title(tree).onChange({ currentTarget: { value } }));

/// The page drops the form without closing it when its list answers signed out.
test("what was typed survives the page dropping the form", async () => {
  const first = await open();
  await type(first.now(), "Broken login");
  await first.unmount();

  const back = await open();
  expect(title(back.now()).value).toBe("Broken login");
  await press(back.now(), "Cancel");
  await back.unmount();

  const after = await open();
  expect(title(after.now()).value).toBe("");
  await after.unmount();
});

test("an issue being filed is not offered again, and comes back if it fails", async () => {
  let fail!: (e: unknown) => void;
  createIssue.mockReturnValueOnce(new Promise((_, no) => (fail = no)));
  const first = await open();
  await type(first.now(), "Broken login");
  await submit(first.now());
  expect(createIssue).toHaveBeenCalledTimes(1);
  await first.unmount();

  const during = await open();
  expect(title(during.now()).value).toBe("");
  await act(async () => fail({ kind: "other", detail: "No." }));
  // Cancelling the blank form is not cancelling the one that failed.
  await press(during.now(), "Cancel");
  await during.unmount();

  const back = await open();
  expect(title(back.now()).value).toBe("Broken login");
  await back.unmount();
});
