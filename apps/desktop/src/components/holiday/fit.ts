/// A box on the page, in CSS px from its top left.
export type Box = { x: number; y: number; w: number; h: number };

/// The scene is 2600 × 320 CSS px, seen square on. Its left half is pinned to
/// the page's left and its right half to the right, and the two lie at the same
/// height wherever they meet, so it fits any width.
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
