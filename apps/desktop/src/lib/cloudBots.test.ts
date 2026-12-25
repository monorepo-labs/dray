import { beforeEach, describe, expect, it, vi } from "vitest";

let user: { id: string } | null = null;
let changed: ((event: { server: string }) => void) | null = null;
const PLAN = { plan: { name: "Cloud" } };
const cloudApi = vi.fn(async (_: unknown): Promise<unknown> => PLAN);

vi.mock("@/lib/transport", () => ({
  LOCAL: "local",
  invoke: async (cmd: string, args: unknown) => (cmd === "account_state" ? { user } : cloudApi(args)),
  listen: async (_: string, on: typeof changed) => {
    changed = on;
    return () => void (changed = null);
  },
}));
// Reads the store as a component would, with no DOM to render one in.
vi.mock("react", async (actual) => ({
  ...(await actual<typeof import("react")>()),
  useEffect: () => {},
  useSyncExternalStore: (_: unknown, read: () => unknown) => read(),
}));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: async () => {} }));

const { cloudCall } = await import("./cloudApi");
const { refreshCloudBots, useCloudBots, watchCloudBots } = await import("./cloudBots");

beforeEach(() => {
  user = null;
  cloudApi.mockClear();
});

describe("Cloud without an account", () => {
  it("asks the site nothing, on any call", async () => {
    await expect(cloudCall("GET", "bots")).rejects.toBe("signed_out");
    await expect(cloudCall("POST", "bots/checkout")).rejects.toBe("signed_out");
    expect(await refreshCloudBots()).toBeNull();
    expect(cloudApi).not.toHaveBeenCalled();
  });

  it("asks as soon as the reader signs in, and stops with the last reader", async () => {
    const stop = watchCloudBots();
    await vi.waitFor(() => expect(changed).not.toBeNull());
    expect(cloudApi).not.toHaveBeenCalled();

    user = { id: "u1" };
    changed!({ server: "vps" });
    changed!({ server: "local" });
    await vi.waitFor(() => expect(cloudApi).toHaveBeenCalledTimes(1));
    expect(cloudApi).toHaveBeenCalledWith({ method: "GET", path: "bots", body: null });

    stop();
    await vi.waitFor(() => expect(changed).toBeNull());
  });

  it("draws the newest read, not the last to land", async () => {
    user = { id: "u1" };
    let land = (_: unknown) => {};
    cloudApi.mockImplementationOnce(() => new Promise((r) => (land = r)));
    const first = refreshCloudBots();
    await vi.waitFor(() => expect(cloudApi).toHaveBeenCalledTimes(1));
    expect(await refreshCloudBots()).toEqual(PLAN);
    land({ plan: null });
    await first;
    expect(useCloudBots(false).bots).toEqual(PLAN);
  });
});
