/// The snow and lights on the new-task page's logo, drawn on canvas in the
/// logo's own CSS px: the wordmark is a 120 × 40 box with the 466 × 96 SVG
/// fitted to its width, as `ChatInput` lays it out.

export const LOGO_W = 120;
export const LOGO_H = 40;
const K = LOGO_W / 466;
const TOP = (LOGO_H - 96 * K) / 2;

/// The front canvas reaches past the logo: up for snow and glow, down for snow falling off.
export const PAD = { x: 40, top: 26, bottom: 190 };
export const FRONT_W = LOGO_W + PAD.x * 2;
export const FRONT_H = LOGO_H + PAD.top + PAD.bottom;

/// `public/assets/dray-logo.svg`, a path per letter, left to right.
const LETTERS = [
  "M48.2787 0C49.9989 5.053e-08 51.3934 1.4046 51.3934 3.13726V8.78431C51.3934 17.4476 58.3661 24.4706 66.9672 24.4706H72.8852C74.6055 24.4706 76 25.8752 76 27.6078V68.3922C76 70.1248 74.6055 71.5294 72.8852 71.5294H66.9672C58.3661 71.5294 51.3934 78.5524 51.3934 87.2157V92.8627C51.3934 94.5954 49.9989 96 48.2787 96H0.155738C0.0697261 96 0 95.9298 0 95.8431V64.7843C0 64.6977 0.0697261 64.6275 0.155738 64.6275H29.2787C37.8798 64.6275 44.8525 57.6045 44.8525 48.9412V47.0588C44.8525 38.3955 37.8798 31.3726 29.2787 31.3726H0.155738C0.0697261 31.3726 0 31.3023 0 31.2157V0.156863C0 0.0702299 0.0697261 0 0.155738 0H48.2787Z",
  "M185 48.0973C185 54.9081 183.13 61.0378 179.391 66.4865C175.723 71.9351 170.438 76.2162 163.534 79.3297C156.703 82.4432 148.756 84 139.695 84H100V12H139.588C148.72 12 156.703 13.5568 163.534 16.6703C170.438 19.7189 175.723 24 179.391 29.5135C183.13 34.9622 185 41.1568 185 48.0973ZM141.098 69.6973C148.72 69.6973 154.941 67.8486 159.759 64.1514C164.577 60.3892 166.986 55.0378 166.986 48.0973C166.986 44.2054 165.835 40.6054 163.534 37.2973C161.305 33.9243 158.213 31.2649 154.258 29.3189C150.302 27.373 145.916 26.4 141.098 26.4H118.23V69.6973H141.098Z",
  "M263.573 84L241.47 60.7459H212.898V84H195V12H251.39C258.075 12 263.969 13.0054 269.072 15.0162C274.248 17.027 278.237 19.8487 281.04 23.4811C283.915 27.0487 285.353 31.2 285.353 35.9351V36.3243C285.353 42.4865 283.34 47.5784 279.315 51.6C275.362 55.6216 269.863 58.3135 262.819 59.6757L286 84H263.573ZM267.024 36.7135C267.024 33.0162 266.233 30.3243 264.652 28.6378C263.142 26.9514 261.201 25.9135 258.829 25.5243C256.457 25.1351 253.115 24.9405 248.802 24.9405C246.861 24.9405 245.208 24.973 243.842 25.0378C234.139 25.2324 223.824 25.3297 212.898 25.3297V47.8054H248.586H248.802C253.115 47.8054 256.457 47.6432 258.829 47.3189C261.201 46.9297 263.142 45.9568 264.652 44.4C266.233 42.7784 267.024 40.2162 267.024 36.7135Z",
  "M394 84H374.959L365.762 68.7243H315.238L306.041 84H287L330.384 12H350.616L394 84ZM340.554 26.7892L323.244 55.3946H357.756L340.554 26.7892Z",
  "M444.983 12H466L427.416 53.7405V84H407.477V53.8378L369 12H390.017L417.177 41.773L444.983 12Z",
];

/// Where a wire is pinned, in CSS px, and the size of what hangs on it.
type Strand = { pins: [number, number][]; sag: number; gap: number; size: number };

