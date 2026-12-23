import { useEffect, useState, useRef } from "react";

/// Three ways to light the page. `edge`: the page's own hairline is the wire.
/// `strand`: a few glass bulbs hung across the top. `curtain`: threads of tiny
/// lights let down from the top edge, parted over the words.
export type Take = "edge" | "strand" | "curtain";

type Rgb = [number, number, number];
type Page = { x: number; y: number; w: number; h: number; tab: number };
/// Draws one frame in window CSS px. `t` is in seconds.
type Paint = (ctx: CanvasRenderingContext2D, t: number, dark: boolean) => void;

function rng(seed: number) {
  let s = seed;
  return () => {
    s = (s + 0x6d2b79f5) | 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const css = ([r, g, b]: Rgb, a = 1) => `rgb(${r} ${g} ${b} / ${a})`;
const mix = (a: Rgb, b: Rgb, k: number) => a.map((v, i) => Math.round(v + (b[i] - v) * k)) as Rgb;
const WHITE: Rgb = [255, 255, 255];
const CANDLE: Rgb = [255, 196, 120];

/// Slow, shallow, and never two together.
const twinkle = (t: number, rate: number, phase: number) => {
  const w = 0.5 + 0.5 * Math.sin(t * rate + phase);
  return 0.72 + 0.28 * w * w;
};

function halo(ctx: CanvasRenderingContext2D, x: number, y: number, r: number, c: Rgb, a: number) {
  const g = ctx.createRadialGradient(x, y, 0, x, y, r);
  // Falls off the way light does, not in a straight line, or it reads as a disc.
  for (const [at, k] of [[0, 1], [0.12, 0.62], [0.3, 0.27], [0.55, 0.08], [1, 0]]) g.addColorStop(at, css(c, a * k));
  ctx.fillStyle = g;
  ctx.fillRect(x - r, y - r, r * 2, r * 2);
}

function edge(p: Page): Paint {
  const R = 10;
  const x = p.x + 0.5;
  const top = 2.5;
  const foot = p.y + p.h - 0.5;
  // Along the tab's top, round it, down the side, round the foot: the outline
  // the app already draws, with a dimmer end each way.
  const pts: [number, number][] = [];
  for (let i = p.x + 150; i > x + R; i -= 2) pts.push([i, top]);
  for (let a = 0; a <= 1; a += 0.1) pts.push([x + R - R * Math.sin((a * Math.PI) / 2), top + R - R * Math.cos((a * Math.PI) / 2)]);
  for (let y = top + R; y < foot - R; y += 2) pts.push([x, y]);
  for (let a = 0; a <= 1; a += 0.1) pts.push([x + R - R * Math.cos((a * Math.PI) / 2), foot - R + R * Math.sin((a * Math.PI) / 2)]);
  for (let i = x + R; i < p.x + 340; i += 2) pts.push([i, foot]);
  const run = [0];
  for (let i = 1; i < pts.length; i++) run.push(run[i - 1] + Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1]));
  const all = run[run.length - 1];
  const ends = (s: number) => Math.min(1, s / 130, (all - s) / 280) ** 1.3;
  const rand = rng(4);
  const lamps: { x: number; y: number; s: number; rate: number; phase: number; k: number }[] = [];
  const n = Math.round(all / 54);
  for (let i = 1, j = 0; i < n; i++) {
    const s = (all * i) / n;
    while (run[j] < s) j++;
    lamps.push({ x: pts[j][0], y: pts[j][1], s, rate: 0.5 + rand() * 0.6, phase: rand() * 6.3, k: ends(s) });
  }
  return (ctx, t, dark) => {
    const c = dark ? CANDLE : ([238, 176, 72] as Rgb);
    const lit = lamps.map((l) => l.k * twinkle(t, l.rate, l.phase));
    // What falls on the page, and none on the sidebar: the light is inside.
    ctx.save();
    ctx.beginPath();
    ctx.roundRect(p.x, 2, 1000, foot - 2, R);
    ctx.clip();
    lamps.forEach((l, i) => halo(ctx, l.x, l.y, 74, c, (dark ? 0.15 : 0.12) * lit[i]));
    ctx.restore();
    // The hairline brightens toward each light.
    ctx.lineWidth = 1;
    for (let i = 1; i < pts.length; i++) {
      let a = 0;
      for (let j = 0; j < lamps.length; j++) {
        const d = Math.abs(lamps[j].s - run[i]);
        if (d < 30) a += lit[j] * Math.exp(-d / 9);
      }
      a = 0.1 * ends(run[i]) + a * 0.75;
      if (a < 0.01) continue;
      ctx.strokeStyle = css(c, Math.min(1, a));
      ctx.beginPath();
      ctx.moveTo(...pts[i - 1]);
      ctx.lineTo(...pts[i]);
      ctx.stroke();
    }
    lamps.forEach((l, i) => {
      halo(ctx, l.x, l.y, 9, c, 0.55 * lit[i]);
      ctx.fillStyle = css(dark ? mix(c, WHITE, 0.72) : mix(c, WHITE, 0.1), Math.min(1, lit[i] * 1.15));
      ctx.beginPath();
      ctx.arc(l.x, l.y, 1.5, 0, 7);
      ctx.fill();
    });
  };
}

