import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("react", async (real) => ({
  ...(await real<typeof import("react")>()),
  useSyncExternalStore: (_: unknown, read: () => unknown) => read(),
}));
vi.mock("@/lib/transport", () => ({
  LOCAL: "local",
  invoke: () => new Promise(() => {}),
  listen: () => Promise.resolve(() => undefined),
  serverOfSession: () => "local",
}));

const { activateBlankTab, closeBlankTab, leaveBlankTab, openInBrowser, setPendingTab, setUrlDraft, useBlankTabs, useUrlDraft } =
  await import("@/lib/browser");

let row = "";
let rows = 0;
let blank = 0;
beforeEach(() => {
  row = `row${rows++}`;
  setPendingTab(row, true);
  blank = useBlankTabs(row).active!;
});

describe("leaving a blank tab for a page", () => {
  it("closes one nothing was typed in", () => {
    leaveBlankTab(row);
    expect(useBlankTabs(row)).toEqual({ ids: [], active: null });
  });

  it("keeps an address half typed", () => {
    const key = `${row}:blank:${blank}`;
    setUrlDraft(key, "exam");
    leaveBlankTab(row);
    expect(useBlankTabs(row)).toEqual({ ids: [blank], active: null });
    expect(useUrlDraft(key)).toBe("exam");
    activateBlankTab(row, blank);
    closeBlankTab(row, blank, false);
    expect(useUrlDraft(key)).toBeNull();
  });

  it("keeps one whose page is on its way", () => {
    void openInBrowser(row, "https://example.com", true, blank);
    leaveBlankTab(row);
    expect(useBlankTabs(row).ids).toEqual([blank]);
  });
});
