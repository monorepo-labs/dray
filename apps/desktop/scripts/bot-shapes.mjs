#!/usr/bin/env node
// Writes src/lib/botShapes.ts: the SVG path of every bot face's body, in a
// 100-unit box. Run `node scripts/bot-shapes.mjs` from apps/desktop after a
// change here. The output is plain path strings so iOS, Android and the island
// can copy them as they are.
//
// Lobed shapes are a union of circles traced as a polar outline from the
// centre, its notches softened by a moving average, then fitted with
// Catmull-Rom curves. Convex shapes are a rounded hull of circles, traced the
// same way along the outward normal.

import { writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const TAU = Math.PI * 2;
const SAMPLES = 720;

/// Far edge of a ray from (cx, cy) at angle t through a circle, or 0 if it misses.
function rayHit(cx, cy, t, { x, y, r }) {
  const dx = Math.cos(t);
  const dy = Math.sin(t);
  const ox = cx - x;
  const oy = cy - y;
  const b = ox * dx + oy * dy;
  const c = ox * ox + oy * oy - r * r;
  const disc = b * b - c;
  return disc < 0 ? 0 : -b + Math.sqrt(disc);
}

/// Outline of a union of circles, as radii from (cx, cy) at even angles.
function union(circles, cx, cy, soften) {
  const radii = [];
  for (let i = 0; i < SAMPLES; i++) {
    const t = (i / SAMPLES) * TAU;
    radii.push(Math.max(...circles.map((c) => rayHit(cx, cy, t, c))));
  }
  const smooth = movingAverage(radii, soften);
  return smooth.map((r, i) => {
    const t = (i / SAMPLES) * TAU;
    return [cx + r * Math.cos(t), cy + r * Math.sin(t)];
  });
}

/// Rounded convex hull of circles, traced along the outward normal.
function hull(circles) {
  const points = [];
  for (let i = 0; i < SAMPLES; i++) {
    const t = (i / SAMPLES) * TAU;
    const nx = Math.cos(t);
    const ny = Math.sin(t);
    let best = circles[0];
    let bestDot = -Infinity;
    for (const c of circles) {
      const d = c.x * nx + c.y * ny + c.r;
      if (d > bestDot) {
        bestDot = d;
        best = c;
      }
    }
    points.push([best.x + best.r * nx, best.y + best.r * ny]);
  }
  return points;
}

function movingAverage(values, window) {
  if (window <= 1) return values;
  const half = Math.floor(window / 2);
  return values.map((_, i) => {
    let sum = 0;
    for (let k = -half; k <= half; k++) sum += values[(i + k + values.length) % values.length];
    return sum / (2 * half + 1);
  });
}

/// Polar outline r(t) = inner + (outer - inner) * lobe(t), `points` lobes, the first straight up.
function star(points, inner, outer, sharpness, soften) {
  const radii = [];
  for (let i = 0; i < SAMPLES; i++) {
    const t = (i / SAMPLES) * TAU;
    const c = (1 + Math.cos(points * (t + Math.PI / 2))) / 2;
    radii.push(inner + (outer - inner) * Math.pow(c, sharpness));
  }
  return movingAverage(radii, soften).map((r, i) => {
    const t = (i / SAMPLES) * TAU;
    return [50 + r * Math.cos(t), 50 + r * Math.sin(t)];
  });
}

/// Fits a closed Catmull-Rom curve through every `step`th point, as cubic Béziers.
function toPath(points, step) {
  const pts = points.filter((_, i) => i % step === 0);
  const n = pts.length;
  const f = (v) => (Math.round(v * 10) / 10).toString();
  let d = `M${f(pts[0][0])} ${f(pts[0][1])}`;
  for (let i = 0; i < n; i++) {
    const p0 = pts[(i - 1 + n) % n];
    const p1 = pts[i];
    const p2 = pts[(i + 1) % n];
    const p3 = pts[(i + 2) % n];
    const c1 = [p1[0] + (p2[0] - p0[0]) / 6, p1[1] + (p2[1] - p0[1]) / 6];
    const c2 = [p2[0] - (p3[0] - p1[0]) / 6, p2[1] - (p3[1] - p1[1]) / 6];
    d += `C${f(c1[0])} ${f(c1[1])} ${f(c2[0])} ${f(c2[1])} ${f(p2[0])} ${f(p2[1])}`;
  }
  return `${d}Z`;
}

const around = (n, dist, r, cx = 50, cy = 50, start = -90) =>
  Array.from({ length: n }, (_, i) => {
    const t = ((start + (360 / n) * i) * Math.PI) / 180;
    return { x: cx + dist * Math.cos(t), y: cy + dist * Math.sin(t), r };
  });

const shapes = {
  // The circle and the boxes are exact, so written out by hand.
  round: "M50 6A44 44 0 1 1 50 94A44 44 0 1 1 50 6Z",
  boxy: "M28 9H72A19 19 0 0 1 91 28V72A19 19 0 0 1 72 91H28A19 19 0 0 1 9 72V28A19 19 0 0 1 28 9Z",
  capsule: "M36 20H64A30 30 0 0 1 64 80H36A30 30 0 0 1 36 20Z",
  // A heart: two round lobes over a softened point, drawn by hand.
  organic:
    "M50 24C53 16 60 10 69 10C82 10 93 21 92 37C91 61 63 79 54 87C51.7 89 48.3 89 46 87C37 79 9 61 8 37C7 21 18 10 31 10C40 10 47 16 50 24Z",
  // Four fat points with curved-in sides.
  nub: toPath(star(4, 29, 46, 1.3, 31), 15),
  // Puffs over a flat-ish base.
  cloud: toPath(
    union(
      [
        { x: 24, y: 60, r: 19 },
        { x: 38, y: 38, r: 22 },
        { x: 64, y: 36, r: 21 },
        { x: 78, y: 58, r: 18 },
        { x: 40, y: 70, r: 19 },
        { x: 62, y: 70, r: 19 },
        { x: 50, y: 56, r: 24 },
      ],
      50,
      54,
      25,
    ),
    12,
  ),
  // Six round petals: the hexagon.
  hexagon: toPath(union([...around(6, 29, 17), { x: 50, y: 50, r: 26 }], 50, 50, 21), 12),
  // Six rounded rays: the sun.
  sun: toPath(star(6, 31, 46, 0.75, 25), 10),
  // Point up, every corner well rounded.
  triangle: toPath(
    hull([
      { x: 50, y: 24, r: 17 },
      { x: 24, y: 72, r: 17 },
      { x: 76, y: 72, r: 17 },
    ]),
    12,
  ),
  // Four round lobes in a square: the clover. A shape Blobatar never had.
  clover: toPath(
    union(
      [
        { x: 31, y: 31, r: 22 },
        { x: 69, y: 31, r: 22 },
        { x: 31, y: 69, r: 22 },
        { x: 69, y: 69, r: 22 },
        { x: 50, y: 50, r: 18 },
      ],
      50,
      50,
      17,
    ),
    12,
  ),
};

const body = Object.entries(shapes)
  .map(([name, d]) => `  ${name}:\n    "${d}",`)
  .join("\n");

const out = `// Generated by scripts/bot-shapes.mjs. Edit that, then rerun it.

/// Every bot face's body as an SVG path in a 100-unit box, keyed by the shape
/// name a bot stores.
export const SHAPE_PATHS = {
${body}
} as const;
`;

writeFileSync(fileURLToPath(new URL("../src/lib/botShapes.ts", import.meta.url)), out);
console.log(Object.fromEntries(Object.entries(shapes).map(([k, v]) => [k, v.length])));
