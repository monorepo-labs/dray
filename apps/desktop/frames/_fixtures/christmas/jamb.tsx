import { useEffect, useRef, useState } from "react";

import { BULBS, drawBulb, drawGlow } from "./engine";

/// The window's left post, standing where the sidebar meets the page: it takes
/// the sidebar's own colour on one side and falls away onto the glass on the
/// other, so there is no edge between the two. It stands in the gutter and
/// the page's first few px, and moves nothing.
const POST = { out: 11, in: 9 };
/// Room round the post for the bulbs' glow.
const ROOM = 34;

export default function Jamb({ host, on }: { host: HTMLElement; on: boolean }) {
  const [x, setX] = useState<number | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null);

  // Follows the page's edge, which slides with the sidebar.
  useEffect(() => {
    const read = () => setX(host.getBoundingClientRect().left);
    read();
    const watch = new ResizeObserver(read);
    watch.observe(host);
    return () => watch.disconnect();
  }, [host]);

  useEffect(() => {
    const el = canvas.current;
    if (!el || x === null) return;
    const scale = Math.max(2, window.devicePixelRatio || 1);
    const ctx = el.getContext("2d")!;
    const step = 23;
    let last = 0;
    let raf = 0;
    const draw = (now: number) => {
      raf = requestAnimationFrame(draw);
      // A slow twinkle, so twenty frames a second is as smooth as sixty.
      if (now - last < 50) return;
      last = now;
      const h = window.innerHeight;
      const w = ROOM * 2;
      if (el.height !== Math.round(h * scale)) {
        el.width = w * scale;
        el.height = Math.round(h * scale);
      }
      const dark = document.documentElement.classList.contains("dark");
      const t = now / 1000;
      ctx.setTransform(scale, 0, 0, scale, 0, 0);
      ctx.clearRect(0, 0, w, h);
      const wire = (y: number) => ROOM + Math.sin((y / step) * Math.PI) * 2.6 + Math.sin(y / 71) * 0.7;
      ctx.beginPath();
      for (let y = -4; y <= h + 4; y += 2) ctx.lineTo(wire(y), y);
      ctx.strokeStyle = dark ? "rgb(255 255 255 / 0.28)" : "rgb(40 50 66 / 0.42)";
      ctx.lineWidth = 0.8;
      ctx.stroke();
      const lamps = [];
      for (let i = 0, y = step / 2 + 2; y < h; i++, y += step) {
        const side = i % 2 ? -1 : 1;
        const wave = 0.5 + 0.5 * Math.sin(t * (0.9 + ((i * 7) % 11) / 10) + i * 2.4);
        lamps.push({ x: wire(y), y, turn: -side * 0.95, side, colour: BULBS.classic[i % 4], lit: 0.46 + 0.42 * wave * wave });
      }
      if (dark) ctx.globalCompositeOperation = "lighter";
      for (const l of lamps) drawGlow(ctx, l.x + l.side * 3, l.y + 2, 13, l.colour, (dark ? 0.42 : 0.36) * l.lit);
      ctx.globalCompositeOperation = "source-over";
      for (const l of lamps) drawBulb(ctx, { ...l, size: 1.85, alpha: 1, dark });
    };
    raf = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(raf);
  }, [x]);

  if (x === null) return null;
  return (
    <div
      aria-hidden
      className="pointer-events-none fixed inset-y-0 z-40"
      style={{ left: x - POST.out, width: POST.out + POST.in, opacity: on ? 1 : 0, transition: "opacity 700ms ease" }}
    >
      <div
        className="absolute inset-0 dark:hidden"
        style={{
          background:
            "linear-gradient(90deg, #fff 0, #eef1f6 3px, #e6ebf2 9px, #fff 10px, #fff 11.5px, #b9c4d3 12px, #d3dbe6 13px, rgb(70 90 120 / 0.2) 13.5px, rgb(70 90 120 / 0) 100%)",
        }}
      />
      <div
        className="absolute inset-0 hidden dark:block"
        style={{
          background:
            "linear-gradient(90deg, #050505 0, #15181c 3px, #20252b 9px, #56626f 10.5px, #3a434d 11.5px, #0c0e10 12.5px, rgb(0 0 0 / 0.5) 13.5px, rgb(0 0 0 / 0) 100%)",
        }}
      />
      <canvas ref={canvas} className="absolute inset-y-0 h-full" style={{ width: ROOM * 2, left: POST.out - 1 - ROOM }} />
    </div>
  );
}
