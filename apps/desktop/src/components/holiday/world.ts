import type { Cut, Pose, Rect, Stage } from "./stage";
import { MAX_LAMPS } from "./stage";
import { fit, WIDE } from "./snowfall";

/// What the renders say of the scene: where each part stands, in CSS px of a
/// scene 2600 wide, y up from the page's foot.
export type Atlas = {
  yaw: number[];
  pitch: number[];
  px: number;
  crest: number[];
  lamps: number[][];
  pines: { i: number; y: number; tall: number; foot: number[] }[];
  men: Record<"big" | "small", { foot: number[]; y: number; head: number[]; chest: number[]; r: number[]; turn: number; shoulderL: number[]; shoulderR: number[]; eyes: number[][] }>;
  parts: Record<string, number[]>;
};

type Point = { x: number; y: number };

/// Seconds the opening plays for.
export const OPENING = 20;
/// Snow is let go for this much of it, so the last flake is down by its end.
const SNOWS = 12.5;
/// How far the front of the ground slides against the cursor and the back of it
/// along with it, in CSS px. The pictures run 30 past the page at each side.
const FRONT = 29;
const BACK = -17;
/// Where the ground is as far off as it gets, up the page.
const FAR_UP = 150;

const LAMP = [[255, 74, 60], [255, 186, 84], [70, 226, 110], [84, 140, 255], [255, 92, 170], [255, 190, 96]].map((c) => c.map((v) => v / 255));
const STAR = 5;

/// A cell of trodden snow, and how long it takes to fill, in seconds.
const CELL = 3;
/// How far the cursor goes for each bit of powder it lifts, in CSS px.
const STEP = 4;
const FILLS = 7;

const rand = (a = 0, b = 1) => a + Math.random() * (b - a);
const clamp = (v: number, a = 0, b = 1) => Math.min(b, Math.max(a, v));
const ease = (t: number) => t * t * (3 - 2 * t);
/// Up and back down over 0 to 1, resting at the top for `hold` of it.
const swell = (t: number, hold = 0.4) => ease(clamp(Math.min(t, 1 - t) / ((1 - hold) / 2)));

class Spring {
  v = 0;
  constructor(public at = 0, public to = at) {}
  step(dt: number, stiff: number, damp: number) {
    this.v += ((this.to - this.at) * stiff - this.v * damp) * dt;
    this.at += this.v * dt;
  }
  /// Close enough that nobody could see it move.
  still(near: number) {
    if (Math.abs(this.to - this.at) > near || Math.abs(this.v) > near * 6) return false;
    this.at = this.to;
    this.v = 0;
    return true;
  }
}

type Lamp = { x: number; y: number; c: number; on: number; from: number; bright: number; phase: number };
type Pine = { i: number; x: number; foot: number; tall: number; y: number; k: number; left: boolean; lean: Spring; shiver: number; load: number; shook: number; lamps: Lamp[] };
type Man = {
  name: "big" | "small";
  x: number;
  y: number;
  yaw: Spring;
  pitch: Spring;
  lean: Spring;
  /// What it is doing, and for how long it has been.
  act: { what: "wave" | "tip"; t: number } | null;
  over: boolean;
  last: "wave" | "tip";
  shut: number;
  blinkIn: number;
};
/// Behind it all, behind the snowmen, or in front.
type Where = 0 | 1 | 2;
/// `kind` 0 falls and lies, 1 is a clump off a bough, 2 is a puff.
type Bit = { x: number; y: number; vx: number; vy: number; size: number; a: number; age: number; life: number; floor: number; kind: 0 | 1 | 2; where: Where; sway: number; soft?: boolean };
type Pulse = { x: number; y: number; t: number; strong: number; speed: number };

export class World {
  private w = 0;
  private h = 0;
  private k = 1;
  private seam = 0;
  private pines: Pine[] = [];
  private men: Man[] = [];
  private bits: Bit[] = [];
  private pulses: Pulse[] = [];
  private look = new Spring();
  private wind = 0;
  private t = 0;
  private opening: number;
  private at: Point | null = null;
  private was: Point | null = null;
  private speed = 0;
  /// Seconds since the cursor last moved, and since it was last on the page.
  private idle = 9;
  private away = 9;
  private greeted = -9;
  private fell = 0;
  private shed = 0;
  private blows = [2.6, 8.4, 13.6];
  private told = 0;
  private going = -1;

  private cols = 0;
  private rows = 0;
  private trod = new Float32Array(0);
  private bytes = new Uint8Array(0);
  private treads: [number, number, number, number] | null = null;
  private trodden = true;

