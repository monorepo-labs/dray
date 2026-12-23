import { expect, test } from "vitest";

import atlas from "./atlas.json";
import { type Atlas, OPENING, World } from "./world";

const [W, H] = [1032, 756];
function open(w = W, h = H) {
  const world = new World(atlas as unknown as Atlas, true);
  world.resize(w, h);
  return world;
}
/// Runs `seconds`, or until it rests, and says how long that took.
function run(world: World, seconds: number, each?: (t: number) => void) {
  for (let t = 0; t < seconds; t += 1 / 60) {
    each?.(t);
    world.step(1 / 60);
    if (!each && !world.awake) return t;
  }
  return seconds;
}
const men = (world: World) => (world as unknown as { men: { name: string; act: unknown; x: number }[] }).men;

test("the opening ends, and then nothing moves", () => {
  for (const [w, h] of [[560, 500], [W, H], [2200, 1300]]) {
    const world = open(w, h);
    const rested = run(world, OPENING + 8);
    expect(rested).toBeGreaterThan(OPENING - 1);
    expect(rested).toBeLessThan(OPENING + 3);
  }
});

test("a cursor going from the sidebar to the composer sets it off, and it rests again", () => {
  const world = open();
  run(world, OPENING + 8);
  world.point({ x: 0, y: 560 });
  run(world, 0.1);
  expect(world.awake).toBe(true);
  expect(men(world).some((m) => m.act)).toBe(true);
  run(world, 1, (t) => world.point({ x: 460 * t, y: 560 }));
  expect(run(world, 12)).toBeLessThan(6);
});

test("passing over a snowman is enough for it to answer", () => {
  const world = open();
  run(world, OPENING + 8);
  world.point({ x: 300, y: 600 });
  run(world, 10);
  for (const m of men(world)) {
    expect(m.act).toBe(null);
    run(world, 0.4, (t) => world.point({ x: m.x - 60 + 200 * t, y: 80 }));
    expect(m.act).not.toBe(null);
    run(world, 10);
  }
});