/// Across the logo: the mark's top corner, the D's and R's, the A's peak and
/// the Y's far arm.
const ON_LOGO: Strand = {
  pins: [
    [4, 7],
    [108, 17],
    [203, 17],
    [340, 17],
    [458, 17],
  ].map(([x, y]) => [x * K, TOP + y * K]),
  sag: 0.24,
  gap: 6.2,
  size: 1,
};

/// Across the page's top edge, a swag about every 130px, whatever its width.
/// The swags are a little uneven, as a wire hung by hand is.
function acrossTop(w: number): Strand {
  const n = Math.max(3, Math.round(w / 130));
  return {
    pins: Array.from({ length: n + 1 }, (_, i) => [
      i === 0 ? -2 : i === n ? w + 2 : (w * i) / n + Math.sin(i * 2.3) * 9,
      -0.5,
    ]),
    sag: 0.15,
    gap: 21,
    size: 2.1,
  };
}

/// The drift along the foot of the page: how deep each layer lies at its
/// deepest, and how far it shows. The far one is taller and fainter.
const BANKS = [
  { depth: 42, alpha: 0.5, seed: 1.7 },
  { depth: 30, alpha: 1, seed: 4.1 },
];

export type Palette = "classic" | "warm";
export const BULBS: Record<Palette, string[]> = {
  classic: ["#ff5a52", "#ffc14d", "#54cf7c", "#5a9dff"],
  warm: ["#ffc877"],
};

/// The hue a bulb throws, as [r, g, b].
const rgb = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)).join(" ");