  private dots = new Float32Array(8 * 900);
  private count = 0;
  private lamps = new Float32Array(MAX_LAMPS * 3);

  night = true;
  words: Rect | null = null;

  constructor(private atlas: Atlas, plays: boolean) {
    this.opening = plays ? 0 : OPENING;
  }

  resize(w: number, h: number) {
    const { k, x } = fit(w);
    Object.assign(this, { w, h, k, seam: x });
    const { atlas } = this;
    this.pines = atlas.pines
      .map((p) => {
        const left = p.foot[0] < WIDE / 2;
        const lamps = atlas.lamps
          .filter((l) => l[3] === p.i)
          .sort((a, b) => a[1] - b[1])
          .slice(-MAX_LAMPS)
          .map(([lx, ly, c], n): Lamp => ({ x: this.pin(lx, left), y: ly * k, c, on: 0, from: 0, bright: 0, phase: n * 2.4 }));
        return { i: p.i, x: this.pin(p.foot[0], left), foot: p.foot[1] * k, tall: p.tall * k, y: p.y, k, left, lean: new Spring(), shiver: 0, load: 1, shook: 0, lamps };
      })
      // Past where the halves meet, a tree belongs to ground that is not drawn.
      .filter((p) => (p.left ? p.x < this.seam : p.x > this.seam))
      .sort((a, b) => b.y - a.y);
    let n = 0;
    for (const p of this.pines) for (const l of p.lamps) l.from = 1.4 + 0.17 * n++;
    if (!this.men.length)
      this.men = (["big", "small"] as const).map((name) => {
        const turn = (atlas.men[name].turn * 180) / Math.PI;
        return { name, x: 0, y: 0, yaw: new Spring(turn), pitch: new Spring(0), lean: new Spring(), act: null, over: false, last: "wave" as const, shut: 0, blinkIn: rand(1, 3) };
      });
    for (const m of this.men) {
      m.x = this.pin(atlas.men[m.name].foot[0], false);
      m.y = atlas.men[m.name].foot[1] * k;
    }
    this.cols = Math.ceil(w / CELL);
    this.rows = Math.ceil((FAR_UP * k) / CELL);
    this.trod = new Float32Array(this.cols * this.rows);
    this.bytes = new Uint8Array(this.cols * this.rows);
    this.treads = null;
    this.trodden = true;
    if (this.opening < SNOWS && !this.bits.length) for (let i = 0; i < 70; i++) this.flake(rand(0.15, 1));
  }

  /// A place in the scene on this page: each half keeps to its own side.
  private pin(x: number, left = x < WIDE / 2) {
    return left ? x * this.k : this.w - (WIDE - x) * this.k;
  }
  /// How far what stands `foot` up the page slides.
  private slide(foot: number) {
    return -this.look.at * (FRONT + (BACK - FRONT) * clamp(foot / (FAR_UP * this.k), 0, 1.2)) * this.k;
  }
  /// The top of the snow at a place across the page.
  private crest(x: number) {
    const sx = x < this.seam ? x / this.k : WIDE - (this.w - x) / this.k;
    const { crest } = this.atlas;
    return crest[clamp(Math.round((sx + 30) / 10), 0, crest.length - 1)] * this.k;
  }

  /// The cursor, or null once it is off the page.
  point(at: Point | null) {
    if (at && !this.at) this.enter(at);
    this.at = at;
    if (!at) this.was = null;
  }

  /// Coming onto the page is all it takes: the lights run away from the side
  /// it came in by, the snowmen look, and one of them says hello.
  private enter(at: Point) {
    const from = at.x < this.w / 2 ? 0 : this.w;
    if (this.away > 1) this.pulses.push({ x: from, y: 60, t: 0, strong: 1.1, speed: 900 });
    if (this.t - this.greeted < 9) return;
    this.greeted = this.t;
    this.blow(from ? -1 : 1, 0.7);
    const m = this.men[Math.random() < 0.5 ? 0 : 1];
    if (m) this.act(m);
  }

  private act(m: Man, what?: "wave" | "tip") {
    if (m.act) return;
    m.last = what ?? (m.name === "small" || m.last === "tip" ? "wave" : "tip");
    m.act = { what: m.last, t: 0 };
  }

  /// Wind through every tree, reaching each as it gets there.
  private blow(way: number, strong: number) {
    this.wind += way * 60 * strong;
    for (const p of this.pines) {
      p.lean.v += way * strong * rand(34, 60);
      p.shiver = Math.max(p.shiver, strong * 0.7);
    }
  }