const GLASS: Rgb[] = [
  [214, 68, 62],
  [246, 190, 104],
  [66, 148, 100],
  [246, 190, 104],
];

function bulb(ctx: CanvasRenderingContext2D, colour: Rgb, lit: number, dark: boolean) {
  const cap = ctx.createLinearGradient(-2.6, 0, 2.6, 0);
  cap.addColorStop(0, dark ? "#2a2f2c" : "#3f4843");
  cap.addColorStop(0.35, dark ? "#59615c" : "#6d7771");
  cap.addColorStop(1, dark ? "#1f2321" : "#333b36");
  ctx.fillStyle = cap;
  ctx.beginPath();
  ctx.roundRect(-2.6, -1.2, 5.2, 5.4, 1);
  ctx.fill();

  const glass = new Path2D("M-2.3 4C-3.6 5.6 -4.7 7.4 -4.7 9.8C-4.7 13.4 -2 16.6 0 19C2 16.6 4.7 13.4 4.7 9.8C4.7 7.4 3.6 5.6 2.3 4Z");
  const g = ctx.createRadialGradient(-0.4, 9.2, 0.4, 0, 10, 9);
  g.addColorStop(0, css(mix(colour, [255, 244, 220], 0.45 + 0.4 * lit)));
  g.addColorStop(0.32, css(mix(colour, [255, 236, 200], 0.28 * lit)));
  g.addColorStop(0.72, css(colour));
  g.addColorStop(1, css(mix(colour, [20, 10, 10], 0.34)));
  ctx.fillStyle = g;
  ctx.fill(glass);
  // The window it hangs in, caught down one shoulder.
  ctx.strokeStyle = "rgb(255 255 255 / 0.42)";
  ctx.lineWidth = 0.8;
  ctx.lineCap = "round";
  ctx.beginPath();
  ctx.moveTo(-2.9, 11.6);
  ctx.quadraticCurveTo(-3.7, 9.2, -2.3, 6.9);
  ctx.stroke();
}

function strand(p: Page): Paint {
  const y = p.y + 0.5;
  const from = p.tab + 22;
  const to = p.x + p.w - 14;
  const wide = to - from;
  const cuts = wide > 640 ? [0, 0.37, 0.72, 1] : [0, 0.55, 1];
  const rand = rng(8);
  const swags = cuts.slice(1).map((c, i) => {
    const [a, b] = [from + cuts[i] * wide, from + c * wide];
    return { a, b, sag: (b - a) * (0.115 + 0.02 * ((i + 1) % 2)), phase: i * 2.1 };
  });
  let n = 0;
  const lamps = swags.flatMap((s, si) => {
    const count = Math.max(2, Math.round((s.b - s.a) / 62));
    return Array.from({ length: count }, (_, i) => ({
      si,
      at: (i + 0.5) / count + (rand() - 0.5) * 0.02,
      colour: GLASS[n++ % GLASS.length],
      lean: (rand() - 0.5) * 0.16,
      rate: 0.45 + rand() * 0.5,
      phase: rand() * 6.3,
    }));
  });
  return (ctx, t, dark) => {
    const on = (si: number, u: number) => {
      const s = swags[si];
      const hang = 4 * u * (1 - u);
      return [s.a + (s.b - s.a) * u + hang * Math.sin(t * 0.5 + s.phase) * 0.9, y + hang * s.sag] as const;
    };
    const now = lamps.map((l) => ({ ...l, xy: on(l.si, l.at), lit: twinkle(t, l.rate, l.phase) }));
    for (const l of now) halo(ctx, l.xy[0], l.xy[1] + 11, 46, l.colour, (dark ? 0.2 : 0.16) * l.lit);
    ctx.lineCap = "round";
    ctx.strokeStyle = dark ? "#454d48" : "#59635d";
    ctx.lineWidth = 1.2;
    ctx.beginPath();
    swags.forEach((_, si) => {
      for (let i = 0; i <= 40; i++) (i ? ctx.lineTo : ctx.moveTo).call(ctx, ...on(si, i / 40));
    });
    ctx.stroke();
    // Tacked to the edge, where a hook would be.
    ctx.fillStyle = dark ? "#8b948e" : "#59635d";
    for (const x of [from, ...swags.map((s) => s.b)]) {
      ctx.beginPath();
      ctx.arc(x, y, 1.5, 0, 7);
      ctx.fill();
    }
    for (const l of now) {
      ctx.save();
      ctx.translate(l.xy[0], l.xy[1]);
      ctx.rotate(l.lean + Math.sin(t * 0.7 + l.phase) * 0.02);
      bulb(ctx, l.colour, l.lit, dark);
      ctx.restore();
    }
  };
}

