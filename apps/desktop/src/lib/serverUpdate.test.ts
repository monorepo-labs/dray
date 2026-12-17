import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => p,
  invoke: async (cmd: string, args: { server: string; cmd: string }) => {
    if (cmd !== "server_invoke") return null;
    if (args.cmd === "boat_connect") throw "unknown command boat_connect";
    throw "Boat refused the key";
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
vi.mock("@/lib/servers", () => ({
  remoteServers: () => [],
  serverName: (id: string) => (id === "vps" ? "VPS" : id),
}));

const { invokeNewer, olderThan, ServerTooOld, SINCE } = await import("./serverUpdate");

describe("olderThan", () => {
  it("holds a server to the release a feature shipped in", () => {
    expect(olderThan({ id: "vps", release: "0.22.1" }, SINCE.boat)).toBe(true);
    expect(olderThan({ id: "vps", release: "0.24.0" }, SINCE.boat)).toBe(false);
    expect(olderThan({ id: "vps", release: "0.25.0-beta.1" }, SINCE.boat)).toBe(false);
    expect(olderThan({ id: "vps", release: "0.24.0-beta.2" }, SINCE.boat)).toBe(true);
  });

  it("refuses providers to cli-v0.29.0, which shipped without them", () => {
    expect(olderThan({ id: "vps", release: "0.29.0" }, SINCE.sandboxes)).toBe(true);
    expect(olderThan({ id: "vps", release: "0.30.0" }, SINCE.sandboxes)).toBe(false);
  });

  it("never asks a server that has said no release", () => {
    expect(olderThan({ id: "vps", release: null }, SINCE.boat)).toBe(false);
    expect(olderThan({ id: "local", release: "0.1.0" }, SINCE.boat)).toBe(false);
    expect(olderThan(undefined, SINCE.boat)).toBe(false);
  });
});

describe("invokeNewer", () => {
  it("reads unknown command as the server needing an update", async () => {
    const e = await invokeNewer("boat_connect", { key: "k" }, "vps").catch((e) => e);
    expect(e).toBeInstanceOf(ServerTooOld);
    expect(String(e)).toBe("VPS needs an update");
  });

  it("passes any other failure through", async () => {
    const e = await invokeNewer("boat_account", {}, "vps").catch((e) => e);
    expect(String(e)).toContain("Boat refused the key");
  });
});