  /// The task has been sent: one gust takes the scene with it.
  leave() {
    this.going = 0;
    this.blow(1, 3.2);
    for (const p of this.pines) this.drop(p, 7, p.foot + p.tall * 0.6, 260);
    for (let i = 0; i < 190; i++)
      this.bits.push({ x: rand(-this.w * 0.7, this.w * 0.6), y: rand(0, this.h * 0.62), vx: rand(700, 1500), vy: rand(-60, 60), size: rand(2, 6.5), a: rand(0.4, 0.95), age: 0, life: 1.1, floor: -99, kind: 0, where: 2, sway: 0 });
  }
  /// How much of it is left on the page while it goes.
  get left() {
    return this.going < 0 ? 1 : 1 - ease(clamp((this.going - 0.14) / 0.6));
  }

  /// Whether anything still moves.
  get awake() {
    return this.busy || this.going >= 0;
  }
  private busy = true;

  step(dt: number) {
    this.t += dt;
    if (this.going >= 0) this.going += dt;
    const played = this.opening < OPENING;
    if (played) this.opening = Math.min(OPENING, this.opening + dt);
    this.idle += dt;
    this.away = this.at ? 0 : this.away + dt;
    this.cursor(dt);
    if (played) this.open(dt);
    this.wind *= Math.exp(-dt * 1.4);

    this.look.to = this.at ? clamp((this.at.x / this.w) * 2 - 1, -1, 1) : played ? Math.sin(this.opening * 0.5) * 0.34 * swell(this.opening / OPENING, 0.7) : 0;
    this.look.step(dt, 34, 11);
    let busy = !this.look.still(0.0015) || played;
    for (const p of this.pines) busy = this.sway(p, dt) || busy;
    busy = this.shine(dt) || busy;
    for (const m of this.men) busy = this.live(m, dt) || busy;
    busy = this.fall(dt) || busy;
    busy = this.fill(dt) || busy;
    this.busy = busy;
  }

  private cursor(dt: number) {
    const { at, was } = this;
    if (!at) {
      this.speed = 0;
      return;
    }
    const [dx, dy] = was ? [at.x - was.x, at.y - was.y] : [0, 0];
    const far = Math.hypot(dx, dy);
    this.speed += (far / Math.max(dt, 0.001) - this.speed) * Math.min(1, dt * 14);
    if (far > 0.3) this.idle = 0;
    if (was && far > 0.3) {
      const vx = clamp(dx / dt, -1600, 1600);
      this.wind += clamp(dx, -50, 50) * 0.35;
      for (const p of this.pines) this.brush(p, was, at, vx);
      this.tread(was, at);
      this.powder(was, dx, dy, vx, clamp(dy / dt, -1600, 1600));
    }
    for (const m of this.men) {
      const a = this.atlas.men[m.name];
      const [x, r] = [m.x + this.slide(m.y), a.r[0] * this.k];
      const over = Math.abs(at.x - x) < r * 1.25 && at.y > m.y - 6 && at.y < a.head[1] * this.k + a.r[2] * 2.6 * this.k;
      if (over && !m.over) {
        this.act(m);
        m.lean.v += clamp((at.x - (was?.x ?? at.x)) * 3, -46, 46);
        m.blinkIn = 0.08;
      }
      m.over = over;
    }
    this.was = { ...at };
  }

  /// Fine snow drawn along behind the cursor: it drifts on after it, slows and
  /// sinks. Mostly haze too soft to have an edge, with a few flakes in it.
  private powder(from: Point, dx: number, dy: number, vx: number, vy: number) {
    this.shed = Math.min(this.shed + Math.hypot(dx, dy), 30 * STEP);
    while (this.shed > STEP) {
      this.shed -= STEP;
      const u = Math.random();
      const [x, y] = [from.x + dx * u, from.y + dy * u];
      if (y < this.crest(x)) continue;
      const soft = Math.random() < 0.6;
      const pull = rand(0.04, 0.16);
      const off = () => (Math.random() + Math.random() + Math.random() - 1.5) * (soft ? 14 : 24);
      this.bits.push({
        x: x + off(),
        y: y + off(),
        vx: vx * pull + rand(-9, 9),
        vy: vy * pull + rand(-8, 10),
        size: soft ? rand(24, 42) : 1.2 + 2.6 * Math.random() ** 2,
        a: soft ? rand(0.042, 0.066) * (this.night ? 1 : 0.7) : rand(0.25, 0.75),
        age: 0,
        life: soft ? rand(0.8, 1.7) : rand(1.1, 2.8),
        floor: rand(20, 80) * this.k,
        kind: 0,
        where: 2,
        sway: rand(0, 6),
        soft,
      });
    }
  }

