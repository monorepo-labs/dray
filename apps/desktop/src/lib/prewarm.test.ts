import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn(async (..._args: unknown[]) => null);
vi.mock("@/lib/transport", () => ({
  invoke: (...args: unknown[]) => invoke(...args),
}));

const boatCalls: string[] = [];
vi.mock("@/lib/boatWarm", () => ({
  warmBoat: (target: { size: string | null }, agent: { model: string }) =>
    boatCalls.push(`warm ${target.size} ${agent.model}`),
  dropBoatWarm: () => boatCalls.push("drop"),
  takeBoatWarm: () => {
    boatCalls.push("take");
    return Promise.resolve(null);
  },
  sameTarget: (a: { size: string } | null | undefined, b: { size: string } | null | undefined) =>
    !!a && !!b && a.size === b.size,
}));

const {
  BOAT_COOL_AFTER_MS,
  COOL_AFTER_MS,
  REFRESH_MS,
  prewarmDictating,
  prewarmTyped,
  resetPrewarm,
  setPrewarmPicks,
  takeWarmBoat,
} = await import("@/lib/prewarm");

const picks = {
  harness: "claude_code" as const,
  model: "haiku",
  effort: "low" as const,
  permissionMode: "auto" as const,
  fast: false,
  cwd: "/p",
};
const calls = () => invoke.mock.calls.map(([cmd]) => cmd);

beforeEach(() => {
  vi.useFakeTimers();
  invoke.mockClear();
  boatCalls.length = 0;
  resetPrewarm();
});
afterEach(() => vi.useRealTimers());

