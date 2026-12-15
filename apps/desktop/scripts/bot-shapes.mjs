#!/usr/bin/env node
// Writes src/lib/botShapes.ts: every bot face's body as an SVG path in a
// 100-unit box, and where its eyes sit. Run `node scripts/bot-shapes.mjs` from
// apps/desktop after a change here; it needs ffmpeg and the network.
//
// Most outlines are traced from Yogesh's front-view references (#2034): the
// body is the red, the two holes in it are the eyes. A trace is a polar
// outline from the body's centre, folded into its symmetry, then fitted with
// Catmull-Rom curves. Every body is then sized to fill the box the same way,
// its longer side FIT units, and the eyes are one size everywhere, in the
// round reference's proportion to its body. The output is plain strings so
// iOS, Android and the island can copy it as it is.

import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const REF = "https://img.drayhq.com/";

/// `fold`: "mirror" for left-right symmetry, or a number for that many equal
/// lobes, each mirrored too; `first` is the first lobe's angle, in degrees
/// from straight right, so a tilted drawing comes out upright.
const TRACED = {
  cloud: { ref: "d8e708a374e5a37c21bbb5ddeacfdaa3", fold: "mirror", points: 72 },
  nub: { ref: "8a55db15b77836adc481bafef9c8418a", fold: 4, first: -90, points: 72 },
  hexagon: { ref: "f5b4e06d8a6bb7113991e169b1b71ec6", fold: 6, first: -90, points: 72 },
  triangle: { ref: "ef1a0bdd6339c0a92e253a3cebb6ba99", fold: "mirror", points: 60 },
  clover: { ref: "e8a595d5f5c01089f41c3e636ef7246d", fold: 4, first: -45, points: 72 },
};
/// Measured, then drawn exactly: the round and capsule references are a
/// circle and a stadium.
const MEASURED = {
  round: "b379208738920fe0cdc7a81beff24e52",
  capsule: "e0ffb7c6a89cf7510ae9887453221e1f",
};

const SAMPLES = 720;
const TAU = Math.PI * 2;
/// Every body's longer side, in the box: room left for the breath to grow it.
const FIT = 92;

async function load(id) {
  const png = Buffer.from(await (await fetch(`${REF}${id}.png`)).arrayBuffer());
  const w = png.readUInt32BE(16);
  const h = png.readUInt32BE(20);
  const raw = execFileSync("ffmpeg", ["-loglevel", "error", "-i", "pipe:0", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], {
    input: png,
    maxBuffer: 1 << 26,
  });
  return { w, h, raw };
}

function neighbours(p, w, h) {
  const x = p % w;
  const out = [];
  if (x > 0) out.push(p - 1);
  if (x < w - 1) out.push(p + 1);
  if (p >= w) out.push(p - w);
  if (p < w * (h - 1)) out.push(p + w);
  return out;
}

/// The body (largest red patch) with its holes filled, and the two eyes.
function measure({ w, h, raw }) {
  const red = (p) => raw[p * 3] > 140 && raw[p * 3 + 1] < 120 && raw[p * 3 + 2] < 120;
  const seen = new Uint8Array(w * h);
  let body = [];
  for (let s = 0; s < w * h; s++) {
    if (seen[s] || !red(s)) continue;
    const patch = [];
    const stack = [s];
    seen[s] = 1;
    while (stack.length) {
      const p = stack.pop();
      patch.push(p);
      for (const q of neighbours(p, w, h)) {
        if (!seen[q] && red(q)) {
          seen[q] = 1;
          stack.push(q);
        }
      }
    }
    if (patch.length > body.length) body = patch;
  }
  const inBody = new Uint8Array(w * h);
  for (const p of body) inBody[p] = 1;
  const outside = new Uint8Array(w * h);
  const stack = [];
  for (let x = 0; x < w; x++) stack.push(x, (h - 1) * w + x);
  for (let y = 0; y < h; y++) stack.push(y * w, y * w + w - 1);
  while (stack.length) {
    const p = stack.pop();
    if (outside[p] || inBody[p]) continue;
    outside[p] = 1;
    stack.push(...neighbours(p, w, h));
  }
  const filled = (x, y) => x >= 0 && y >= 0 && x < w && y < h && !outside[Math.floor(y) * w + Math.floor(x)];
  let [x0, x1, y0, y1, sx, sy, n] = [w, 0, h, 0, 0, 0, 0];
  const holes = [];
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      if (outside[y * w + x]) continue;
      [x0, x1, y0, y1] = [Math.min(x0, x), Math.max(x1, x + 1), Math.min(y0, y), Math.max(y1, y + 1)];
      sx += x + 0.5;
      sy += y + 0.5;
      n++;
      if (!inBody[y * w + x]) holes.push([x, y]);
    }
  }
  const mid = (x0 + x1) / 2;
  const eyes = [holes.filter(([x]) => x < mid), holes.filter(([x]) => x >= mid)].map((pts) => ({
    x0: Math.min(...pts.map((p) => p[0])),
    x1: Math.max(...pts.map((p) => p[0])) + 1,
    y0: Math.min(...pts.map((p) => p[1])),
    y1: Math.max(...pts.map((p) => p[1])) + 1,
  }));
  return { filled, box: { x0, x1, y0, y1 }, centre: [sx / n, sy / n], eyes };
}

