import { FALL, REST } from "./clock";
import lit from "./winter-lights.json";

/// The scene is one rendered picture, 2600 × 320 CSS px at 2×, seen square on.
/// Its left half is pinned to the page's left and its right half to the right,
/// and the two lie at the same height wherever they meet, so it fits any width.
export const WIDE = 2600;
export const HIGH = 320;
/// How far the right half fades in over the left where they meet.
export const SEAM = 48;
/// Where trees stand in the picture, so the two halves can meet between them.
const TREES = [[0, 183], [207, 367], [388, 483], [525, 620], [660, 784], [843, 906], [928, 1183], [1210, 1297], [1343, 1392], [1438, 1691], [1727, 1821], [1830, 1991], [2023, 2136], [2152, 2310], [2340, 2471], [2495, 2600]];
/// The lit pine on the left and the tree and snowmen on the right stay whole.
const ENDS = [400, 470];

/// How big the picture is drawn, and where its halves meet: near the middle,
/// with no tall tree of either half inside the fade.
export function fit(w: number): { k: number; x: number } {
  const base = Math.min(Math.max(0.84, w / WIDE), w / 1080);
  if (base * WIDE <= w) return { k: base, x: w / 2 };
  const tall = (at: number) => TREES.reduce((most, [a, b]) => Math.max(most, Math.min(at - a, b - at)), 0);
  let best = { k: base, x: w / 2, cost: Infinity };
  for (let k = base * 0.93; k <= base * 1.07; k += base * 0.01) {
    for (let x = ENDS[0] * k; x <= w - ENDS[1] * k; x += 3) {
      let cost = Math.abs(x - w / 2) * 0.006 + Math.abs(k / base - 1) * 20;
      for (let i = -2; i <= 2; i++) {
        const at = (x + (i * SEAM) / 4) / k;
        cost += tall(at) + tall(WIDE - w / k + at);
      }
      if (cost < best.cost) best = { k, x, cost };
    }
  }
  return best;
}

export type Box = { x: number; y: number; w: number; h: number };

const GLOW = ["255 74 60", "255 186 84", "70 226 110", "84 140 255", "255 92 170", "255 190 96"];
const STAR = 5;
/// A glow drawn this many CSS px across its radius, before its lamp scales it.
const GLOW_R = 48;
/// Canvas px to a CSS px. All of this is soft-edged and a few px across, and
/// looks the same at a 2× screen's quarter of the pixels.
const SCALE = 1;
/// Nearer than this a flake falls in front of the picture, else behind it.
const FRONT = 0.25;
/// Seconds over which the last flakes come down, and how much faster than its
/// own pace one may fall to be down in time.
const SPREAD = 9;
const HURRY = 1.6;
/// Seconds a flake lies before it is gone and falls again.
const LIES = 1.6;

/// `down` once it has landed to stay, sinking half into the snow as it lies.
type Flake = { x: number; y: number; near: number; v: number; sway: number; rate: number; phase: number; land: number; rest: number; down: boolean };
type Lamp = { x: number; y: number; r: number; c: number; star: boolean; rate: number; phase: number };

function round(size: number, stops: [number, string][]) {
  const c = document.createElement("canvas");
  c.width = c.height = size;
  const ctx = c.getContext("2d")!;
  const g = ctx.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2);
  for (const [at, colour] of stops) g.addColorStop(at, colour);
  ctx.fillStyle = g;
  ctx.fillRect(0, 0, size, size);
  return c;
}
/// A flake a little out of focus, painted once and stamped.
const flakeStamp = (rgb: string) =>
  round(32, [[0, `rgb(${rgb} / 1)`], [0.42, `rgb(${rgb} / 0.86)`], [0.72, `rgb(${rgb} / 0.26)`], [1, `rgb(${rgb} / 0)`]]);
const glowStamp = (rgb: string) =>
  round(GLOW_R * 2, [[0, `rgb(${rgb} / 1)`], [0.25, `rgb(${rgb} / 0.36)`], [1, `rgb(${rgb} / 0)`]]);

