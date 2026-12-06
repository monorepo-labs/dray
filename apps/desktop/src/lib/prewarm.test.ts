import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn(async (..._args: unknown[]) => null);
vi.mock("@/lib/transport", () => ({
  invoke: (...args: unknown[]) => invoke(...args),
}));

const { COOL_AFTER_MS, REFRESH_MS, prewarmDictating, prewarmTyped, resetPrewarm, setPrewarmPicks } = await import(
  "@/lib/prewarm"
);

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

  it("does nothing outside the New task composer", () => {
    setPrewarmPicks(null);
    prewarmTyped();
    prewarmDictating(true);
    vi.advanceTimersByTime(COOL_AFTER_MS * 2);
    expect(calls()).toEqual([]);
  });
});