  /// How the opening goes: snow, the lights one by one, and two snowmen with
  /// each other for company until somebody comes.
  private open(dt: number) {
    const t = this.opening;
    if (t < SNOWS) {
      this.fell += dt * (this.w * this.h) / 62000 * swell(t / SNOWS, 0.75);
      while (this.fell > 1) {
        this.fell -= 1;
        this.flake(1.03);
      }
    }
    if (this.blows.length && t > this.blows[0]) {
      this.blows.shift();
      this.blow(1, 0.55);
      for (const p of this.pines) if (p.tall > 90 * this.k && Math.random() < 0.6) this.drop(p, 3, p.foot + p.tall * rand(0.3, 0.8), 30);
    }
    const [big, small] = this.men;
    const cues: [number, () => void][] = [
      [5.2, () => this.act(small, "wave")],
      [7.4, () => this.act(big, "tip")],
      [12.2, () => this.act(big, "wave")],
      [14.4, () => this.act(small, "wave")],
    ];
    while (this.told < cues.length && t > cues[this.told][0]) cues[this.told++][1]();
  }
  /// Where a snowman looks with no cursor to follow, as yaw and pitch.
  private gaze(m: Man): [number, number] {
    const t = this.opening;
    const rest: [number, number] = [(this.atlas.men[m.name].turn * 180) / Math.PI, 0];
    if (t >= OPENING - 1.5) return rest;
    const big = m.name === "big";
    if (t < 1.6) return rest;
    if (t < 4.6) return big ? [-34, 19] : [-20, 20];
    if (t < 7.2) return big ? [-44, 4] : [-48, 9];
    if (t < 10.4) return big ? [-52, -7] : [42, 13];
    if (t < 13.8) return big ? [-22, 10] : [-30, 12];
    return big ? [-50, -6] : [38, 12];
  }

  private flake(up: number) {
    const near = Math.random() ** 1.8;
    this.bits.push({
      x: rand(-30, this.w + 30),
      y: this.h * up,
      vx: 0,
      // However late it is let go, it is down by the end.
      vy: -Math.max((44 + near * 78 + rand(0, 16)) * Math.max(1, this.h / 700), (this.h * up) / (OPENING - this.opening)),
      size: 2.2 + near * 5,
      a: 0.36 + near * 0.55,
      age: up < 1 ? 1 : 0,
      life: 99,
      floor: (near > 0.25 ? rand(6, 64) : rand(66, 104)) * this.k,
      kind: 0,
      where: near <= 0.25 ? 0 : 2,
      sway: rand(0, 6.3),
    });
  }

  /// The cursor going by or through a tree.
  private brush(p: Pine, a: Point, b: Point, vx: number) {
    const slide = this.slide(p.foot);
    const y = (a.y + b.y) / 2;
    const up = (y - p.foot) / p.tall;
    const half = p.tall * (0.04 + 0.36 * clamp(1 - up) ** 0.86);
    const x = p.x + slide;
    const inside = up > -0.02 && up < 1.03 && Math.min(a.x, b.x) < x + half && Math.max(a.x, b.x) > x - half;
    const near = Math.hypot(b.x - x, Math.max(0, y - p.foot - p.tall)) / (170 * this.k);
    const breeze = Math.exp(-near * near);
    if (!inside) {
      p.lean.v += clamp(vx * 0.011 * breeze, -9, 9);
      return;
    }
    p.lean.v += clamp(vx * 0.16, -95, 95) * (0.4 + 0.6 * clamp(up));
    p.shiver = Math.min(1, p.shiver + 0.22);
    // Snow lies on it again after a while without anything having to run.
    p.load = clamp(p.load + (this.t - p.shook) * 0.12);
    p.shook = this.t;
    const n = Math.min(p.load * 26, 1 + (Math.hypot(b.x - a.x, b.y - a.y) / 9) * (p.tall / (130 * this.k)));
    if (n < 0.5) return;
    p.load -= n / 26;
    this.drop(p, Math.round(n), y, vx * 0.09);
  }