/// A canvas that wipes only what it drew last, not the whole page.
class Layer {
  private ctx: CanvasRenderingContext2D;
  private drawn: number[] = [];

  constructor(readonly canvas: HTMLCanvasElement) {
    this.ctx = canvas.getContext("2d")!;
  }
  resize(w: number, h: number) {
    this.canvas.width = Math.round(w * SCALE);
    this.canvas.height = Math.round(h * SCALE);
    this.drawn = [];
  }
  wipe() {
    const d = this.drawn;
    for (let i = 0; i < d.length; i += 3) this.ctx.clearRect(d[i], d[i + 1], d[i + 2], d[i + 2]);
    this.drawn = [];
    this.ctx.globalCompositeOperation = "source-over";
  }
  /// Light adds to what is under it rather than covering it.
  addLight() {
    this.ctx.globalCompositeOperation = "lighter";
  }
  stamp(img: HTMLCanvasElement, x: number, y: number, r: number, alpha: number) {
    const [left, top, size] = [(x - r) * SCALE, (y - r) * SCALE, r * 2 * SCALE];
    this.ctx.globalAlpha = alpha;
    this.ctx.drawImage(img, left, top, size, size);
    const [l, t] = [Math.floor(left) - 1, Math.floor(top) - 1];
    this.drawn.push(l, t, Math.ceil(size) + 3);
  }
}

/// The falling snow and the lamps on the two lit trees, on one canvas over the
/// picture. A flake falling behind the picture is hidden by looking up how solid
/// the picture is there, which spares the page a second canvas under it.
export class Snowfall {
  private layer: Layer;
  /// How solid the picture is, a reading to each CSS px.
  private solid: ImageData | null = null;
  private flakes: Flake[] = [];
  private lamps: Lamp[] = [];
  private stamps = { night: flakeStamp("236 243 255"), day: flakeStamp("164 186 214") };
  private glows = GLOW.map(glowStamp);
  private seed = 91;
  private area = { w: 0, h: 0, k: 1 };
  private t = 0;
  night = false;
  /// The composer, where the snow thins so nothing crosses the words.
  words: Box | null = null;

  constructor(readonly canvas: HTMLCanvasElement) {
    this.layer = new Layer(canvas);
  }

  private rand() {
    return ((this.seed = (Math.imul(this.seed, 1103515245) + 12345) >>> 0) >>> 8) / 16777216;
  }

  /// The page is `w` × `h` CSS px, with the picture drawn at `k`.
  resize(w: number, h: number, k: number) {
    this.area = { w, h, k };
    this.solid = null;
    this.layer.resize(w, h);
    const count = Math.round((w * h) / 6200);
    this.flakes.length = Math.min(this.flakes.length, count);
    while (this.flakes.length < count) {
      const rand = () => this.rand();
      // Most are far off: small, slow and faint.
      const near = rand() ** 2.2;
      // A page made wider once it has settled gets its share on the ground.
      const down = this.t >= REST;
      this.flakes.push({ x: rand(), y: down ? 1 : rand(), near, v: 17 + near * 30 + rand() * 7, sway: 5 + rand() * 13, rate: 0.35 + rand() * 0.6, phase: rand() * 6.3, land: rand(), rest: 0, down });
    }
    this.lamps = (lit as number[][]).map(([x, y, c], i) => ({
      x: x < WIDE / 2 ? x * k : w - (WIDE - x) * k,
      y: h - y * k,
      r: (c === STAR ? 40 : 11) * k,
      c,
      star: c === STAR,
      rate: 0.5 + ((i * 7) % 11) / 11,
      phase: i * 2.4,
    }));
  }