/// Outermost edge of the body along each of SAMPLES rays from `c`, angle 0 pointing right.
function polar({ filled }, [cx, cy]) {
  return Array.from({ length: SAMPLES }, (_, i) => {
    const t = (i / SAMPLES) * TAU;
    let edge = 0;
    for (let r = 0; r < 2000; r += 0.25) {
      if (filled(cx + r * Math.cos(t), cy + r * Math.sin(t))) edge = r;
      else if (r > edge + 40) break;
    }
    return edge;
  });
}

const at = (radii, i) => radii[((Math.round(i) % SAMPLES) + SAMPLES) % SAMPLES];

/// Equal lobes, each mirrored about its own axis, the first centred on
/// `first` (a sample index). Every lobe is lined up on its own peak before
/// they are averaged: a hand-drawn star's arms are not evenly spaced, and
/// averaging them at even angles blurred them thin.
function foldLobes(radii, lobes, first) {
  const period = SAMPLES / lobes;
  const broad = smooth(radii, 31);
  const peaks = [];
  const candidates = broad
    .map((r, i) => [r, i])
    .filter(([r, i]) => r >= at(broad, i - 1) && r >= at(broad, i + 1))
    .sort((a, b) => b[0] - a[0]);
  for (const [, i] of candidates) {
    const apart = (p) => Math.min(Math.abs(p - i), SAMPLES - Math.abs(p - i)) > period * 0.6;
    if (peaks.every(apart)) peaks.push(i);
    if (peaks.length === lobes) break;
  }
  const half = period / 2;
  const lobe = Array.from({ length: period }, (_, j) => {
    const off = j - half;
    let sum = 0;
    for (const p of peaks) sum += at(radii, p + off) + at(radii, p - off);
    return sum / (2 * peaks.length);
  });
  return Array.from({ length: SAMPLES }, (_, i) => lobe[(((i - first + half) % period) + period) % period]);
}

/// Left-right symmetry about the vertical through the centre.
const mirror = (radii) => radii.map((r, i) => (r + at(radii, SAMPLES / 2 - i)) / 2);

/// A light smooth to take the pixel steps out of the trace.
function smooth(radii, window = 5) {
  const half = Math.floor(window / 2);
  return radii.map((_, i) => {
    let sum = 0;
    for (let k = -half; k <= half; k++) sum += at(radii, i + k);
    return sum / window;
  });
}

const r1 = (v) => Math.round(v * 10) / 10;

/// A closed Catmull-Rom curve through `pts`, as cubic Béziers.
function toPath(pts) {
  const n = pts.length;
  let d = `M${r1(pts[0][0])} ${r1(pts[0][1])}`;
  for (let i = 0; i < n; i++) {
    const [p0, p1, p2, p3] = [-1, 0, 1, 2].map((k) => pts[(i + k + n) % n]);
    d +=
      `C${r1(p1[0] + (p2[0] - p0[0]) / 6)} ${r1(p1[1] + (p2[1] - p0[1]) / 6)}` +
      ` ${r1(p2[0] - (p3[0] - p1[0]) / 6)} ${r1(p2[1] - (p3[1] - p1[1]) / 6)} ${r1(p2[0])} ${r1(p2[1])}`;
  }
  return `${d}Z`;
}

const eyeHeight = (m) => (m.eyes[0].y1 - m.eyes[0].y0 + m.eyes[1].y1 - m.eyes[1].y0) / 2;
const eyeWidth = (m) => (m.eyes[0].x1 - m.eyes[0].x0 + m.eyes[1].x1 - m.eyes[1].x0) / 2;
const eyeGap = (m) => m.eyes[1].x0 - m.eyes[0].x1;
const eyeMid = (m) => (m.eyes[0].y0 + m.eyes[0].y1 + m.eyes[1].y0 + m.eyes[1].y1) / 4;

