import atlas from "./atlas.json";
import { type Box, WIDE } from "./fit";

const GLOW = ["255 74 60", "255 186 84", "70 226 110", "84 140 255", "255 92 170", "255 190 96"];
const STAR = 5;
/// Nearer than this a flake hangs in front of the picture, else behind it.
const FRONT = 0.25;

/// Across and down the page as fractions of it, and how close it is.
export type Flake = { x: number; y: number; near: number };

/// The same flakes in the same places each time, and more on a bigger page.
export function flakes(w: number, h: number): Flake[] {
  let seed = 91;
  const rand = () => ((seed = (Math.imul(seed, 1103515245) + 12345) >>> 0) >>> 8) / 16777216;
  // Most are far off: small and faint.
  return Array.from({ length: Math.round((w * h) / 6200) }, () => ({ near: rand() ** 2.2, x: rand(), y: rand() }));
}

function blur(ctx: CanvasRenderingContext2D, rgb: string, stops: [number, number][], x: number, y: number, r: number, alpha: number) {
  const g = ctx.createRadialGradient(x, y, 0, x, y, r);
  for (const [at, a] of stops) g.addColorStop(at, `rgb(${rgb} / ${a * alpha})`);
  ctx.fillStyle = g;
  ctx.fillRect(x - r, y - r, r * 2, r * 2);
}

/// How much shows at a spot: a sixth of it behind the words, all well clear.
function clear(words: Box | null, x: number, y: number) {
  if (!words) return 1;
  const dx = Math.max(words.x - x, 0, x - words.x - words.w);
  const dy = Math.max(words.y - y, 0, y - words.y - words.h);
  return 0.16 + 0.84 * Math.min(1, Math.hypot(dx, dy) / 46);
}

type Page = { w: number; h: number; k: number; night: boolean; words: Box | null };

/// The flakes in front of the picture, or those behind it.
export function drawFlakes(ctx: CanvasRenderingContext2D, all: Flake[], front: boolean, { w, h, k, night, words }: Page) {
  for (const p of all) {
    if (p.near > FRONT !== front) continue;
    const [x, y] = [p.x * w, p.y * (h - (front ? 35 : 79) * k)];
    const alpha = (0.34 + p.near * 0.5) * Math.min(1, y / 70) * clear(words, x, y);
    blur(ctx, night ? "236 243 255" : "164 186 214", [[0, 1], [0.42, 0.86], [0.72, 0.26], [1, 0]], x, y, 1.1 + p.near * 2.6, alpha);
  }
}

/// The glow about each lamp on the two lit trees.
export function drawLamps(ctx: CanvasRenderingContext2D, { w, h, k, night, words }: Page) {
  for (const [lx, ly, c] of atlas.lamps) {
    const [x, y] = [lx < WIDE / 2 ? lx * k : w - (WIDE - lx) * k, h - ly * k];
    const star = c === STAR;
    const alpha = (star ? 0.42 : 0.44) * (night ? 1 : 0.7) * clear(words, x, y);
    blur(ctx, GLOW[c], [[0, 1], [0.25, 0.36], [1, 0]], x, y, (star ? 40 : 11) * k, alpha);
  }
}