  /// `picture` as it lies at the foot of the page.
  behind(picture: HTMLCanvasElement) {
    const c = document.createElement("canvas");
    c.width = Math.round(this.area.w);
    c.height = Math.round((picture.height * c.width) / picture.width);
    const ctx = c.getContext("2d", { willReadFrequently: true })!;
    ctx.drawImage(picture, 0, 0, c.width, c.height);
    this.solid = ctx.getImageData(0, 0, c.width, c.height);
  }
  private hidden(x: number, y: number) {
    const s = this.solid;
    const row = s ? Math.round(y - this.area.h + s.height) : -1;
    if (!s || row < 0) return 0;
    return s.data[(Math.min(row, s.height - 1) * s.width + Math.min(Math.round(x), s.width - 1)) * 4 + 3] / 255;
  }

  /// Whether every flake is down and the lamps have stopped.
  settled() {
    return this.t >= REST && this.flakes.every((p) => p.down && p.rest <= 0);
  }

  /// It lies where it lands, up by the trees or down at the front.
  private floor(p: Flake) {
    return this.area.h - (p.near > FRONT ? 6 + p.land * 58 : 62 + p.land * 34) * this.area.k;
  }

  /// The snow comes to an end by itself: a flake that could not be down again in
  /// time lies where it landed, and the last in the air fall a little faster.
  step(dt: number) {
    this.t += dt;
    const wind = Math.sin(this.t * 0.11) * 7;
    for (const p of this.flakes) {
      if (p.down) {
        p.rest = Math.max(0, p.rest - dt);
        continue;
      }
      if (p.rest > 0) {
        p.rest -= dt;
        if (p.rest <= 0) {
          p.y = 0;
          p.x = (p.x + 0.381966) % 1;
          p.rest = 0;
        }
        continue;
      }
      const floor = this.floor(p);
      const left = REST - SPREAD * p.land - this.t;
      const pace = left > 0 ? Math.max(p.v, ((1 - p.y) * floor) / left) : p.v * HURRY;
      p.y += (pace * dt) / floor;
      p.x += ((wind + Math.cos(this.t * p.rate + p.phase) * p.sway * 0.4) * (0.4 + p.near) * dt) / this.area.w;
      p.x = ((p.x % 1) + 1) % 1;
      if (p.y >= 1) {
        p.y = 1;
        p.rest = LIES;
        p.down = floor > p.v * HURRY * (left - LIES);
      }
    }
  }

  /// How much shows at a spot: a sixth of it behind the words, all well clear.
  private clear(x: number, y: number) {
    const b = this.words;
    if (!b) return 1;
    const dx = Math.max(b.x - x, 0, x - b.x - b.w);
    const dy = Math.max(b.y - y, 0, y - b.y - b.h);
    return 0.16 + 0.84 * Math.min(1, Math.hypot(dx, dy) / 46);
  }

  draw() {
    const { w } = this.area;
    const { layer } = this;
    layer.wipe();
    const stamp = this.night ? this.stamps.night : this.stamps.day;
    for (const p of this.flakes) {
      const x = p.x * w;
      const y = p.y * this.floor(p);
      const r = (0.75 + p.near * 1.75) * 1.5;
      const lying = p.rest / LIES;
      let alpha = (0.34 + p.near * 0.5) * Math.min(1, y / 70) * (p.down ? 0.5 + 0.5 * lying : lying || 1);
      alpha *= this.clear(x, y);
      if (p.near <= FRONT) alpha *= 1 - this.hidden(x, y);
      if (alpha > 0.01) layer.stamp(stamp, x, y, r, alpha);
    }
    if (this.night) layer.addLight();
    // From twinkling to a steady glow as the snow thins.
    const calm = Math.min(1, Math.max(0, (this.t - FALL) / 5));
    const steady = calm * calm * (3 - 2 * calm);
    for (const l of this.lamps) {
      const wave = (0.5 + 0.5 * Math.sin(this.t * l.rate + l.phase)) * (1 - steady) + 0.8 * steady;
      const bright = (l.star ? 0.34 + 0.1 * wave : 0.12 + 0.5 * wave * wave) * (this.night ? 1 : 0.7) * this.clear(l.x, l.y);
      layer.stamp(this.glows[l.c], l.x, l.y, l.r, bright);
    }
  }
}