function curtain(p: Page): Paint {
  const rand = rng(21);
  const mid = p.x + p.w * 0.5;
  const threads: { x: number; long: number; phase: number; lamps: { y: number; r: number; rate: number; phase: number }[] }[] = [];
  for (let x = p.x + 18; x < p.x + p.w - 10; x += 22 + rand() * 5) {
    // Parted like a curtain: long at the sides, short over the logo and the words.
    const u = Math.min(1, Math.abs(x - mid) / (p.w / 2));
    const want = (40 + 26 * u * u + 200 * Math.max(0, (u - 0.7) / 0.3) ** 1.7) * (0.84 + rand() * 0.32);
    const lamps: { y: number; r: number; rate: number; phase: number }[] = [];
    for (let y = 6 + rand() * 8; y < want || lamps.length < 3; y += 11 + rand() * 4) lamps.push({ y, r: 0.75 + rand() * 0.4, rate: 0.5 + rand() * 0.9, phase: rand() * 6.3 });
    // It ends on its last light.
    const long = lamps[lamps.length - 1].y;
    threads.push({ x, long, phase: rand() * 6.3, lamps });
  }
  return (ctx, t, dark) => {
    const c = dark ? CANDLE : ([226, 156, 48] as Rgb);
    for (const s of threads) {
      const sway = Math.sin(t * 0.45 + s.phase + s.x / 160) * 1.4;
      const at = (y: number) => s.x + sway * (y / 160) ** 1.4;
      // In from nothing: under the tab there is no edge for a thread to start at.
      const thread = ctx.createLinearGradient(0, p.y, 0, p.y + 12);
      thread.addColorStop(0, dark ? css(CANDLE, 0) : "rgb(120 84 40 / 0)");
      thread.addColorStop(1, dark ? css(CANDLE, 0.14) : "rgb(120 84 40 / 0.22)");
      ctx.strokeStyle = thread;
      ctx.lineWidth = 0.6;
      ctx.beginPath();
      ctx.moveTo(s.x, p.y);
      ctx.quadraticCurveTo(s.x, p.y + s.long * 0.6, at(s.long), p.y + s.long);
      ctx.stroke();
      for (const l of s.lamps) {
        const lit = twinkle(t, l.rate, l.phase) ** 1.6;
        const x = at(l.y);
        halo(ctx, x, p.y + l.y, 11, c, (dark ? 0.34 : 0.24) * lit);
        ctx.fillStyle = css(dark ? mix(c, WHITE, 0.6) : c, 0.45 + 0.55 * lit);
        ctx.beginPath();
        ctx.arc(x, p.y + l.y, l.r, 0, 7);
        ctx.fill();
      }
    }
  };
}

const TAKES = { edge, strand, curtain };
/// How far down the window each one is drawn, or all the way.
const REACH: Record<Take, number> = { edge: Infinity, strand: 170, curtain: 400 };

/// The lights, over the window and under nothing: they take no clicks and
/// nothing on the page moves for them.
export default function Strings({ take, host, on }: { take: Take; host: HTMLElement; on: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [page, setPage] = useState<Page | null>(null);

  useEffect(() => {
    const read = () => {
      const b = host.getBoundingClientRect();
      const tab = document.querySelector('[role="tablist"] [role="tab"][aria-selected="true"]')?.getBoundingClientRect();
      setPage({ x: b.left, y: b.top, w: b.width, h: b.height, tab: Math.max(b.left, tab?.right ?? 0) });
    };
    read();
    const watch = new ResizeObserver(read);
    watch.observe(host);
    return () => watch.disconnect();
  }, [host]);

  useEffect(() => {
    const el = canvas.current;
    if (!el || !page || page.w < 60) return;
    const paint = TAKES[take](page);
    const scale = Math.max(2, window.devicePixelRatio || 1);
    const ctx = el.getContext("2d")!;
    const [w, h] = [take === "edge" ? page.x + 420 : window.innerWidth, Math.min(window.innerHeight, REACH[take])];
    el.width = w * scale;
    el.height = h * scale;
    el.style.width = `${w}px`;
    el.style.height = `${h}px`;
    let last = 0;
    let raf = requestAnimationFrame(function draw(now) {
      raf = requestAnimationFrame(draw);
      // Slow enough that thirty frames a second look the same as sixty.
      if (now - last < 32) return;
      last = now;
      ctx.setTransform(scale, 0, 0, scale, 0, 0);
      ctx.clearRect(0, 0, w, h);
      paint(ctx, now / 1000, document.documentElement.classList.contains("dark"));
    });
    return () => cancelAnimationFrame(raf);
  }, [take, page]);

  return (
    <canvas
      ref={canvas}
      aria-hidden
      className="pointer-events-none fixed top-0 left-0 z-40"
      // Settings hides the page, and these are drawn over the window, not in it.
      style={{ display: page && page.w < 60 ? "none" : undefined, opacity: on ? 1 : 0, transition: "opacity 700ms ease" }}
    />
  );
}
