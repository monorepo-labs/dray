/// The winter scene in ordered dots, all on one grid counted from the page's
/// bottom left, so the picture, the falling snow and the frost share it.

type Lamp = { x: number; y: number; c: number[]; star: boolean };

/// Where a cell stands in the 8 × 8 Bayer order, 0 to 1. The frost's shader has
/// the same sum.
export function bayer(x: number, y: number) {
  const two = (a: number, b: number) => (a / 2 + b * b * 0.75) % 1;
  const f = Math.floor;
  return ((two(f(x / 4) % 2, f(y / 4) % 2) / 4 + two(f(x / 2) % 2, f(y / 2) % 2)) / 4 + two(x % 2, y % 2)) + 1 / 128;
}

/// The half ink: the tone it stands for, and its colour.
const MID = 0.4;
const HALF = { dark: [84, 99, 126], light: [164, 175, 192] };
/// Too few cells for the picture's own star to survive as one.
const STAR = ["....#....", "....#....", "...###...", "#########", ".#######.", "..#####..", "..##.##..", ".##...##.", ".#.....#."];

export const INK = { dark: [222, 232, 246], light: [58, 72, 92] };

const pictures = new Map<string, Promise<HTMLImageElement>>();
export function picture(src: string) {
  if (!pictures.has(src))
    pictures.set(src, new Promise((done, fail) => {
      const img = new Image();
      img.onload = () => done(img);
      img.onerror = fail;
      img.src = src;
    }));
  return pictures.get(src)!;
}

/// The mean of the square around every cell.
function blur(v: Float32Array, cols: number, rows: number, r: number) {
  const sum = new Float64Array((cols + 1) * (rows + 1));
  for (let y = 0; y < rows; y++)
    for (let x = 0, run = 0; x < cols; x++) {
      run += v[y * cols + x];
      sum[(y + 1) * (cols + 1) + x + 1] = sum[y * (cols + 1) + x + 1] + run;
    }
  return v.map((_, i) => {
    const [x, y] = [i % cols, Math.floor(i / cols)];
    const [a, b, c, d] = [Math.max(0, x - r), Math.max(0, y - r), Math.min(cols, x + r + 1), Math.min(rows, y + r + 1)];
    const at = (p: number, q: number) => sum[q * (cols + 1) + p];
    return (at(c, d) - at(a, d) - at(c, b) + at(a, b)) / ((c - a) * (d - b));
  });
}

const clamp = (n: number) => Math.min(1, Math.max(0, n));

export class Dots {
  private cols: number;
  private rows: number;
  private px: Uint8ClampedArray;
  private much: Float32Array;
  private out: ImageData;
  private star = new Set<number>();
  private near: { cell: number; by: [number, number][] }[] = [];
  private ctx: CanvasRenderingContext2D;

