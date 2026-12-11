import { describe, expect, it } from "vitest";

import { FIRE_TRAVEL, GESTURE_GAP_MS, swipeTracker } from "@/lib/swipeReply";

type Wheel = [dx: number, dy: number];

/// A gesture as a Mac trackpad sends it: fingers, then momentum decaying, one
/// wheel per 16ms frame.
function trackpad(fingers: Wheel[], momentum: Wheel | null = null, frames = 30): Wheel[] {
  const out = [...fingers];
  if (momentum) {
    for (let i = 1; i <= frames; i++) {
      const k = 0.88 ** i;
      out.push([momentum[0] * k, momentum[1] * k]);
    }
  }
  return out;
}

function run(gestures: { at: number; wheels: Wheel[]; owner?: string | null }[]) {
  const log: string[] = [];
  const t = swipeTracker<string>({
    move: (o, travel) => log.push(`move ${o} ${Math.round(travel)}`),
    fire: (o) => log.push(`fire ${o}`),
    settle: (o) => log.push(`settle ${o}`),
  });
  for (const g of gestures) {
    g.wheels.forEach(([dx, dy], i) => t.wheel(g.at + i * 16, dx, dy, () => (g.owner === undefined ? "a" : g.owner)));
  }
  t.end();
  return { log, fired: log.filter((l) => l.startsWith("fire")) };
}

const swipe = (n: number, dx: number, dy = 0): Wheel[] => Array.from({ length: n }, () => [dx, dy]);

describe("swipeTracker", () => {
  it("fires once on a deliberate swipe right, then springs back", () => {
    const { log, fired } = run([{ at: 0, wheels: trackpad(swipe(12, 9), [9, 0]) }]);
    expect(fired).toEqual(["fire a"]);
    // Momentum after the fire moves nothing.
    expect(log.slice(log.indexOf("fire a"))).toEqual(["fire a", "settle a"]);
  });

  it("slides and springs back on a swipe short of the threshold", () => {
    const { log, fired } = run([{ at: 0, wheels: swipe(4, 8) }]);
    expect(fired).toEqual([]);
    expect(log.at(-2)).toBe("move a 32");
    expect(log.at(-1)).toBe("settle a");
  });

  it("ignores a vertical scroll, momentum and all", () => {
    expect(run([{ at: 0, wheels: trackpad(swipe(20, 0, 14), [0, 30], 60) }]).log).toEqual([]);
  });

  it("ignores a scroll drifting sideways", () => {
    // 1 across for every 3 down, plenty in total to fire if it were read as across.
    expect(run([{ at: 0, wheels: trackpad(swipe(40, 4, 12), [6, 18], 60) }]).log).toEqual([]);
  });

  it("refuses a diagonal that is not twice as far across as down", () => {
    expect(run([{ at: 0, wheels: swipe(30, 8, 5) }]).fired).toEqual([]);
  });

  it("drops a swipe that turns into a scroll partway", () => {
    const { log, fired } = run([{ at: 0, wheels: [...swipe(3, 8), ...swipe(10, 1, 12)] }]);
    expect(fired).toEqual([]);
    expect(log.at(-1)).toBe("settle a");
  });

  it("never fires on a swipe left", () => {
    expect(run([{ at: 0, wheels: trackpad(swipe(20, -10), [-10, 0]) }]).log).toEqual([]);
  });

  it("ignores a gesture starting where nothing takes a reply", () => {
    expect(run([{ at: 0, wheels: swipe(20, 10), owner: null }]).log).toEqual([]);
  });

  it("keeps the owner it started on, whatever passes under the pointer", () => {
    const log: string[] = [];
    const t = swipeTracker<string>({
      move: () => {},
      fire: (o) => log.push(o),
      settle: () => {},
    });
    let under = "a";
    for (let i = 0; i < 12; i++) {
      t.wheel(i * 16, 9, 0, () => under);
      under = "b";
    }
    expect(log).toEqual(["a"]);
  });

  it("takes a second swipe after a pause as a gesture of its own", () => {
    const first = swipe(12, 9);
    const { fired } = run([
      { at: 0, wheels: first },
      { at: first.length * 16 + GESTURE_GAP_MS + 1, wheels: swipe(12, 9) },
    ]);
    expect(fired).toEqual(["fire a", "fire a"]);
  });

  it("reads a vertical scroll's tail drifting sideways as part of that scroll", () => {
    const scroll = trackpad(swipe(10, 0, 14), [0, 20], 20);
    const { log } = run([{ at: 0, wheels: [...scroll, ...swipe(20, 9)] }]);
    expect(log).toEqual([]);
  });

  it("fires at the threshold, not before", () => {
    const { log } = run([{ at: 0, wheels: swipe(FIRE_TRAVEL / 10 + 1, 10) }]);
    const at = log.indexOf("fire a");
    expect(log[at - 1]).toBe(`move a ${FIRE_TRAVEL}`);
    expect(log.slice(0, at - 1).every((l) => Number(l.split(" ")[2]) < FIRE_TRAVEL)).toBe(true);
  });
});
