// Writes orbs.json: every look the app draws, as the npm library places its dots.
//   node crates/faces/fixtures/orbs.mjs > crates/faces/fixtures/orbs.json
const lib = new URL("../../../../desktop/node_modules/@yogesharc/thinking-orbs/dist/orb-core.js", import.meta.url);
let now = 0;
let frame = null;
const still = { matches: false };
Object.assign(globalThis, {
  matchMedia: () => still,
  requestAnimationFrame: (run) => ((frame = run), 1),
  cancelAnimationFrame: () => (frame = null),
  IntersectionObserver: class {
    constructor(seen) {
      this.seen = seen;
    }
    observe() {
      this.seen([{ isIntersecting: true }]);
    }
    disconnect() {}
  },
});
Object.defineProperty(globalThis, "performance", { value: { now: () => now } });
const { mountOrb } = await import(lib);

const LOOKS = [
  ["working"], ["working", "gyro"], ["idle", "blink"], ["searching"], ["searching", "lighthouse"],
  ["background", "spiral"], ["waiting"], ["retrying"], ["reasoning"], ["compacting"],
];
const svg = { setAttribute() {}, removeAttribute() {}, replaceChildren() {}, appendChild: (el) => el };
globalThis.document = { createElementNS: () => svg };
const round = (v) => Math.round(v * 1e3) / 1e3;

const out = [];
for (const [state, variant] of LOOKS)
  for (const size of [16, 20]) {
    // A speed of its own starts a clock of its own, so each run begins at zero.
    const speed = 1 + size * 1e-9;
    let dots = [];
    const render = { mount: () => ({ dot: (_, x, y, r, a) => dots.push([x, y, r, a].map(round)) }) };
    now = 1000;
    const orb = mountOrb(svg, { state, variant, size, speed, render });
    const frames = [{ at: 0, dots }];
    // 90ms a step, under the library's 100ms cap, so its clock keeps to ours.
    for (let step = 1; step <= 60; step++) {
      dots = [];
      now += 90;
      frame(now);
      if ((size === 20 ? [7, 15, 38, 60] : [24]).includes(step)) frames.push({ at: step * 90, dots });
    }
    orb.destroy();
    out.push({ state, variant: variant ?? "default", size, frames });
  }
console.log(JSON.stringify(out));