const traced = {};
const ratios = [];
for (const [name, spec] of Object.entries(TRACED)) {
  const m = measure(await load(spec.ref));
  const unit = 1 / eyeHeight(m);
  ratios.push([eyeWidth(m) * unit, eyeGap(m) * unit]);
  // A mirror folds about the face's own axis, the line between the eyes.
  const centre = spec.fold === "mirror" ? [(m.eyes[0].x0 + m.eyes[1].x1) / 2, m.centre[1]] : m.centre;
  let radii = smooth(polar(m, centre));
  radii = spec.fold === "mirror" ? mirror(radii) : foldLobes(radii, spec.fold, (((spec.first + 360) % 360) / 360) * SAMPLES);
  const pts = radii.map((r, i) => {
    const t = (i / SAMPLES) * TAU;
    return [r * Math.cos(t) * unit, r * Math.sin(t) * unit];
  });
  traced[name] = { pts, eyeY: (eyeMid(m) - centre[1]) * unit, step: SAMPLES / spec.points };
}

const measured = {};
for (const [name, id] of Object.entries(MEASURED)) {
  const m = measure(await load(id));
  const unit = 1 / eyeHeight(m);
  ratios.push([eyeWidth(m) * unit, eyeGap(m) * unit]);
  measured[name] = {
    w: (m.box.x1 - m.box.x0) * unit,
    h: (m.box.y1 - m.box.y0) * unit,
    eyeY: (eyeMid(m) - (m.box.y0 + m.box.y1) / 2) * unit,
  };
}

/// Sizes points to fill the box: longer side FIT, centred on their bounds.
/// `at` maps a point, `y` maps a height alone, for an eye.
function fit(pts, side = FIT) {
  const [xs, ys] = [pts.map((p) => p[0]), pts.map((p) => p[1])];
  const [cx, cy] = [(Math.max(...xs) + Math.min(...xs)) / 2, (Math.max(...ys) + Math.min(...ys)) / 2];
  const k = side / Math.max(Math.max(...xs) - Math.min(...xs), Math.max(...ys) - Math.min(...ys));
  return { at: ([x, y]) => [50 + (x - cx) * k, 50 + (y - cy) * k], y: (y) => r1(50 + (y - cy) * k) };
}