  /// Snow off a tree's boughs, about `y` up the page.
  private drop(p: Pine, n: number, y: number, vx: number) {
    const slide = this.slide(p.foot);
    for (let i = 0; i < n; i++) {
      const at = clamp(y + rand(-0.16, 0.12) * p.tall, p.foot + p.tall * 0.12, p.foot + p.tall * 0.94);
      const half = p.tall * 0.33 * (1 - (at - p.foot) / p.tall) ** 0.86;
      const clump = Math.random() < 0.6;
      const size = (clump ? rand(3.2, 7.4) : rand(1.6, 3)) * (0.55 + 0.45 * clamp(p.tall / (170 * this.k)));
      this.bits.push({
        x: p.x + slide + rand(-half, half),
        y: at,
        vx: vx * rand(0.3, 1) + rand(-16, 16),
        vy: rand(-20, 24),
        size,
        a: clump ? rand(0.75, 1) : rand(0.4, 0.8),
        age: 0,
        life: 9,
        floor: p.foot + rand(-15, 5) * this.k,
        kind: clump ? 1 : 0,
        where: p.y > this.atlas.men.big.y ? 1 : 2,
        sway: rand(0, 6),
      });
    }
  }

  private sway(p: Pine, dt: number) {
    // Tall ones are slow.
    const quick = 9.5 - 3.4 * clamp(p.tall / (210 * this.k));
    p.lean.to = this.wind * 0.012;
    p.lean.step(dt, quick * quick, 2.3);
    p.shiver = Math.max(0, p.shiver - dt * 1.1);
    const at = p.lean;
    return !(Math.abs(at.at) < 0.06 && Math.abs(at.v) < 0.5 && p.shiver === 0) || ((at.at = at.v = 0), false);
  }

  private shine(dt: number) {
    let busy = false;
    this.pulses = this.pulses.filter((p) => (p.t += dt) < 2.2);
    if (this.pulses.length) busy = true;
    const at = this.at;
    const t = this.opening;
    const opens = t < OPENING;
    const lively = at ? Math.exp(-this.idle * 2.2) : 0;
    for (const p of this.pines) {
      if (!p.lamps.length) continue;
      const slide = this.slide(p.foot);
      // Within reach, the lights answer in rings from under the cursor.
      if (at && this.idle === 0 && Math.abs(at.x - p.x - slide) < p.tall * 0.42 && at.y > p.foot && at.y < p.foot + p.tall * 1.1 && !this.pulses.some((q) => q.speed < 500 && q.t < 0.32))
        this.pulses.push({ x: at.x, y: at.y, t: 0, strong: 1.5, speed: 210 });
      for (const l of p.lamps) {
        const lit = !opens || t > l.from;
        let to = lit ? 1 : 0;
        if (opens && lit) {
          to += 0.34 * Math.sin(t * (1.4 + (l.phase % 1.7)) + l.phase) * clamp((OPENING - t) / 3) * clamp((t - l.from - 0.6) / 2);
          // Each comes on with a flash, the star's the longest.
          to += (l.c === STAR ? 1.4 : 1) * Math.exp(-(t - l.from) * (l.c === STAR ? 1.6 : 3.6));
        }
        const [x, y] = [l.x + slide, l.y];
        if (lit && at) {
          const [dx, dy] = [(at.x - x) / 105, Math.max(0, at.y - y) / 330];
          to += 1.15 * Math.exp(-dx * dx - dy * dy) * lively;
        }
        for (const q of this.pulses) {
          const d = Math.hypot(x - q.x, y - q.y) - q.speed * q.t;
          to += q.strong * Math.exp(-(d * d) / (2 * (q.speed < 500 ? 22 : 70) ** 2)) * Math.exp(-q.t * 1.1) * (lit ? 1 : 0);
        }
        l.bright += (to - l.bright) * Math.min(1, dt * 16);
        if (Math.abs(to - l.bright) > 0.012) busy = true;
        else l.bright = to;
      }
    }
    return busy || (at !== null && lively > 0.02);
  }

