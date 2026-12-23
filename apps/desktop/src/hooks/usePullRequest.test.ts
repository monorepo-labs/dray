import { describe, expect, it } from "vitest";

import { drawsDifferently, prTabVisible } from "./usePullRequest";
import type { PullRequest } from "@/types/events";

const pr = { number: 1, state: "OPEN" } as PullRequest;

describe("prTabVisible", () => {
  it("keeps the tab where the reader can set up their way out of it", () => {
    // The pane is the cure in both states, and the only place the app says
    // `gh` is what pull requests run on.
    expect(prTabVisible([], { kind: "no_cli" })).toBe(true);
    expect(prTabVisible([], { kind: "not_authenticated" })).toBe(true);
  });

  it("hides it for everything else with nothing to show", () => {
    // Including a missing `gh` in a directory with no GitHub remote, which the
    // backend answers as `no_remote` rather than `no_cli` precisely so this
    // reads false.
    expect(prTabVisible([], { kind: "no_remote" })).toBe(false);
    expect(prTabVisible([], { kind: "other", detail: "boom" })).toBe(false);
    expect(prTabVisible([], null)).toBe(false);
  });

  it("follows the rows once there are any, failed refresh or not", () => {
    // A refresh that failed must not take the tab away from pull requests the
    // reader is looking at — the panel draws that sentence under the header.
    expect(prTabVisible([pr], null)).toBe(true);
    expect(prTabVisible([pr], { kind: "other", detail: "boom" })).toBe(true);
  });
});

describe("drawsDifferently", () => {
  const none = { prs: [], error: null, loading: true, acting: null };

  it("says nothing for a branch with no pull request answering so", () => {
    expect(drawsDifferently(none, { ...none, prs: [], loading: false }, false)).toBe(false);
    expect(drawsDifferently(none, { ...none, error: { kind: "no_remote" }, loading: false }, false)).toBe(false);
  });

  it("draws a read starting or ending only where it shows", () => {
    expect(drawsDifferently(none, { ...none, loading: false }, true)).toBe(true);
  });

  it("draws rows, a failure beside them, a missing gh and a pressed button", () => {
    const some = { ...none, prs: [pr] };
    expect(drawsDifferently(none, some, false)).toBe(true);
    expect(drawsDifferently(some, none, false)).toBe(true);
    expect(drawsDifferently(some, { ...some, error: { kind: "other", detail: "boom" } }, false)).toBe(true);
    expect(drawsDifferently(none, { ...none, error: { kind: "no_cli" } }, false)).toBe(true);
    expect(drawsDifferently(some, { ...some, acting: { number: 1, kind: "ready" } }, false)).toBe(true);
  });
});
