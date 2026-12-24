import { act } from "react";
import { expect, test, vi } from "vitest";

import { useAgentAccounts } from "@/hooks/useAgentAccounts";
import { renderHook } from "@/test/renderHook";

const { invoke } = vi.hoisted(() => ({
  invoke: vi.fn((cmd: string) =>
    cmd === "agent_accounts" ? Promise.resolve([]) : Promise.reject(cmd === "add_agent_account" ? "Bad key." : "Can't sign out."),
  ),
}));
vi.mock("@/lib/transport", () => ({ invoke }));

/// Every write reads the rows again, and that read landing took the reason off
/// the page before it could be read.
test("a refused key or sign-out keeps its error past the read after it", async () => {
  const hook = await renderHook(() => useAgentAccounts("", "local"), null);
  await act(async () => void (await hook.now().addAccount("codex", null, "key", "x")));
  expect(hook.now().error).toBe("Bad key.");
  await act(async () => hook.now().reread());
  expect(hook.now().error).toBe("Bad key.");

  await act(async () => hook.now().signOut("codex", null));
  expect(hook.now().error).toBe("Can't sign out.");
  await act(async () => hook.now().refresh());
  expect(hook.now().error).toBeNull();
  await hook.unmount();
});