  constructor(canvas: HTMLCanvasElement, private img: HTMLImageElement, view: { w: number; high: number; k: number; seam: number; fade: number; wide: number }, private lamps: Lamp[], cell: number, private night: boolean) {
    const { w, high, k, seam, fade, wide } = view;
    this.cols = canvas.width = Math.ceil(w / cell);
    this.rows = canvas.height = Math.ceil(high / cell);
    this.ctx = canvas.getContext("2d")!;
    this.out = this.ctx.createImageData(this.cols, this.rows);
    const sheet = () => {
      const c = document.createElement("canvas");
      c.width = this.cols;
      c.height = this.rows;
      const x = c.getContext("2d", { willReadFrequently: true })!;
      x.imageSmoothingQuality = "high";
      x.setTransform(1 / cell, 0, 0, 1 / cell, 0, this.rows - high / cell);
      return x;
    };
    const [left, right] = [sheet(), sheet()];
    left.beginPath();
    left.rect(0, 0, seam + fade / 2, high);
    left.clip();
    left.drawImage(this.img, 0, 0, wide * k, high);
    right.drawImage(this.img, w - wide * k, 0, wide * k, high);
    right.globalCompositeOperation = "destination-in";
    const g = right.createLinearGradient(seam - fade / 2, 0, seam + fade / 2, 0);
    g.addColorStop(0, "transparent");
    g.addColorStop(1, "#000");
    right.fillStyle = g;
    right.fillRect(0, 0, w, high);
    const all = sheet();
    all.setTransform(1, 0, 0, 1, 0, 0);
    all.drawImage(left.canvas, 0, 0);
    all.drawImage(right.canvas, 0, 0);
    this.px = all.getImageData(0, 0, this.cols, this.rows).data;

    // Few tones survive the dots, so shape is pushed first: drifts by the wide
    // blur, eyes, buttons and boughs by the narrow one.
    const page = night ? 0.1 : 1;
    const lum = new Float32Array(this.cols * this.rows);
    for (let i = 0; i < lum.length; i++) {
      const [r, g, b, a] = [0, 1, 2, 3].map((q) => this.px[i * 4 + q] / 255);
      lum[i] = (0.3 * r + 0.55 * g + 0.15 * b) * a + page * (1 - a);
    }
    const [tight, wide1] = [blur(lum, this.cols, this.rows, 2), blur(lum, this.cols, this.rows, 16)];
    this.much = lum.map((v, i) => {
      const l = v + (v - tight[i]) * 1.1 + (v - wide1[i]) * (night ? 0.55 : 0.9);
      return (night ? clamp((l - 0.12) / 0.74) : clamp((0.93 - l) / 0.8)) * (this.px[i * 4 + 3] / 255);
    });

    const lit = new Map<number, [number, number][]>();
    lamps.forEach((l, n) => {
      const r = ((l.star ? 34 : 9) * k) / cell;
      const [cx, cy] = [l.x / cell, this.rows - l.y / cell];
      if (l.star)
        STAR.forEach((row, j) => [...row].forEach((on, i) => {
          if (on === "#") this.star.add((Math.round(cy) - 4 + j) * this.cols + Math.round(cx) - 4 + i);
        }));
      for (let y = Math.max(0, Math.floor(cy - r)); y <= Math.min(this.rows - 1, cy + r); y++)
        for (let x = Math.max(0, Math.floor(cx - r)); x <= Math.min(this.cols - 1, cx + r); x++) {
          const d = Math.hypot(x + 0.5 - cx, y + 0.5 - cy) / r;
          if (d >= 1) continue;
          const i = y * this.cols + x;
          if (!lit.has(i)) lit.set(i, []);
          lit.get(i)!.push([n, (1 - d) ** 2]);
        }
    });
    this.near = [...lit].map(([i, by]) => ({ cell: i, by }));
    for (let i = 0; i < this.cols * this.rows; i++) this.dot(i, 0, null);
  }

  /// One cell: ink or nothing. Only what is truly coloured keeps its colour.
  private dot(i: number, glow: number, hue: number[] | null) {
    const p = i * 4;
    const { px, out, night } = this;
    const a = px[p + 3] / 255;
    const [r, g, b] = [px[p], px[p + 1], px[p + 2]];
    const [x, y] = [i % this.cols, this.rows - 1 - Math.floor(i / this.cols)];
    const max = Math.max(r, g, b);
    const strong = max > 0 ? (max - Math.min(r, g, b)) / max : 0;
    let ink = night ? INK.dark : INK.light;
    let much = this.much[i];
    let tones = true;
    // Cloth, carrot and star. Night's own blue is not a colour here.
    if (a > 0.5 && strong > (g === max ? 0.22 : 0.42) && max > (night ? 66 : 120) && b !== max) {
      ink = [r, g, b].map((v) => Math.min(255, (v / max) * (night ? 245 : 225)));
      much = night ? clamp(0.3 + (max / 255) * 0.9) : 0.9;
      tones = false;
    }
    if (hue && glow > 0.1) {
      ink = hue;
      much = Math.max(much, glow);
      tones = false;
    }
    if (this.star.has(i)) [ink, much, tones] = [night ? [255, 214, 128] : [240, 172, 58], 2, false];
    // None, half and full ink, dithered between whichever two it lies between.
    const step = tones ? (much < MID ? { of: much / MID, lo: 0, hi: MID } : { of: (much - MID) / (1 - MID), lo: MID, hi: 1 }) : { of: much, lo: 0, hi: 1 };
    const v = step.of > bayer(x, y) ? step.hi : step.lo;
    if (v === MID) ink = night ? HALF.dark : HALF.light;
    out.data[p] = ink[0];
    out.data[p + 1] = ink[1];
    out.data[p + 2] = ink[2];
    out.data[p + 3] = v ? 255 : 0;
  }

  /// `shine` says how bright each lamp is now, 0 to 1.
  draw(shine: (n: number) => number) {
    for (const { cell, by } of this.near) {
      let [glow, top] = [0, 0];
      let hue: number[] | null = null;
      for (const [n, near] of by) {
        const v = near * shine(n) * (this.lamps[n].star ? 0.34 : 1.5);
        glow += v;
        if (v > top) [top, hue] = [v, this.lamps[n].c];
      }
      this.dot(cell, clamp(glow), hue);
    }
    this.ctx.putImageData(this.out, 0, 0);
  }
}
