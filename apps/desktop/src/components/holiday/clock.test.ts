import { afterEach, beforeEach, expect, it, vi } from "vitest";

vi.mock("@/lib/transport", () => ({ listen: () => Promise.resolve(() => {}) }));

const page = Object.assign(new EventTarget(), { hidden: false });
let see: (on: boolean) => void = () => {};

beforeEach(() => {
  vi.useFakeTimers();
  page.hidden = false;
  vi.stubGlobal("window", globalThis);
  vi.stubGlobal("document", page);
  vi.stubGlobal("requestAnimationFrame", (f: (now: number) => void) => setTimeout(() => f(performance.now()), 16));
  vi.stubGlobal("cancelAnimationFrame", clearTimeout);
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      constructor(heard: (entries: { isIntersecting: boolean }[]) => void) {
        see = (on) => heard([{ isIntersecting: on }]);
      }
      observe() {}
      disconnect() {
        see = () => {};
      }
    },
  );
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const hide = (hidden: boolean) => {
  page.hidden = hidden;
  page.dispatchEvent(new Event("visibilitychange"));
};

it("schedules nothing while its page is out of sight, the window hidden, or it is stopped", async () => {
  const { whileSeen } = await import("./clock");
  const tick = vi.fn(() => true);
  const clock = whileSeen({} as Element, () => 20, tick);
  expect(vi.getTimerCount()).toBe(0);

  see(true);
  vi.advanceTimersByTime(1000);
  expect(tick.mock.calls.length).toBeGreaterThan(15);

  for (const leave of [() => see(false), () => hide(true), () => clock.stop()]) {
    leave();
    expect(vi.getTimerCount()).toBe(0);
    const ran = tick.mock.calls.length;
    vi.advanceTimersByTime(5000);
    expect(tick.mock.calls.length).toBe(ran);
    see(true);
    hide(false);
  }
});

it("sleeps once there is nothing left to draw, until it is woken", async () => {
  const { whileSeen } = await import("./clock");
  let left = 3;
  const tick = vi.fn((_dt: number, _back: boolean) => --left > 0);
  const clock = whileSeen({} as Element, () => 20, tick);
  see(true);
  vi.advanceTimersByTime(5000);
  expect(tick).toHaveBeenCalledTimes(3);
  expect(clock.running()).toBe(false);
  expect(vi.getTimerCount()).toBe(0);

  left = 2;
  clock.wake();
  vi.advanceTimersByTime(5000);
  expect(tick).toHaveBeenCalledTimes(5);
  expect(tick.mock.calls.map(([, back]) => back)).toEqual([true, false, false, true, false]);
});

it("does a job once, however often its page comes back", async () => {
  const { untilDone } = await import("./clock");
  let left = 3;
  const work = vi.fn(() => --left === 0);
  untilDone({} as Element, work);
  see(true);
  vi.advanceTimersByTime(1000);
  see(false);
  see(true);
  hide(true);
  hide(false);
  vi.advanceTimersByTime(1000);
  expect(work).toHaveBeenCalledTimes(3);
  expect(vi.getTimerCount()).toBe(0);
});