describe("prewarm", () => {
  it("waits for the reader to type, then drops a minute after the last keystroke", () => {
    setPrewarmPicks(picks);
    expect(calls()).toEqual([]);

    prewarmTyped();
    prewarmTyped();
    expect(calls()).toEqual(["prewarm_session"]);

    vi.advanceTimersByTime(COOL_AFTER_MS - 1);
    prewarmTyped();
    vi.advanceTimersByTime(COOL_AFTER_MS - 1);
    expect(calls()).toEqual(["prewarm_session", "prewarm_session"]);

    vi.advanceTimersByTime(1);
    expect(calls()).toEqual(["prewarm_session", "prewarm_session", "drop_prewarm"]);
    expect(invoke).toHaveBeenLastCalledWith("drop_prewarm", { cwd: "/p" });
  });

  it("warms again on the next keystroke after a drop", () => {
    setPrewarmPicks(picks);
    prewarmTyped();
    vi.advanceTimersByTime(COOL_AFTER_MS);
    prewarmTyped();
    expect(calls()).toEqual(["prewarm_session", "drop_prewarm", "prewarm_session"]);
  });

  it("holds through dictation and starts the minute once it ends", () => {
    setPrewarmPicks(picks);
    prewarmDictating(true);
    vi.advanceTimersByTime(5 * REFRESH_MS);
    expect(calls().filter((c) => c === "drop_prewarm")).toEqual([]);
    expect(calls().filter((c) => c === "prewarm_session").length).toBe(6);

    prewarmDictating(false);
    vi.advanceTimersByTime(COOL_AFTER_MS);
    expect(calls().at(-1)).toBe("drop_prewarm");
  });

  it("never warms from a pick change, but moves a warm agent onto it", () => {
    setPrewarmPicks(picks);
    setPrewarmPicks({ ...picks, model: "opus" });
    expect(calls()).toEqual([]);

    prewarmTyped();
    setPrewarmPicks({ ...picks, model: "sonnet" });
    expect(invoke).toHaveBeenLastCalledWith("prewarm_session", { ...picks, model: "sonnet" });
  });

  describe("into a worktree", () => {
    const tree = { ...picks, worktree: true };

    it("asks for the fetch while the reader types, and has nothing to drop", () => {
      setPrewarmPicks(tree);
      expect(calls()).toEqual([]);
      prewarmTyped();
      expect(invoke).toHaveBeenLastCalledWith("prewarm_session", tree);
      vi.advanceTimersByTime(COOL_AFTER_MS);
      expect(calls()).toEqual(["prewarm_session"]);
    });

    it("drops the agent held for a thread once a worktree is picked, and fetches", () => {
      setPrewarmPicks(picks);
      prewarmTyped();
      setPrewarmPicks(tree);
      expect(calls()).toEqual(["prewarm_session", "drop_prewarm", "prewarm_session"]);
      expect(invoke).toHaveBeenLastCalledWith("prewarm_session", tree);
    });
  });

  describe("on Boat", () => {
    const boat = { cwd: "/p", remote: "github.com/o/r", size: "large", key: "local", provider: "boat" as const };
    const onBoat = { ...picks, boat };

    it("warms a machine, never an agent here, and drops it two minutes after the last keystroke", () => {
      setPrewarmPicks(onBoat);
      expect(boatCalls).toEqual([]);
      prewarmTyped();
      expect(boatCalls).toEqual(["warm large haiku"]);
      expect(calls()).toEqual([]);

      vi.advanceTimersByTime(BOAT_COOL_AFTER_MS - 1);
      expect(boatCalls.at(-1)).not.toBe("drop");
      vi.advanceTimersByTime(1);
      expect(boatCalls.at(-1)).toBe("drop");
      expect(calls()).toEqual([]);
    });

    it("starts at once when Boat is picked after typing, and drops the agent here", () => {
      setPrewarmPicks(null);
      prewarmTyped();
      setPrewarmPicks(onBoat);
      expect(boatCalls).toEqual(["warm large haiku"]);

      resetPrewarm();
      boatCalls.length = 0;
      setPrewarmPicks(picks);
      prewarmTyped();
      setPrewarmPicks(onBoat);
      expect(calls()).toEqual(["prewarm_session", "drop_prewarm"]);
      expect(boatCalls).toEqual(["warm large haiku"]);
    });

    it("holds a machine picked after typing here for two minutes from the keystroke, not the agent's one", () => {
      setPrewarmPicks(picks);
      prewarmTyped();
      vi.advanceTimersByTime(50_000);
      setPrewarmPicks(onBoat);
      vi.advanceTimersByTime(COOL_AFTER_MS);
      expect(boatCalls).toEqual(["warm large haiku"]);
      vi.advanceTimersByTime(BOAT_COOL_AFTER_MS - 50_000 - COOL_AFTER_MS);
      expect(boatCalls).toEqual(["warm large haiku", "drop"]);
    });

    it("waits for typing when Boat was picked long after the last keystroke", () => {
      setPrewarmPicks(null);
      prewarmTyped();
      vi.advanceTimersByTime(BOAT_COOL_AFTER_MS);
      setPrewarmPicks(onBoat);
      expect(boatCalls).toEqual([]);
    });

    it("drops the machine for another size or machine, and moves its agent onto new picks", () => {
      setPrewarmPicks(onBoat);
      prewarmTyped();
      setPrewarmPicks({ ...onBoat, model: "sonnet" });
      expect(boatCalls).toEqual(["warm large haiku", "warm large sonnet"]);

      setPrewarmPicks({ ...onBoat, boat: { ...boat, size: "xlarge" } });
      expect(boatCalls.slice(2)).toEqual(["drop", "warm xlarge haiku"]);

      setPrewarmPicks(picks);
      expect(boatCalls.at(-1)).toBe("drop");
    });

    it("moves to another project picked after typing, with no keystroke after", () => {
      setPrewarmPicks(onBoat);
      prewarmTyped();
      setPrewarmPicks({ ...onBoat, cwd: "/q", boat: { ...boat, cwd: "/q", size: "small" } });
      expect(boatCalls).toEqual(["warm large haiku", "drop", "warm small haiku"]);

      // Still dropped two minutes after the last keystroke, not after the switch.
      vi.advanceTimersByTime(BOAT_COOL_AFTER_MS);
      expect(boatCalls.at(-1)).toBe("drop");
    });

    it("leaves a machine the send took alone", async () => {
      setPrewarmPicks(onBoat);
      prewarmTyped();
      takeWarmBoat(boat, () => {});
      vi.advanceTimersByTime(BOAT_COOL_AFTER_MS * 2);
      expect(boatCalls).toEqual(["warm large haiku", "take"]);
    });
  });

  it("does nothing outside the New task composer", () => {
    setPrewarmPicks(null);
    prewarmTyped();
    prewarmDictating(true);
    vi.advanceTimersByTime(COOL_AFTER_MS * 2);
    expect(calls()).toEqual([]);
  });
});