/// Seeded, so a frozen moment draws the same every time.
function rng(seed: number) {
  let s = seed;
  return () => {
    s = (s + 0x6d2b79f5) | 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/// Columns of snow per CSS px.
const RES = 5;
const COLS = LOGO_W * RES;
/// Growth is worked out once in this many steps and read between them.
const STEPS = 40;
/// The deepest snow, on the flat tops, in px. The capitals are 18.5px tall.
const DEPTH = 4.6;

type Drift = { ground: Float32Array; steps: Float32Array[] };
let drifts: Drift[] | null = null;

/// Snow settling on the letters' own tops: it is laid down evenly, slides where
/// it is steeper than snow holds, and drops off an edge. So the flat tops
/// carry a cap, the A's sides stay bare and the Y's fork fills. A letter at a
/// time, or the gap between the A and the Y fills like a well.
function settle(): Drift[] {
  return (drifts ??= LETTERS.map(settleOn));
}

function settleOn(d: string, which: number): Drift {
  const c = document.createElement("canvas");
  c.width = COLS;
  c.height = LOGO_H * RES;
  const ctx = c.getContext("2d", { willReadFrequently: true })!;
  ctx.setTransform(K * RES, 0, 0, K * RES, 0, TOP * RES);
  ctx.fill(new Path2D(d));
  const px = ctx.getImageData(0, 0, c.width, c.height).data;
  const ground = new Float32Array(COLS).fill(-1);
  for (let x = 0; x < COLS; x++)
    for (let y = 0; y < c.height; y++)
      if (px[(y * COLS + x) * 4 + 3] > 127) {
        ground[x] = LOGO_H - y / RES;
        break;
      }
  const from = ground.findIndex((g) => g >= 0);
  const to = COLS - [...ground].reverse().findIndex((g) => g >= 0);
  const rand = rng(7 + which);
  const bumps = Array.from({ length: 5 }, () => [0.15 + rand() * 0.45, rand() * 6.3] as const);
  const lay = Float32Array.from({ length: COLS }, (_, i) => 1 + 0.09 * bumps.reduce((n, [f, p]) => n + Math.sin((i / RES) * f + p), 0));
  const hold = 0.95 / RES;
  const h = new Float32Array(COLS);
  const steps = [new Float32Array(COLS)];
  for (let s = 1; s <= STEPS; s++) {
    for (let i = from; i < to; i++) h[i] += (DEPTH / STEPS) * lay[i];
    for (let pass = 0; pass < 120; pass++)
      for (let j = from; j < to; j++) {
        const i = pass % 2 ? to - 1 - (j - from) : j;
        for (const n of [i - 1, i + 1]) {
          if (h[i] <= 0) break;
          const open = n < from || n >= to;
          const over = open ? h[i] : ground[i] + h[i] - ground[n] - h[n] - hold;
          if (over <= 0) continue;
          const move = Math.min(h[i], open ? h[i] : over / 2);
          h[i] -= move;
          if (!open) h[n] += move;
        }
      }
    // Rounded over at the shoulders, as snow is, rather than a cone's straight side.
    const cap = (DEPTH * s) / STEPS;
    const round = h.map((v) => cap * Math.sin((Math.min(1, v / cap / 1.05) * Math.PI) / 2) ** 0.85 + Math.max(0, v - cap * 1.05));
    const soft = new Float32Array(COLS);
    const R = 4;
    for (let i = from; i < to; i++) {
      let sum = 0;
      let n = 0;
      for (let at = Math.max(from, i - R); at <= Math.min(to - 1, i + R); at++) {
        if (Math.abs(ground[at] - ground[i]) > 1) continue;
        sum += round[at];
        n++;
      }
      soft[i] = sum / n;
    }
    steps.push(soft);
  }
  return { ground, steps };
}

type Flake = { x: number; y: number; r: number; v: number; sway: number; phase: number; a: number };
type Clump = { x: number; y: number; vx: number; vy: number; r: number; life: number; age: number; spin: number };

/// Seconds after the send that a letter lets its snow go.
const LOOSE = (which: number) => 0.06 + which * 0.028;

export type SceneOptions = {
  /// How deep the snow already is, 0 to 1.
  snow: number;
  /// Seconds from bare letters to full: four minutes in the app.
  fill?: number;
  palette?: Palette;
  /// Where the string hangs.
  lights?: "logo" | "top" | "none";
  /// Seen through a frosted pane: flakes out of focus, and no drift at the foot.
  pane?: boolean;
  /// Nothing falls: only what already lies on the logo, a little under white.
  quiet?: boolean;
  dark: () => boolean;
  /// The voice, 0 to 1, or null while not dictating.
  voice?: () => number | null;
};

export function drawGlow(ctx: CanvasRenderingContext2D, x: number, y: number, r: number, colour: string, a: number) {
  const g = ctx.createRadialGradient(x, y, 0, x, y, r);
  const c = rgb(colour);
  const top = Math.min(1, a);
  g.addColorStop(0, `rgb(${c} / ${top})`);
  g.addColorStop(0.35, `rgb(${c} / ${top * 0.42})`);
  g.addColorStop(1, `rgb(${c} / 0)`);
  ctx.fillStyle = g;
  ctx.fillRect(x - r, y - r, r * 2, r * 2);
}

/// One bulb hanging from its cap at `x`, `y`, turned `turn` radians from
/// straight down and lit from 0 to 1.
export function drawBulb(
  ctx: CanvasRenderingContext2D,
  o: { x: number; y: number; size: number; turn: number; colour: string; lit: number; alpha: number; dark: boolean },
) {
  ctx.save();
  ctx.translate(o.x, o.y);
  ctx.rotate(o.turn);
  ctx.scale(o.size, o.size);
  ctx.globalAlpha = o.alpha;
  ctx.fillStyle = o.dark ? "#59606b" : "#6d7580";
  ctx.fillRect(-0.5, -0.15, 1, 0.95);
  ctx.fillStyle = o.colour;
  ctx.globalAlpha = o.alpha * Math.min(1, 0.45 + o.lit * 0.7);
  ctx.beginPath();
  ctx.ellipse(0, 2.05, 1.15, 1.5, 0, 0, 7);
  ctx.fill();
  ctx.fillStyle = "#fff";
  ctx.globalAlpha = o.alpha * Math.min(0.95, o.lit * (o.dark ? 0.8 : 0.6));
  ctx.beginPath();
  ctx.ellipse(-0.25, 1.65, 0.42, 0.6, 0, 0, 7);
  ctx.fill();
  ctx.restore();
}

export class ChristmasScene {
  private t = 0;
  private snow: number;
  private rand = rng(42);
  private flakes: Flake[] = [];
  private clumps: Clump[] = [];
  private area = { w: 0, h: 0 };
  /// The composer's box, where the snow thins so nothing crosses the words.
  quiet: { x: number; y: number; w: number; h: number } | null = null;
  private shakeAt: number | null = null;
  private letters = LETTERS.map((d) => new Path2D(d));
  private cast = document.createElement("canvas");
  private soft: { dark: boolean; flake: HTMLCanvasElement } | null = null;
  private level = 0;
  private talking = 0;
  /// Recent voice, newest first at 60 a second, so it runs outward along the wire.
  private heard: number[] = [];
  private strand = ON_LOGO;
  private lamps: { span: number; at: number; colour: string; rate: number; phase: number }[] = [];

  constructor(private o: SceneOptions) {
    this.snow = o.snow;
    if (!o.lights || o.lights === "logo") this.hang(ON_LOGO);
  }

  private hang(strand: Strand) {
    this.strand = strand;
    this.lamps = [];
    const rand = rng(11);
    const colours = BULBS[this.o.palette ?? "classic"];
    let n = 0;
    for (let s = 0; s < strand.pins.length - 1; s++) {
      const count = Math.max(3, Math.round((strand.pins[s + 1][0] - strand.pins[s][0]) / strand.gap));
      for (let i = 0; i < count; i++)
        this.lamps.push({
          span: s,
          at: (i + 0.5) / count,
          colour: colours[n++ % colours.length],
          rate: 0.9 + rand() * 1.1,
          phase: rand() * 6.3,
        });
    }
  }

  /// The page the snow falls behind, in CSS px.
  resize(w: number, h: number) {
    if (w === this.area.w && h === this.area.h) return;
    this.area = { w, h };
    if (this.o.lights === "top") this.hang(acrossTop(w));
    const count = Math.round((w * h) / 7000);
    this.flakes = Array.from({ length: count }, () => this.flake(true));
  }

  private flake(anywhere: boolean): Flake {
    // Most are far off: small, slow and faint.
    const near = this.rand() ** 2.2;
    return {
      x: this.rand() * this.area.w,
      y: anywhere ? this.rand() * this.area.h : -6,
      r: 0.55 + near * 1.35,
      v: 11 + near * 20,
      sway: 4 + this.rand() * 9,
      phase: this.rand() * 6.3,
      a: 0.16 + near * 0.5,
    };
  }

  /// The message has been sent: everything on the letters comes loose.
  shake() {
    this.shakeAt = this.t;
    settle().forEach(({ ground }, which) => {
      const h = this.depth(which);
      for (let i = 0; i < COLS; i += 3) {
        if (ground[i] < 0 || h[i] < 0.25) continue;
        const layers = Math.max(1, Math.round(h[i] / 1));
        for (let l = 0; l < layers; l++) {
          const x = i / RES;
          this.clumps.push({
            x: x + (this.rand() - 0.5) * 1.5,
            y: LOGO_H - ground[i] - (h[i] * (l + 0.5)) / layers,
            vx: (this.rand() - 0.5) * 46 + (x - LOGO_W / 2) * 0.14,
            vy: -10 - this.rand() * 46,
            r: 0.3 + this.rand() ** 2.4 * 1.15,
            life: 0.75 + this.rand() * 0.8,
            // Left to right, as the shake runs through the word.
            age: -LOOSE(which) - this.rand() * 0.07,
            spin: this.rand() * 6.3,
          });
        }
      }
    });
  }

  /// Letters bare again, for the next new task.
  reset(snow: number) {
    this.shakeAt = null;
    this.snow = snow;
    this.clumps = [];
  }

  /// Runs `seconds` on in fixed steps, to land on one moment.
  skip(seconds: number) {
    for (let s = 0; s < seconds - 1e-6; s += 1 / 60) this.step(1 / 60);
  }

  step(dt: number) {
    this.t += dt;
    if (this.shakeAt === null) this.snow = Math.min(1, this.snow + dt / (this.o.fill ?? 240));

    // Over the page they only twinkle; the voice is the composer's.
    const v = this.o.lights === "top" ? null : (this.o.voice?.() ?? null);
    const target = v ?? 0;
    // AgentBeam's own rise and fall, so the wire and the beam breathe together.
    this.level += (target - this.level) * (target > this.level ? 0.5 : 0.08);
    this.talking += ((v === null ? 0 : 1) - this.talking) * 0.06;
    this.heard.unshift(this.level);
    this.heard.length = Math.min(this.heard.length, 40);

    const wind = Math.sin(this.t * 0.13) * 5;
    for (let i = 0; i < this.flakes.length; i++) {
      const f = this.flakes[i];
      f.y += f.v * dt;
      f.x += (wind + Math.cos(this.t * 0.7 + f.phase) * f.sway * 0.5) * dt;
      if (f.y > this.area.h - (this.o.pane ? -8 : this.bank(1, f.x)) + 2) this.flakes[i] = this.flake(false);
      if (f.x < -6) f.x = this.area.w + 5;
      if (f.x > this.area.w + 6) f.x = -5;
    }
    for (const c of this.clumps) {
      c.age += dt;
      if (c.age < 0) continue;
      c.vy += 330 * dt;
      // Powder is caught by the air sooner than a lump.
      const drag = 1 - (2.6 / (0.5 + c.r)) * dt;
      c.vx *= drag;
      c.vy *= drag;
      c.x += c.vx * dt;
      c.y += c.vy * dt;
    }
    this.clumps = this.clumps.filter((c) => c.age < c.life);
  }

  /// One flake out of focus, painted once and stamped: a gradient a flake a
  /// frame was most of what the falling snow cost.
  private blur(): HTMLCanvasElement {
    const dark = this.o.dark();
    if (this.soft?.dark === dark) return this.soft.flake;
    const flake = document.createElement("canvas");
    flake.width = flake.height = 48;
    const c = flake.getContext("2d")!;
    const g = c.createRadialGradient(24, 24, 0, 24, 24, 24);
    const ink = dark ? "196 218 240" : "143 166 200";
    g.addColorStop(0, `rgb(${ink} / 0.5)`);
    g.addColorStop(0.5, `rgb(${ink} / 0.3)`);
    g.addColorStop(1, `rgb(${ink} / 0)`);
    c.fillStyle = g;
    c.fillRect(0, 0, 48, 48);
    this.soft = { dark, flake };
    return flake;
  }

  /// Nothing over the logo is moving, so it needs no redraw.
  resting() {
    return !this.lamps.length && this.shakeAt === null && this.snow === 1;
  }

  private depth(which: number): Float32Array {
    const { steps } = settle()[which];
    const at = this.snow * STEPS;
    const i = Math.min(STEPS - 1, Math.floor(at));
    const f = at - i;
    return steps[i].map((v, c) => v + (steps[i + 1][c] - v) * f);
  }

  /// The falling snow, behind everything on the page.
  drawBack(ctx: CanvasRenderingContext2D, scale: number) {
    const { w, h } = this.area;
    ctx.setTransform(scale, 0, 0, scale, 0, 0);
    ctx.clearRect(0, 0, w, h);
    const gone = this.shakeAt === null ? 1 : Math.max(0, 1 - (this.t - this.shakeAt) / 0.7);
    if (!gone) return;
    ctx.fillStyle = this.o.dark() ? "#e9f0ff" : "#8fa6c8";
    const dim = this.o.dark() ? 1 : 0.8;
    for (const f of this.o.quiet ? [] : this.flakes) {
      // In from the top; it lands on the bank at the foot.
      const edge = Math.min(1, f.y / 60);
      if (edge <= 0) continue;
      const x = f.x + Math.sin(this.t * 0.7 + f.phase) * f.sway;
      const q = this.quiet;
      const off = q ? Math.hypot(Math.max(q.x - x, 0, x - q.x - q.w), Math.max(q.y - f.y, 0, f.y - q.y - q.h)) : 99;
      ctx.globalAlpha = f.a * edge * gone * dim * Math.min(1, 0.3 + (off / 36) * 0.7);
      if (this.o.pane) {
        const r = f.r * 4.2;
        ctx.drawImage(this.blur(), x - r, f.y - r, r * 2, r * 2);
        continue;
      }
      ctx.beginPath();
      ctx.arc(x, f.y, f.r, 0, 7);
      ctx.fill();
    }
    ctx.globalAlpha = 1;
    if (!this.o.pane) this.drawBanks(ctx, gone);
    if (this.o.lights === "top") {
      const since = this.shakeAt === null ? null : this.t - this.shakeAt;
      this.drawWire(ctx, this.o.dark(), this.lampsNow(since), gone, since);
    }
  }

  /// How deep the drift lies at `x`: long low swells, deeper toward the
  /// sides, filling at the pace of the letters.
  private bank(layer: number, x: number) {
    const { depth, seed } = BANKS[layer];
    const swell = 0.5 + 0.2 * Math.sin(x / 97 + seed) + 0.13 * Math.sin(x / 41 + seed * 3) + 0.05 * Math.sin(x / 17 + seed * 5);
    const side = Math.abs(x / Math.max(1, this.area.w) - 0.5) * 2;
    return depth * (swell * 0.8 + side ** 3 * 0.35) * this.snow ** 0.8;
  }

  private drawBanks(ctx: CanvasRenderingContext2D, gone: number) {
    const { w, h } = this.area;
    const dark = this.o.dark();
    BANKS.forEach(({ depth, alpha }, layer) => {
      const fill = ctx.createLinearGradient(0, h - depth, 0, h);
      if (dark) {
        fill.addColorStop(0, layer ? "#f3f7ff" : "#8799bd");
        fill.addColorStop(1, layer ? "#b9c6de" : "#5f7094");
      } else {
        fill.addColorStop(0, "#e6edf7");
        fill.addColorStop(1, "#c3d0e4");
      }
      ctx.fillStyle = fill;
      ctx.globalAlpha = alpha * gone;
      ctx.beginPath();
      ctx.moveTo(0, h + 1);
      // It sinks away under the task that opens over it.
      for (let x = 0; x <= w + 3; x += 3) ctx.lineTo(x, h - this.bank(layer, x) * (0.4 + 0.6 * gone));
      ctx.lineTo(w + 3, h + 1);
      ctx.closePath();
      ctx.fill();
    });
    ctx.globalAlpha = 1;
  }

  /// Snow, lights and what falls off, over the logo.
  drawFront(ctx: CanvasRenderingContext2D, scale: number, ghost = false) {
    const dark = this.o.dark();
    const since = this.shakeAt === null ? null : this.t - this.shakeAt;
    ctx.setTransform(scale, 0, 0, scale, 0, 0);
    ctx.clearRect(0, 0, FRONT_W, FRONT_H);
    ctx.translate(PAD.x, PAD.top);

    // The word and its lights go as the task opens; the snow outlives them.
    const word = since === null ? 1 : Math.min(1, Math.max(0, 1 - (since - 0.34) / 0.36));
    const rattle = (i: number) => {
      if (since === null) return { x: 0, y: 0 };
      const s = since - i * 0.028;
      if (s < 0) return { x: 0, y: 0 };
      const swing = Math.exp(-s / 0.13);
      return { x: Math.sin(s * 62) * 2.1 * swing, y: -Math.abs(Math.sin(s * 48)) * 1.3 * swing };
    };

    if (word > 0) {
      if (ghost || since !== null) {
        ctx.save();
        ctx.fillStyle = dark ? "#fff" : "#000";
        ctx.globalAlpha = 0.1 * word;
        this.letters.forEach((p, i) => {
          const r = rattle(i);
          ctx.save();
          ctx.translate(r.x, TOP + r.y);
          ctx.scale(K, K);
          ctx.fill(p);
          ctx.restore();
        });
        ctx.restore();
      }
      const lamps = this.lamps.length && this.o.lights !== "top" ? this.lampsNow(since) : null;
      if (lamps) this.drawCast(ctx, scale, lamps, word);
      this.drawSnow(ctx, dark, (i) => (since === null ? { x: 0, y: 0 } : since < LOOSE(i) + 0.03 ? rattle(i) : null));
      if (lamps) this.drawWire(ctx, dark, lamps, word, since);
    }

    ctx.fillStyle = dark ? "#f4f8ff" : "#c2cfe3";
    for (const c of this.clumps) {
      if (c.age < 0) continue;
      ctx.globalAlpha = Math.min(1, (1 - c.age / c.life) * 1.5) * 0.92;
      ctx.beginPath();
      ctx.ellipse(c.x, c.y, c.r * 1.1, c.r * 0.92, c.spin + c.age * 2, 0, 7);
      ctx.fill();
    }
    // The finest of it hangs a moment where each letter was.
    if (since !== null)
      this.letters.forEach((_, i) => {
        const s = since - LOOSE(i);
        if (s <= 0 || s > 0.9) return;
        const x = [10, 36, 62, 87.5, 107.5][i];
        const r = 8 + s * 16;
        const g = ctx.createRadialGradient(x, TOP + 4 + s * 16, 0, x, TOP + 4 + s * 16, r);
        const c = dark ? "232 240 255" : "163 182 210";
        g.addColorStop(0, `rgb(${c} / ${0.2 * Math.min(1, s * 9) * (1 - s / 0.9)})`);
        g.addColorStop(1, `rgb(${c} / 0)`);
        ctx.globalAlpha = 1;
        ctx.fillStyle = g;
        ctx.fillRect(x - r, TOP + 4 + s * 16 - r, r * 2, r * 2);
      });
    ctx.globalAlpha = 1;
  }

  /// Each bulb's place and brightness now.
  private lampsNow(since: number | null) {
    const swing = since === null ? 0 : Math.sin(since * 21) * 3.4 * Math.exp(-since / 0.28);
    const { pins } = this.strand;
    const mid = (pins[0][0] + pins[pins.length - 1][0]) / 2;
    const half = Math.max(1, pins[pins.length - 1][0] - mid);
    return this.lamps.map((l) => {
      const p = this.wire(l.span, l.at, swing);
      // Slow and shallow, each on its own time.
      const wave = 0.5 + 0.5 * Math.sin(this.t * l.rate + l.phase);
      const rest = 0.5 + 0.34 * wave * wave;
      // The voice leaves the middle and reaches the ends a quarter second later.
      const late = Math.min(39, Math.round((Math.abs(p.x - mid) / half) * 15));
      const heard = this.heard[late] ?? 0;
      const lit = rest * (1 - this.talking) + (0.34 + 0.08 * wave + heard * 0.62) * this.talking;
      return { ...l, ...p, lit, glow: 1 + heard * this.talking * 0.75, boost: 1 + heard * this.talking * 0.4 };
    });
  }

  private wire(span: number, at: number, swing = 0) {
    const { pins, sag, size } = this.strand;
    const [a, b] = [pins[span], pins[span + 1]];
    const x = a[0] + (b[0] - a[0]) * at;
    const hang = 4 * at * (1 - at);
    const air = Math.sin(this.t * 0.55 + span * 1.7) * 0.35 * size;
    const y = a[1] + (b[1] - a[1]) * at + hang * ((b[0] - a[0]) * sag + swing * 0.35);
    return { x: x + hang * (air + swing), y };
  }

  /// The bulbs' colour falling on the letters behind them and the snow above.
  private drawCast(ctx: CanvasRenderingContext2D, scale: number, lamps: ReturnType<ChristmasScene["lampsNow"]>, word: number) {
    const c = this.cast;
    if (c.width !== Math.ceil(LOGO_W * scale) || c.height !== Math.ceil(LOGO_H * scale)) {
      c.width = Math.ceil(LOGO_W * scale);
      c.height = Math.ceil(LOGO_H * scale);
    }
    const g = c.getContext("2d")!;
    g.setTransform(scale, 0, 0, scale, 0, 0);
    g.globalCompositeOperation = "source-over";
    g.clearRect(0, 0, LOGO_W, LOGO_H);
    for (const l of lamps) this.glow(g, l.x, l.y + 2, 8.5 * l.glow, l.colour, 0.42 * l.lit * l.boost);
    g.globalCompositeOperation = "destination-in";
    g.save();
    g.translate(0, TOP);
    g.scale(K, K);
    const all = new Path2D();
    for (const p of this.letters) all.addPath(p);
    g.fill(all);
    g.restore();
    ctx.save();
    ctx.globalAlpha = word;
    ctx.drawImage(c, 0, 0, LOGO_W, LOGO_H);
    ctx.restore();
  }

  private glow(ctx: CanvasRenderingContext2D, x: number, y: number, r: number, colour: string, a: number) {
    drawGlow(ctx, x, y, r, colour, a);
  }

  /// `at` is where a letter's snow sits off its rest, or null once it has let go.
  private drawSnow(ctx: CanvasRenderingContext2D, dark: boolean, at: (which: number) => { x: number; y: number } | null) {
    const fill = ctx.createLinearGradient(0, TOP - DEPTH, 0, TOP + 12);
    if (dark) {
      fill.addColorStop(0, "#ffffff");
      fill.addColorStop(1, "#cfdcf3");
    } else {
      // White on a white page, so it is its own shade that draws it.
      fill.addColorStop(0, "#eaf0f8");
      fill.addColorStop(0.35, "#d5dfee");
      fill.addColorStop(1, "#b4c3da");
    }
    ctx.save();
    if (this.o.quiet) ctx.globalAlpha = 0.85;
    ctx.fillStyle = fill;
    settle().forEach(({ ground }, which) => {
      const off = at(which);
      if (!off) return;
      const h = this.depth(which);
      ctx.save();
      ctx.translate(off.x, off.y);
      let from = -1;
      for (let i = 0; i <= COLS; i++) {
        const on = i < COLS && ground[i] >= 0 && h[i] > 0.1;
        if (on && from < 0) from = i;
        if (on || from < 0) continue;
        ctx.beginPath();
        ctx.moveTo(from / RES, LOGO_H - ground[from] + 0.25);
        for (let c = from; c < i; c++) ctx.lineTo((c + 0.5) / RES, LOGO_H - ground[c] - h[c]);
        for (let c = i - 1; c >= from; c--) ctx.lineTo((c + 0.5) / RES, LOGO_H - ground[c] + 0.3);
        ctx.closePath();
        ctx.fill();
        from = -1;
      }
      ctx.restore();
    });
    ctx.restore();
  }

  private drawWire(
    ctx: CanvasRenderingContext2D,
    dark: boolean,
    lamps: ReturnType<ChristmasScene["lampsNow"]>,
    word: number,
    since: number | null,
  ) {
    const swing = since === null ? 0 : Math.sin(since * 21) * 3.4 * Math.exp(-since / 0.28);
    ctx.save();
    ctx.globalAlpha = word;
    ctx.beginPath();
    const z = this.strand.size;
    for (let s = 0; s < this.strand.pins.length - 1; s++)
      for (let i = 0; i <= 16; i++) {
        const p = this.wire(s, i / 16, swing);
        if (s === 0 && i === 0) ctx.moveTo(p.x, p.y);
        else ctx.lineTo(p.x, p.y);
      }
    ctx.strokeStyle = dark ? "rgb(255 255 255 / 0.3)" : "rgb(0 0 0 / 0.34)";
    ctx.lineWidth = 0.5 + (z - 1) * 0.3;
    ctx.stroke();
    if (dark) ctx.globalCompositeOperation = "lighter";
    for (const l of lamps)
      this.glow(ctx, l.x, l.y + 2 * z, 6.5 * z * l.glow, l.colour, (dark ? 0.46 : 0.42) * l.lit * l.boost * word);
    ctx.globalCompositeOperation = "source-over";
    for (const l of lamps) drawBulb(ctx, { ...l, size: z, turn: 0, alpha: word, dark });
    ctx.restore();
  }
}

/// A made-up voice as a linear microphone peak, the unit `transcription_level`
/// answers in: phrases with a breath between them, syllables on top.
export function fakePeak(ms = performance.now()): number {
  const t = ms / 1000;
  const phrase = Math.max(0, Math.sin(t * 1.15) + 0.7) / 1.7;
  const syllable = 0.5 + 0.5 * Math.sin(t * 10.5 + Math.sin(t * 3.1) * 2.2);
  const db = -50 + 38 * phrase ** 0.4 * (0.5 + 0.5 * syllable);
  return 10 ** (db / 20);
}