  private live(m: Man, dt: number) {
    const a = this.atlas.men[m.name];
    const k = this.k;
    let [yaw, pitch] = this.gaze(m);
    if (this.at && this.idle < 4) {
      const [x, y] = [pointX(m, this), a.head[1] * k];
      yaw = (Math.atan2(this.at.x - x, 210) * 180) / Math.PI;
      pitch = (Math.atan2(this.at.y - y, 330) * 180) / Math.PI;
    } else if (this.at) {
      // It keeps looking where the cursor stopped.
      [yaw, pitch] = [m.yaw.to, m.pitch.to];
    }
    m.yaw.to = clamp(yaw, this.atlas.yaw[0], this.atlas.yaw[this.atlas.yaw.length - 1]);
    m.pitch.to = clamp(pitch, this.atlas.pitch[0], this.atlas.pitch[this.atlas.pitch.length - 1]);
    m.yaw.step(dt, 60, 13);
    m.pitch.step(dt, 60, 13);
    m.lean.to = this.wind * 0.004;
    m.lean.step(dt, 90, 5);
    let busy = !m.yaw.still(0.12) || !m.pitch.still(0.12);
    if (!(Math.abs(m.lean.at) < 0.04 && Math.abs(m.lean.v) < 0.4)) busy = true;
    else m.lean.at = m.lean.v = 0;
    if (m.act) {
      m.act.t += dt / (m.act.what === "tip" ? 2.1 : 1.9);
      if (m.act.t >= 1) m.act = null;
      busy = true;
    }
    // It blinks only while something else is moving: that alone wakes nothing.
    m.blinkIn -= dt;
    if (m.blinkIn < -0.17) m.blinkIn = rand(1.6, 4.4);
    m.shut = m.blinkIn < 0 ? swell(-m.blinkIn / 0.17, 0.25) : 0;
    return busy || m.shut > 0;
  }

  private fall(dt: number) {
    const puffs: Bit[] = [];
    this.bits = this.bits.filter((b) => {
      b.age += dt;
      if (b.kind === 2) {
        b.x += b.vx * dt;
        b.y += b.vy * dt;
        b.size += 13 * dt;
        return b.age < b.life;
      }
      if (this.going >= 0 && b.floor < 0) {
        b.x += b.vx * dt;
        b.y += (b.vy + Math.sin(b.age * 9 + b.y) * 60) * dt;
        return true;
      }
      if (b.kind === 1) {
        b.vy = Math.max(-330, b.vy - 460 * dt);
        b.vx *= Math.exp(-dt * 1.2);
      } else if (b.life < 90) {
        b.vy += ((b.soft ? -30 : -64) - b.vy) * Math.min(1, dt * 2.2);
        if (b.soft) b.size += 14 * dt;
        b.vx *= Math.exp(-dt * 1.6);
      }
      b.x += (b.vx + (b.kind ? 0.1 : 0.6) * this.wind + (b.kind ? 0 : Math.cos(b.age * 1.3 + b.sway) * 9)) * dt;
      b.y += b.vy * dt;
      if (b.y > b.floor) return b.age < b.life;
      if (b.kind === 1 && b.size > 3.4)
        for (let i = 0; i < 3; i++) puffs.push({ ...b, y: b.floor, vx: rand(-26, 26), vy: rand(3, 18), size: rand(3, 6), a: 0.34, age: 0, life: rand(0.35, 0.7), kind: 2 });
      // It lies a moment, and is part of the rest.
      puffs.push({ ...b, y: b.floor, vx: 0, vy: 0, size: b.size * 0.9, a: b.a * 0.7, age: 0, life: 0.55, kind: 2 });
      return false;
    });
    this.bits.push(...puffs);
    if (this.bits.length > 640) this.bits.splice(0, this.bits.length - 640);
    return this.bits.length > 0;
  }

  /// The cursor leaves a furrow where it goes over the ground.
  private tread(a: Point, b: Point) {
    if (Math.min(a.y, b.y) > FAR_UP * this.k) return;
    const far = Math.hypot(b.x - a.x, b.y - a.y);
    const n = Math.max(1, Math.ceil(far / 3));
    for (let i = 1; i <= n; i++) {
      const y = a.y + ((b.y - a.y) * i) / n;
      const x = a.x + ((b.x - a.x) * i) / n - this.slide(y);
      if (y < 0 || y > this.crest(x) - 3) continue;
      // Further up the page is further off, and flatter to the eye.
      const near = 1 - 0.5 * clamp(y / (FAR_UP * this.k));
      const [rx, ry] = [13 * near, 7.5 * near];
      for (let j = Math.max(0, Math.floor((y - ry) / CELL)); j <= Math.min(this.rows - 1, Math.ceil((y + ry) / CELL)); j++)
        for (let c = Math.max(0, Math.floor((x - rx) / CELL)); c <= Math.min(this.cols - 1, Math.ceil((x + rx) / CELL)); c++) {
          const d = Math.hypot(((c + 0.5) * CELL - x) / rx, ((j + 0.5) * CELL - y) / ry);
          if (d >= 1) continue;
          const at = j * this.cols + c;
          this.trod[at] = Math.max(this.trod[at], (1 - d * d) ** 0.8);
          const s = this.treads;
          this.treads = s ? [Math.min(s[0], c), Math.min(s[1], j), Math.max(s[2], c), Math.max(s[3], j)] : [c, j, c, j];
        }
      if (Math.random() < 0.16) this.bits.push({ x: x + this.slide(y) + rand(-6, 6), y: y + 2, vx: (b.x - a.x) * 1.6 + rand(-22, 22), vy: rand(24, 74), size: rand(1.6, 3.8), a: 0.85, age: 0, life: 2, floor: y - rand(0, 4), kind: 1, where: 2, sway: 0 });
    }
  }

