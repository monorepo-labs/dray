import { flatContext } from "./flat";

/// The snow lying on the new-task page's logo, in the logo's own CSS px: the
/// wordmark is a 120 × 40 box with the 466 × 96 SVG fitted to its width, as
/// `ChatInput` lays it out.

const LOGO_W = 120;
const LOGO_H = 40;
const K = LOGO_W / 466;
const TOP = (LOGO_H - 96 * K) / 2;

/// The canvas reaches this far past the logo on every side: the snow stands
/// above the letters.
export const PAD = 6;
export const SNOW_W = LOGO_W + PAD * 2;
export const SNOW_H = LOGO_H + PAD * 2;

/// `public/assets/dray-logo.svg`, a path per letter, left to right.
const LETTERS = [
  "M48.2787 0C49.9989 5.053e-08 51.3934 1.4046 51.3934 3.13726V8.78431C51.3934 17.4476 58.3661 24.4706 66.9672 24.4706H72.8852C74.6055 24.4706 76 25.8752 76 27.6078V68.3922C76 70.1248 74.6055 71.5294 72.8852 71.5294H66.9672C58.3661 71.5294 51.3934 78.5524 51.3934 87.2157V92.8627C51.3934 94.5954 49.9989 96 48.2787 96H0.155738C0.0697261 96 0 95.9298 0 95.8431V64.7843C0 64.6977 0.0697261 64.6275 0.155738 64.6275H29.2787C37.8798 64.6275 44.8525 57.6045 44.8525 48.9412V47.0588C44.8525 38.3955 37.8798 31.3726 29.2787 31.3726H0.155738C0.0697261 31.3726 0 31.3023 0 31.2157V0.156863C0 0.0702299 0.0697261 0 0.155738 0H48.2787Z",
  "M185 48.0973C185 54.9081 183.13 61.0378 179.391 66.4865C175.723 71.9351 170.438 76.2162 163.534 79.3297C156.703 82.4432 148.756 84 139.695 84H100V12H139.588C148.72 12 156.703 13.5568 163.534 16.6703C170.438 19.7189 175.723 24 179.391 29.5135C183.13 34.9622 185 41.1568 185 48.0973ZM141.098 69.6973C148.72 69.6973 154.941 67.8486 159.759 64.1514C164.577 60.3892 166.986 55.0378 166.986 48.0973C166.986 44.2054 165.835 40.6054 163.534 37.2973C161.305 33.9243 158.213 31.2649 154.258 29.3189C150.302 27.373 145.916 26.4 141.098 26.4H118.23V69.6973H141.098Z",
  "M263.573 84L241.47 60.7459H212.898V84H195V12H251.39C258.075 12 263.969 13.0054 269.072 15.0162C274.248 17.027 278.237 19.8487 281.04 23.4811C283.915 27.0487 285.353 31.2 285.353 35.9351V36.3243C285.353 42.4865 283.34 47.5784 279.315 51.6C275.362 55.6216 269.863 58.3135 262.819 59.6757L286 84H263.573ZM267.024 36.7135C267.024 33.0162 266.233 30.3243 264.652 28.6378C263.142 26.9514 261.201 25.9135 258.829 25.5243C256.457 25.1351 253.115 24.9405 248.802 24.9405C246.861 24.9405 245.208 24.973 243.842 25.0378C234.139 25.2324 223.824 25.3297 212.898 25.3297V47.8054H248.586H248.802C253.115 47.8054 256.457 47.6432 258.829 47.3189C261.201 46.9297 263.142 45.9568 264.652 44.4C266.233 42.7784 267.024 40.2162 267.024 36.7135Z",
  "M394 84H374.959L365.762 68.7243H315.238L306.041 84H287L330.384 12H350.616L394 84ZM340.554 26.7892L323.244 55.3946H357.756L340.554 26.7892Z",
  "M444.983 12H466L427.416 53.7405V84H407.477V53.8378L369 12H390.017L417.177 41.773L444.983 12Z",
];

/// Seeded, so it lies the same every time.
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
let settling: Promise<void> | null = null;

/// Snow settling on the letters' own tops: it is laid down evenly, slides where
/// it is steeper than snow holds, and drops off an edge. So the flat tops
/// carry a cap, the A's sides stay bare and the Y's fork fills. A letter at a
/// time, or the gap between the A and the Y fills like a well.
///
/// Worked out once, with a breath between the letters so typing never waits.
export function settle(): Promise<void> {
  return (settling ??= (async () => {
    const done: Drift[] = [];
    for (const [which, d] of LETTERS.entries()) {
      await new Promise((go) => setTimeout(go, 12));
      done.push(settleOn(d, which));
    }
    drifts = done;
  })());
}
/// Whether the snow can be drawn now, or `settle` has yet to finish.
export const settled = () => drifts !== null;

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

/// Draws the snow as deep as `snow`, 0 to 1.
export function drawLogoSnow(canvas: HTMLCanvasElement, snow: number, dark: boolean, scale: number) {
  if (!drifts) return;
  const ctx = flatContext(canvas);
  ctx.setTransform(scale, 0, 0, scale, 0, 0);
  ctx.clearRect(0, 0, SNOW_W, SNOW_H);
  ctx.translate(PAD, PAD);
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
  ctx.fillStyle = fill;
  ctx.globalAlpha = 0.85;
  const at = Math.min(1, snow) * STEPS;
  const step = Math.min(STEPS - 1, Math.floor(at));
  for (const { ground, steps } of drifts) {
    const h = steps[step].map((v, c) => v + (steps[step + 1][c] - v) * (at - step));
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
  }
}