const shapes = {};
const eyes = {};
for (const [name, { pts, eyeY, step }] of Object.entries(traced)) {
  const f = fit(pts);
  shapes[name] = toPath(pts.filter((_, i) => i % Math.round(step) === 0).map(f.at));
  eyes[name] = f.y(eyeY);
}
{
  const { w, eyeY } = measured.round;
  const r = FIT / 2;
  shapes.round = `M50 ${50 - r}A${r} ${r} 0 1 1 50 ${50 + r}A${r} ${r} 0 1 1 50 ${50 - r}Z`;
  eyes.round = r1(50 + (eyeY * FIT) / w);
}
{
  // Wide, so it matches by width and stands shorter than the rest.
  const { w, h, eyeY } = measured.capsule;
  const k = FIT / w;
  const hh = r1((h * k) / 2);
  const [left, right, top, bottom] = [r1(50 - FIT / 2 + hh), r1(50 + FIT / 2 - hh), r1(50 - hh), r1(50 + hh)];
  shapes.capsule = `M${left} ${top}H${right}A${hh} ${hh} 0 0 1 ${right} ${bottom}H${left}A${hh} ${hh} 0 0 1 ${left} ${top}Z`;
  eyes.capsule = r1(50 + eyeY * k);
}
{
  // No reference: a rounded square, drawn a tenth smaller than FIT, since a
  // square that fills the box reads larger than the round one beside it.
  const half = (FIT * 0.9) / 2;
  const [lo, hi, k] = [r1(50 - half), r1(50 + half), r1(half * 0.42)];
  shapes.boxy =
    `M${r1(lo + k)} ${lo}H${r1(hi - k)}A${k} ${k} 0 0 1 ${hi} ${r1(lo + k)}V${r1(hi - k)}` +
    `A${k} ${k} 0 0 1 ${r1(hi - k)} ${hi}H${r1(lo + k)}A${k} ${k} 0 0 1 ${lo} ${r1(hi - k)}V${r1(lo + k)}` +
    `A${k} ${k} 0 0 1 ${r1(lo + k)} ${lo}Z`;
  eyes.boxy = eyes.round;
}
{
  // No reference: a ghost drawn by hand, a domed head over three round hem
  // lobes, the notches between them softened by small arcs. Tall, so it
  // matches by height. Drawn in a 68 by 81 frame, then sized.
  const k = FIT / 81;
  const X = (x) => r1(50 + (x - 50) * k);
  const Y = (y) => r1(50 + (y - 50.5) * k);
  const R = (r) => r1(r * k);
  shapes.ghost =
    `M${X(16)} ${Y(82)}V${Y(44)}A${R(34)} ${R(34)} 0 0 1 ${X(84)} ${Y(44)}V${Y(82)}` +
    `A${R(9)} ${R(9)} 0 0 1 ${X(66)} ${Y(82)}A${R(3.5)} ${R(3.5)} 0 0 0 ${X(59)} ${Y(82)}` +
    `A${R(9)} ${R(9)} 0 0 1 ${X(41)} ${Y(82)}A${R(3.5)} ${R(3.5)} 0 0 0 ${X(34)} ${Y(82)}` +
    `A${R(9)} ${R(9)} 0 0 1 ${X(16)} ${Y(82)}Z`;
  eyes.ghost = Y(47);
}
{
  // Our own brain, in the proportions of Yogesh's reference: about 1.4 times
  // as wide as tall, ten big round lumps spaced so the dips between them read
  // (spacing about 1.6 lumps' radius), smaller along the flatter underside,
  // and a short thick drip just right of centre.
  const body = { x: 50, y: 49, rx: 33, top: 22, under: 19 };
  const bumps = Array.from({ length: 10 }, (_, i) => {
    const t = (i / 10 + 0.25) * TAU;
    const below = Math.sin(t) > 0.3;
    const x = body.x + body.rx * Math.cos(t);
    const y = body.y + (Math.sin(t) > 0 ? body.under : body.top) * Math.sin(t);
    return [x, y, below ? 11 : 12.5];
  });
  const stem = { x: 57, top: 68, bottom: 81.5, r: 4.5 };
  // The core stays inside the lumps' centres, so it never fills a dip.
  const inBody = (x, y) => {
    const ry = (y > body.y ? body.under : body.top) * 0.9;
    return ((x - body.x) / (body.rx * 0.9)) ** 2 + ((y - body.y) / ry) ** 2 <= 1;
  };
  const filled = (x, y) =>
    inBody(x, y) ||
    bumps.some(([cx, cy, r]) => (x - cx) ** 2 + (y - cy) ** 2 <= r * r) ||
    (Math.abs(x - stem.x) <= stem.r && y >= stem.top && y <= stem.bottom) ||
    (x - stem.x) ** 2 + (y - stem.bottom) ** 2 <= (stem.r + 0.5) ** 2;
  const centre = [50, 50];
  const radii = smooth(polar({ filled }, centre), 5);
  const pts = radii.map((r, i) => {
    const t = (i / SAMPLES) * TAU;
    return [centre[0] + r * Math.cos(t), centre[1] + r * Math.sin(t)];
  });
  const f = fit(pts);
  shapes.brain = toPath(pts.filter((_, i) => i % 6 === 0).map(f.at));
  eyes.brain = f.y(47);
}

const mean = (i) => ratios.reduce((s, r) => s + r[i], 0) / ratios.length;
const eye = FIT / measured.round.w;

/// Each face's eyes against the round's, sized by eye to the room the body
/// gives them where they sit: the star's narrow middle, the triangle's
/// shoulders and the brain's lumps take smaller ones, so no face reads as all
/// eyes. Checked side by side on bot-faces.html.
const EYE_SCALE = {
  round: 1,
  boxy: 1,
  capsule: 0.9,
  nub: 0.72,
  cloud: 0.9,
  hexagon: 0.84,
  triangle: 0.8,
  clover: 0.88,
  ghost: 0.9,
  brain: 0.84,
};
const ORDER = ["round", "boxy", "capsule", "nub", "cloud", "hexagon", "triangle", "clover", "ghost", "brain"];
const out = `// Generated by scripts/bot-shapes.mjs. Edit that, then rerun it.

/// Every bot face's body as an SVG path in a 100-unit box, keyed by the shape
/// name a bot stores.
export const SHAPE_PATHS = {
${ORDER.map((n) => `  ${n}:\n    "${shapes[n]}",`).join("\n")}
} as const;

/// Each face's eyes: two tall pills, close together, \`centre\` how far down
/// the box they sit. Sized per shape to the room its body gives them.
export const EYES: Record<keyof typeof SHAPE_PATHS, { width: number; height: number; gap: number; centre: number }> = {
${ORDER.map((n) => {
  const k = eye * EYE_SCALE[n];
  return `  ${n}: { width: ${r1(k * mean(0))}, height: ${r1(k)}, gap: ${r1(k * mean(1))}, centre: ${eyes[n]} },`;
}).join("\n")}
};
`;

writeFileSync(fileURLToPath(new URL("../src/lib/botShapes.ts", import.meta.url)), out);
console.log({ eye: r1(eye), eyes });