  private fill(dt: number) {
    const s = this.treads;
    if (!s) return false;
    let left = false;
    for (let j = s[1]; j <= s[3]; j++)
      for (let i = s[0]; i <= s[2]; i++) {
        const at = j * this.cols + i;
        if (this.trod[at] <= 0) continue;
        this.trod[at] = Math.max(0, this.trod[at] - dt / FILLS);
        this.bytes[at] = this.trod[at] * 255;
        if (this.trod[at] > 0) left = true;
      }
    if (!left) this.treads = null;
    this.trodden = true;
    return left;
  }

  private dot(x: number, y: number, size: number, a: number, c: number[], light: number) {
    if (this.count >= 900 || a <= 0) return;
    this.dots.set([x, y, size, a, c[0], c[1], c[2], light], this.count++ * 8);
  }
  private snow(stage: Stage, where: Where) {
    this.count = 0;
    const tone = this.night ? [0.925, 0.953, 1] : [0.62, 0.71, 0.83];
    for (const b of this.bits) {
      if (b.where !== where) continue;
      const gone = b.kind === 2 ? 1 - b.age / b.life : b.life < 90 ? clamp((b.life - b.age) / (b.soft ? b.life * 0.8 : 0.6)) : 1;
      this.dot(b.x, b.y, b.size, b.a * gone * clamp(b.age * 6), tone, b.soft ? 2 : 0);
    }
    stage.drawDots(this.dots, this.count);
  }
  private cut(name: string) {
    return this.atlas.parts[name] as unknown as Cut;
  }
  private rect(cut: Cut, left: boolean): Rect {
    const s = this.k / this.atlas.px;
    return { x: this.pin(cut[4], left), y: cut[5] * this.k, w: cut[2] * s, h: cut[3] * s };
  }

  draw(stage: Stage) {
    if (!this.w || !stage.ready) return;
    if (this.trodden) {
      stage.tread(this.bytes, this.cols, this.rows);
      this.trodden = false;
    }
    stage.begin(this.words);
    this.snow(stage, 0);
    const high = FAR_UP * this.k;
    const lean = { front: this.slide(0), back: this.slide(high), high };
    const trail = { w: this.cols * CELL, h: this.rows * CELL, on: this.treads !== null };
    const soft = Math.min(24, this.w / 40);
    for (const side of ["left", "right"]) {
      const cut = this.cut(`ground.${side}`);
      stage.drawGround(cut, this.rect(cut, side === "left"), lean, [this.seam, soft, side === "left" ? 0 : 1], trail);
    }
    for (const p of this.pines) {
      this.drawPine(stage, p);
    }
    // The snowmen stand before every tree but the little lit one across the page.
    this.snow(stage, 1);
    for (const m of this.men) this.drawMan(stage, m);
    this.glow(stage);
    this.snow(stage, 2);
  }

  private drawPine(stage: Stage, p: Pine) {
    const cut = this.cut(`pine${p.i}`);
    const lean = p.lean.at;
    const pose: Pose = {
      push: [this.slide(p.foot), 0],
      bend: [p.foot, p.tall, lean, 1.55],
      wag: [p.shiver * 2.1 * this.k, this.t * 31 + p.i, 15],
    };
    const lit = p.lamps.length ? { off: this.cut(`off${p.i}`), lamps: this.lamps, count: p.lamps.length } : undefined;
    if (lit) p.lamps.forEach((l, i) => this.lamps.set([l.x, l.y, l.bright], i * 3));
    stage.draw(cut, this.rect(cut, p.left), pose, lit);
  }

