import { act } from "react";
import { expect, test, vi } from "vitest";

import { useRemoteAccess } from "@/hooks/useServerOrgs";
import { renderHook } from "@/test/renderHook";

const OFF = { on: false, tailscale: false, address: null, error: null, need: null, used: false };
vi.mock("@/lib/transport", () => ({
  invoke: (cmd: string) => (cmd === "get_remote_access" ? Promise.resolve(OFF) : Promise.reject("No room.")),
  listen: () => Promise.resolve(() => {}),
}));

/// The switch and the line that says why are apart, each reading for itself.
test("a refused Remote access change reaches the server's line, and no other server's", async () => {
  const hook = await renderHook(
    () => ({ chip: useRemoteAccess("a", true), line: useRemoteAccess("a", true)[0], other: useRemoteAccess("b", true)[0] }),
    null,
  );
  await act(async () => hook.now().chip[1](true));
  expect(hook.now().line).toMatchObject({ on: false, error: "No room." });
  expect(hook.now().other).toEqual(OFF);
  await hook.unmount();
});
