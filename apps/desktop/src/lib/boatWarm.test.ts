import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn(async (..._args: unknown[]) => null);
vi.mock("@/lib/transport", () => ({ invoke: (...args: unknown[]) => invoke(...args), LOCAL: "local" }));
vi.mock("@/lib/byoBoat", () => ({ sandboxIo: () => ({}), sandboxLabel: (p: string) => p }));
vi.mock("@/lib/serverUpdate", () => ({ SINCE: { boatWarm: "0.28.0" }, serverOlderThan: () => false }));

const { boatWarmHeld, dropBoatWarm, resetBoatWarm, takeBoatWarm, warmBoat } = await import("@/lib/boatWarm");
import type { PlaceIo } from "@/lib/cloud";

const target = { cwd: "/p", remote: "github.com/o/app", size: "large", key: "local", provider: "boat" as const };
const agent = { harness: "claude_code" as const, model: "haiku", effort: "low" as const, permissionMode: "auto" as const, fast: false };

function machines() {
  const out = {
    started: 0,
    dropped: [] as string[],
    release: () => {},
    start: (_slug: string) =>
      new Promise<string>((resolve) => {
        out.release = () => resolve(`m${++out.started}`);
      }),
    clone: async (server: string) => [{ path: `dray://${server}/root/dray/app`, remote: "github.com/o/app" }],
    drop: async (server: string) => void out.dropped.push(server),
  };
  return out;
}

const settle = () => new Promise((r) => setTimeout(r, 0));
const prewarms = () => invoke.mock.calls.filter(([cmd]) => cmd === "prewarm_session");

let io: ReturnType<typeof machines>;
beforeEach(() => {
  invoke.mockClear();
  io = machines();
  resetBoatWarm(io as unknown as PlaceIo);
});

describe("boatWarm", () => {
  it("starts one machine, warms the agent on it in place once cloned, and hands it to the send", async () => {
    warmBoat(target, agent);
    warmBoat(target, agent);
    io.release();
    await settle();
    expect(io.started).toBe(1);
    expect(prewarms()).toEqual([
      ["prewarm_session", { ...agent, cwd: "dray://m1/root/dray/app", worktree: true }, "m1"],
    ]);

    const steps: string[] = [];
    const placed = takeBoatWarm(target, (s) => steps.push(s));
    expect((await placed)?.server).toBe("m1");
    expect(boatWarmHeld()).toBeNull();
    expect(io.dropped).toEqual([]);
  });

  it("reports the step a send takes it at", async () => {
    warmBoat(target, agent);
    const steps: string[] = [];
    const placed = takeBoatWarm(target, (s) => steps.push(s));
    io.release();
    await placed;
    expect(steps).toEqual(["starting", "cloning"]);
  });

  it("hands nothing to a send for another size", () => {
    warmBoat(target, agent);
    expect(takeBoatWarm({ ...target, size: "xlarge" }, () => {})).toBeNull();
  });

  it("hands nothing to a send for another provider", () => {
    warmBoat(target, agent);
    expect(takeBoatWarm({ ...target, provider: "instabox" }, () => {})).toBeNull();
  });

  it("deletes a machine dropped while it starts, once it is up", async () => {
    warmBoat(target, agent);
    dropBoatWarm();
    expect(io.dropped).toEqual([]);
    io.release();
    await settle();
    expect(io.dropped).toEqual(["m1"]);
    expect(prewarms()).toEqual([]);
  });

  it("keeps a held machine from reading idle, and one a send took no longer", async () => {
    vi.useFakeTimers();
    try {
      const woken = () => invoke.mock.calls.filter(([cmd]) => cmd === "note_woken");
      warmBoat(target, agent);
      io.release();
      await vi.advanceTimersByTimeAsync(60_000);
      expect(woken()).toEqual([
        ["note_woken", { brief: false }, "m1"],
        ["note_woken", { brief: false }, "m1"],
      ]);
      void takeBoatWarm(target, () => {});
      await vi.advanceTimersByTimeAsync(60_000);
      expect(woken()).toHaveLength(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it("drops the machine for another target before starting the next", async () => {
    warmBoat(target, agent);
    io.release();
    await settle();
    warmBoat({ ...target, size: "xlarge" }, agent);
    expect(io.dropped).toEqual(["m1"]);
    expect(boatWarmHeld()?.size).toBe("xlarge");
  });
});
