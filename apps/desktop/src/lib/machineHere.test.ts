import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ServerInfo } from "@/types/events";

const state = vi.hoisted(() => ({ rows: [] as unknown[], listeners: new Set<() => void>(), woken: [] as string[], refuse: 0 }));

vi.mock("@/lib/servers", async (real) => ({
  ...(await real<object>()),
  remoteServers: () => state.rows,
  subscribeServers: (listener: () => void) => {
    state.listeners.add(listener);
    return () => state.listeners.delete(listener);
  },
}));
vi.mock("@/lib/boat", async (real) => ({
  ...(await real<object>()),
  resumeBoat: async (id: string) => {
    state.woken.push(id);
    if (state.refuse-- > 0) throw new Error("no such server");
  },
}));

const { machineHere } = await import("./byoBoat");

const row = (patch: Partial<ServerInfo>) => ({ id: "m", status: "connecting", boat: null, via: null, viaMachine: null, ...patch });
const say = (...rows: object[]) => {
  state.rows = rows;
  for (const listener of [...state.listeners]) listener();
};

describe("machineHere", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    state.rows = [];
    state.woken = [];
    state.refuse = 0;
  });
  afterEach(() => {
    expect(state.listeners.size).toBe(0);
    vi.useRealTimers();
  });

  it("takes the connection that comes up by itself, waking nothing", async () => {
    const here = machineHere("local", "m");
    say(row({}));
    say(row({ status: "connected" }));
    await expect(here).resolves.toBe("m");
    expect(state.woken).toEqual([]);
  });

  it("wakes one that reads asleep or refused the dial, at once", async () => {
    const boat = { phase: "stopped", stopsAt: null, warning: false, note: null } as const;
    for (const patch of [{ boat }, { status: "disconnected" as const, error: "refused" }]) {
      state.woken = [];
      say(row(patch));
      await expect(machineHere("local", "m")).resolves.toBe("m");
      expect(state.woken).toEqual(["m"]);
    }
  });

  it("wakes one whose dial never answers", async () => {
    say(row({}));
    const here = machineHere("local", "m");
    await vi.advanceTimersByTimeAsync(4_900);
    expect(state.woken).toEqual([]);
    await vi.advanceTimersByTimeAsync(200);
    await expect(here).resolves.toBe("m");
    expect(state.woken).toEqual(["m"]);
  });

  it("waits out a row the app has yet to read", async () => {
    state.refuse = 2;
    const here = machineHere("local", "m");
    await vi.advanceTimersByTimeAsync(7_000);
    await expect(here).resolves.toBe("m");
    expect(state.woken).toHaveLength(3);
  });

  it("finds a remote server's machine under the id it has here", async () => {
    const here = machineHere("vps", "m");
    say(row({ id: "relayed", via: "vps", viaMachine: "m", status: "connected" }));
    await expect(here).resolves.toBe("relayed");
    const never = expect(machineHere("vps", "other")).rejects.toThrow("never answered");
    await vi.advanceTimersByTimeAsync(90_000);
    await never;
  });
});