  private drawMan(stage: Stage, m: Man) {
    const a = this.atlas.men[m.name];
    const { k } = this;
    const at = (p: number[]): [number, number] => [this.pin(p[0], false), p[1] * k];
    const push: [number, number] = [this.slide(m.y), 0];
    const tall = (a.head[1] - a.foot[1]) * k;
    const act = m.act;
    const up = act ? swell(act.t, act.what === "tip" ? 0.34 : 0.5) : 0;
    const bend: Pose["bend"] = [m.y, tall, m.lean.at + (act ? (act.what === "tip" ? -2.6 : 1.6) * up * k : 0), 1];
    const part = (name: string, spin?: Pose["spin"], lift = 0) => {
      const cut = this.cut(`${m.name}.${name}`);
      stage.draw(cut, this.rect(cut, false), { push: [push[0], lift], bend, spin });
    };
    // Its arm goes up to the hat, or up and to and fro.
    const wave = act?.what === "wave" ? up * (0.72 + 0.3 * Math.sin(act.t * 25)) : 0;
    const tip = act?.what === "tip" ? up : 0;
    part("armL", [...at(a.shoulderL), -(wave * 0.95 + tip * 0.98)]);
    part("armR", [...at(a.shoulderR), wave * 0.1]);
    part("body");
    this.drawFace(stage, m, bend, push, at(a.head));
    part("scarf");
    if (m.name !== "big") return;
    const [hx, hy] = at(a.head);
    const r = a.r[2] * k;
    // The hat goes back a little as it looks up, and over as it looks round.
    const nod = m.pitch.at / 20;
    const cut = this.cut("big.hat");
    const rest = (a.turn * 180) / Math.PI;
    const shift = ((m.yaw.at - rest) / 50) * r * 0.07;
    stage.draw(cut, this.rect(cut, false), {
      push: [push[0] + shift - tip * r * 0.3, tip * r * 0.72 - nod * r * 0.07],
      bend,
      spin: [hx - r * 0.7, hy + r * 0.5, tip * 0.42 - shift * 0.006],
    });
  }

  private drawFace(stage: Stage, m: Man, bend: Pose["bend"], push: [number, number], mid: [number, number]) {
    const { yaw: yaws, pitch: pitches } = this.atlas;
    const span = (list: number[], v: number) => {
      let i = 0;
      while (i < list.length - 2 && v > list[i + 1]) i++;
      const f = clamp((v - list[i]) / (list[i + 1] - list[i]));
      // Mostly one picture or the other, and briefly both.
      return { i, f: ease(clamp((f - 0.3) / 0.4)) };
    };
    const [y, p] = [span(yaws, m.yaw.at), span(pitches, m.pitch.at)];
    const cuts: Cut[] = [];
    const turns: number[] = [];
    const rad = Math.PI / 180;
    for (const [dy, dp] of [[0, 0], [1, 0], [0, 1], [1, 1]]) {
      cuts.push(this.cut(`${m.name}.head.${y.i + dy}.${p.i + dp}`));
      turns.push((dy ? y.f : 1 - y.f) * (dp ? p.f : 1 - p.f), (m.yaw.at - yaws[y.i + dy]) * rad, (m.pitch.at - pitches[p.i + dp]) * rad);
    }
    const a = this.atlas.men[m.name];
    const r = a.r[2];
    // Where the eyes are now: turned about the upright, tipped, and seen from
    // the camera's own height.
    const [turn, tip, down] = [m.yaw.at * rad - a.turn, m.pitch.at * rad, 11 * rad];
    const eyes = a.eyes.flatMap(([ex, ey, ez]) => {
      const x = ex * Math.cos(turn) - ey * Math.sin(turn);
      const fwd = -(ex * Math.sin(turn) + ey * Math.cos(turn));
      const high = ez * Math.cos(tip) + fwd * Math.sin(tip);
      const out = fwd * Math.cos(tip) - ez * Math.sin(tip);
      return [x / r, (high * Math.cos(down) - out * Math.sin(down)) / r];
    });
    stage.drawHead(cuts, turns, this.rect(cuts[0], false), { push, bend }, { x: mid[0], y: mid[1], r: r * this.k, shut: m.shut, eyes });
  }

  /// The haze of light about each lamp.
  private glow(stage: Stage) {
    this.count = 0;
    for (const p of this.pines) {
      const slide = this.slide(p.foot);
      for (const l of p.lamps) {
        const h = Math.max(0, (l.y - p.foot) / p.tall);
        const star = l.c === STAR;
        const size = (star ? 96 : 24) * this.k * (0.7 + 0.42 * Math.min(2.4, l.bright));
        this.dot(l.x + slide + p.lean.at * h ** 1.55, l.y, size, clamp((star ? 0.36 : 0.42) * l.bright) * (this.night ? 1 : star ? 0.28 : 0.6), LAMP[l.c], 1);
      }
    }
    stage.drawDots(this.dots, this.count);
  }
}

const pointX = (m: Man, w: World) => m.x + w["slide"](m.y);
