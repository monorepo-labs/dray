import { useEffect, useMemo, useRef, useState } from "react";

import { Dots, INK, picture } from "./dither";
import dark from "./winter-dark.webp";
import light from "./winter-light.webp";
import lit from "./winter-lights.json";

/// The pines, the snowmen and the snow along the foot of the page, with snow
/// falling in front of and behind them.
///
/// The scene is one rendered picture, 2600 × 320 CSS px at 2×, seen square on.
/// Its left half is pinned to the page's left and its right half to the right,
/// and the two lie at the same height wherever they meet, so it fits any width.
const WIDE = 2600;
const HIGH = 320;
/// How far the right half fades in over the left where they meet.
const SEAM = 48;
/// Where trees stand in the picture, so the two halves can meet between them.
const TREES = [[0, 183], [207, 367], [388, 483], [525, 620], [660, 784], [843, 906], [928, 1183], [1210, 1297], [1343, 1392], [1438, 1691], [1727, 1821], [1830, 1991], [2023, 2136], [2152, 2310], [2340, 2471], [2495, 2600]];

/// The lit pine on the left and the tree and snowmen on the right stay whole.
const ENDS = [400, 470];

/// How big the picture is drawn, and where its halves meet: near the middle,
/// with no tall tree of either half inside the fade.
export function fit(w: number) {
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

type Rgb = [number, number, number];
const GLOW: Rgb[] = [[255, 74, 60], [255, 186, 84], [70, 226, 110], [84, 140, 255], [255, 92, 170], [255, 190, 96]];

type Flake = { x: number; y: number; near: number; v: number; sway: number; rate: number; phase: number; land: number; rest: number };

function flakes(count: number): Flake[] {
  let s = 91;
  const rand = () => ((s = (Math.imul(s, 1103515245) + 12345) >>> 0) >>> 8) / 16777216;
  return Array.from({ length: count }, () => {
    // Most are far off: small, slow and faint.
    const near = rand() ** 2.2;
    return { x: rand(), y: rand(), near, v: 17 + near * 30 + rand() * 7, sway: 5 + rand() * 13, rate: 0.35 + rand() * 0.6, phase: rand() * 6.3, land: rand(), rest: 0 };
  });
}

/// A flake a little out of focus, painted once and stamped.
function sprite(rgb: string) {
  const c = document.createElement("canvas");
  c.width = c.height = 32;
  const x = c.getContext("2d")!;
  const g = x.createRadialGradient(16, 16, 0, 16, 16, 16);
  g.addColorStop(0, `rgb(${rgb} / 1)`);
  g.addColorStop(0.42, `rgb(${rgb} / 0.86)`);
  g.addColorStop(0.72, `rgb(${rgb} / 0.26)`);
  g.addColorStop(1, `rgb(${rgb} / 0)`);
  x.fillStyle = g;
  x.fillRect(0, 0, 32, 32);
  return c;
}

/// `cell` draws the whole of it in dots that many CSS px wide.
export default function Winter({ host, on, cell = 0 }: { host: HTMLElement; on: boolean; cell?: number }) {
  const root = useRef<HTMLDivElement>(null);
  const far = useRef<HTMLCanvasElement>(null);
  const near = useRef<HTMLCanvasElement>(null);
  const dots = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const { k, x: seam } = useMemo(() => fit(size.w), [size.w]);

  useEffect(() => {
    const read = () => {
      const [w, h] = [host.clientWidth, host.clientHeight];
      setSize((was) => (was.w === w && was.h === h ? was : { w, h }));
    };
    read();
    const watch = new ResizeObserver(read);
    watch.observe(host);
    return () => watch.disconnect();
  }, [host]);

  useEffect(() => {
    const [a, b] = [far.current, near.current];
    const { w, h } = size;
    if (!a || !b || w < 60) return;
    const scale = Math.max(2, window.devicePixelRatio || 1);
    for (const c of [a, b]) {
      c.width = cell ? Math.ceil(w / cell) : Math.round(w * scale);
      c.height = cell ? Math.ceil(h / cell) : Math.round(h * scale);
    }
    const all = flakes(Math.round((w * h) / 6200));
    const stamps = { dark: sprite("236 243 255"), light: sprite("164 186 214") };
    const lamps = (lit as number[][]).map(([x, y, c], i) => ({
      x: x < WIDE / 2 ? x * k : w - (WIDE - x) * k,
      y: h - y * k,
      c: GLOW[c],
      star: c === 5,
      rate: 0.5 + ((i * 7) % 11) / 11,
      phase: i * 2.4,
    }));
    let scene: Dots | null = null;
    let shown: boolean | null = null;
    const load = (night: boolean) => {
      shown = night;
      void picture(night ? dark : light).then((img) => {
        if (dots.current && shown === night)
          scene = new Dots(dots.current, img, { w, high: HIGH * k, k, seam, fade: SEAM, wide: WIDE }, lamps.map((l) => ({ ...l, y: h - l.y })), cell, night);
      });
    };
    let words: DOMRect | null = null;
    let looked = 0;
    let last = performance.now();
    let raf = requestAnimationFrame(function draw(now) {
      raf = requestAnimationFrame(draw);
      const dt = Math.min(0.05, Math.max(0, now - last) / 1000);
      last = now;
      const t = now / 1000;
      if (now - looked > 500) {
        looked = now;
        const form = document.querySelector('[data-main-sheet] form > div[aria-hidden][style*="dray-logo"]')?.closest("form");
        words = form?.getBoundingClientRect() ?? null;
        // The page has gone to the task that was sent, and the scene with it.
        if (root.current) root.current.style.opacity = words ? "1" : "0";
      }
      const box = host.getBoundingClientRect();
      const night = document.documentElement.classList.contains("dark");
      if (cell && shown !== night) load(night);
      const stamp = night ? stamps.dark : stamps.light;
      const [f, n] = [a, b].map((c) => {
        const x = c.getContext("2d")!;
        x.setTransform(1, 0, 0, 1, 0, 0);
        x.clearRect(0, 0, c.width, c.height);
        if (!cell) x.scale(scale, scale);
        return x;
      });
      const wind = Math.sin(t * 0.11) * 7;
      for (const p of all) {
        // It lies where it lands, up by the trees or down at the front, and
        // sinks into the rest.
        const floor = h - (p.near > 0.25 ? 6 + p.land * 58 : 62 + p.land * 34) * k;
        let y = p.y * floor;
        if (p.rest > 0) {
          p.rest -= dt;
          if (p.rest <= 0) {
            p.y = 0;
            p.x = (p.x + 0.381966) % 1;
            p.rest = 0;
          }
        } else {
          p.y += (p.v * dt) / floor;
          p.x += ((wind + Math.cos(t * p.rate + p.phase) * p.sway * 0.4) * (0.4 + p.near) * dt) / w;
          if (p.y >= 1) {
            p.y = 1;
            p.rest = 1.6;
          }
          y = p.y * floor;
        }
        p.x = ((p.x % 1) + 1) % 1;
        const x = p.x * w;
        const r = 0.75 + p.near * 1.75;
        let alpha = (0.34 + p.near * 0.5) * Math.min(1, y / 70) * (p.rest > 0 ? p.rest / 1.6 : 1);
        if (words) {
          const dx = Math.max(words.left - box.left - x, 0, x - (words.right - box.left));
          const dy = Math.max(words.top - box.top - y, 0, y - (words.bottom - box.top));
          alpha *= 0.16 + 0.84 * Math.min(1, Math.hypot(dx, dy) / 46);
        }
        const c = p.near > 0.25 ? n : f;
        if (cell) {
          if (alpha < 0.2) continue;
          const big = p.near > 0.45 ? 2 : 1;
          c.globalAlpha = (alpha > 0.5 ? 1 : 0.55) * (night ? 1 : 0.6);
          c.fillStyle = `rgb(${INK[night ? "dark" : "light"].join(" ")})`;
          c.fillRect(Math.round(x / cell), b.height - Math.round((h - y) / cell), big, big);
          continue;
        }
        c.globalAlpha = alpha;
        c.drawImage(stamp, x - r * 1.5, y - r * 1.5, r * 3, r * 3);
      }
      if (cell) {
        scene?.draw((i) => {
          const l = lamps[i];
          const wave = 0.5 + 0.5 * Math.sin(t * l.rate + l.phase);
          return l.star ? 0.55 + 0.2 * wave : 0.2 + 0.8 * wave * wave;
        });
        return;
      }
      n.globalCompositeOperation = night ? "lighter" : "source-over";
      for (const l of lamps) {
        const wave = 0.5 + 0.5 * Math.sin(t * l.rate + l.phase);
        const r = (l.star ? 40 : 11) * k;
        const g = n.createRadialGradient(l.x, l.y, 0, l.x, l.y, r);
        const c = l.c.join(" ");
        const top = (l.star ? 0.34 + 0.1 * wave : 0.12 + 0.5 * wave * wave) * (night ? 1 : 0.7);
        g.addColorStop(0, `rgb(${c} / ${top})`);
        g.addColorStop(0.25, `rgb(${c} / ${top * 0.36})`);
        g.addColorStop(1, `rgb(${c} / 0)`);
        n.globalAlpha = 1;
        n.fillStyle = g;
        n.fillRect(l.x - r, l.y - r, r * 2, r * 2);
      }
      n.globalCompositeOperation = "source-over";
    });
    return () => cancelAnimationFrame(raf);
  }, [host, size, k, seam, cell]);

  const high = HIGH * k;
  const half = (side: "left" | "right", theme: string, src: string) => (
    <div
      className={theme}
      style={{
        position: "absolute",
        bottom: 0,
        [side]: 0,
        width: (side === "left" ? seam : size.w - seam) + SEAM / 2,
        height: high,
        background: `url(${src}) ${side} bottom / ${WIDE * k}px ${high}px no-repeat`,
        ...(side === "right" && { maskImage: `linear-gradient(90deg, transparent, #000 ${SEAM}px)` }),
      }}
    />
  );
  const grid = { position: "absolute", left: 0, bottom: 0, width: Math.ceil(size.w / (cell || 1)) * cell, imageRendering: "pixelated" } as const;
  const sky = cell ? { ...grid, height: Math.ceil(size.h / cell) * cell } : ({ position: "absolute", inset: 0, width: "100%", height: "100%" } as const);
  return (
    <div
      aria-hidden
      className="pointer-events-none absolute inset-0 overflow-hidden"
      style={{ zIndex: -8, borderRadius: "0 0 10px 10px", opacity: on ? 1 : 0, transition: "opacity 900ms ease" }}
    >
      <div ref={root} className="absolute inset-0" style={{ transition: "opacity 400ms ease" }}>
        <canvas ref={far} style={sky} />
        {cell ? (
          <canvas ref={dots} style={{ ...grid, height: Math.ceil(high / cell) * cell }} />
        ) : (
          <>
            {half("left", "hidden dark:block", dark)}
            {half("right", "hidden dark:block", dark)}
            {half("left", "dark:hidden", light)}
            {half("right", "dark:hidden", light)}
          </>
        )}
        <canvas ref={near} style={sky} />
      </div>
    </div>
  );
}
