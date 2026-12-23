import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@/lib/transport", () => ({ invoke }));

import { FINISHING_UPDATE, invokeIssues, putOnIssues } from "@/lib/issueServer";
import { trackersOnIssues } from "@/lib/issueTracker";
import type { IntegrationsView } from "@/types/events";

/// What the server before tracker plugins answers `get_integrations` with, whole.
const before = {
  linear: null,
  github: { tracker: "github", userId: "octocat", userName: "Octo Cat", orgName: "github.com" },
} as unknown as IntegrationsView;

beforeEach(() => {
  invoke.mockReset();
});

describe("a server from before tracker plugins", () => {
  it("is named as an update under way, not as an unknown command", async () => {
    invoke.mockRejectedValueOnce("unknown command create_issue");
    await expect(invokeIssues("create_issue", {})).rejects.toBe(FINISHING_UPDATE);
  });

  it("has GitHub on the page once signed in, with nothing to switch on", async () => {
    invoke.mockRejectedValueOnce("unknown command set_issue_tracker");
    const view = await putOnIssues("github", before);
    expect(trackersOnIssues(view).map((t) => t.id)).toEqual(["github"]);
  });
});

it("passes a tracker's own failure through", async () => {
  invoke.mockRejectedValue({ kind: "offline" });
  await expect(invokeIssues("comment_issue", {})).rejects.toEqual({ kind: "offline" });
  await expect(putOnIssues("github", before)).rejects.toEqual({ kind: "offline" });
});
