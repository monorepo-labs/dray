import { mountOrb, type OrbOptions, type OrbRender } from "@yogesharc/thinking-orbs/vanilla";
import { useEffect, useRef } from "react";

import { isCovered, onCoverMoved } from "@/lib/covered";
import { cn } from "@/lib/utils";

/// The thinking orb, in the page's ink and on a layer of its own.
///
/// It draws in `currentColor`, and `text-foreground` is the default because most
/// sites sit it in a muted timestamp slot, where inheriting would dim the one
/// thing in the row that says work is happening.
///
/// `will-change: transform` gives the orb a compositing layer of its own. It
/// redraws many times a second, and a small element paints into its parent's
/// layer — so each orb in a sidebar row was repainting the whole document's tile
/// set at animation rate, which on WebKit fed a leak of retired backing stores at
/// ~1GB per hour of use (DRA-159). On its own layer a frame repaints the orb and
/// nothing else.
///
/// `shrink-0` because every site puts it in a flex row beside text that
/// truncates — a long command squeezed it to a sliver.
export default function Orb({
  state,
  variant,
  size = 20,
  speed = 1,
  label,
  className,
}: Pick<OrbOptions, "state" | "variant" | "size" | "speed" | "label"> & { className?: string }) {
  const host = useRef<SVGSVGElement>(null);
  const paper = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const svg = host.current!;
    const canvas = paper.current!;
    let timer = 0;
    let seen = false;
    let shown = false;
    // The library redraws on every animation frame, and in WebKit each one is a
    // whole rendering update — layout, layer positions, event regions — even for
    // an orb off screen in a hidden pane. One working orb kept the web view at
    // ~18% CPU. So it runs a frame at a time: drawn, paused, played again
    // `GAP_MS` later, and not at all while unseen. Its clock caps a gap at
    // 100ms, so the motion keeps its speed. Blink holds still between blinks,
    // so it sleeps until the next one rather than redrawing the same frame.
    // Made once, not per frame: a draw allocates nothing (see the patch in
    // pnpm-workspace.yaml), so neither does what schedules the next.
    const play = () => orb.play();
    const hold = () => {
      orb.pause();
      clearTimeout(timer);
      if (shown) timer = window.setTimeout(play, Math.max(GAP_MS, orb.rest()));
    };
    const orb = mountOrb(svg, {
      state,
      variant,
      size,
      speed,
      label,
      // After the frame returns, since it asks for the next one once drawn.
      render: painted(canvas, size, () => queueMicrotask(hold)),
    } as OrbOptions);
    const check = () => {
      shown = seen && !isCovered();
      clearTimeout(timer);
      if (shown) orb.play();
      else orb.pause();
    };
    const io = new IntersectionObserver((es) => {
      seen = es[es.length - 1]!.isIntersecting;
      check();
    });
    io.observe(svg);
    const uncover = onCoverMoved(check);
    // A sleeping orb would keep the old theme's ink until its next blink.
    const wake = () => {
      if (!shown) return;
      clearTimeout(timer);
      orb.play();
    };
    sleepers.add(wake);
    return () => {
      sleepers.delete(wake);
      uncover();
      clearTimeout(timer);
      io.disconnect();
      orb.destroy();
    };
  }, [state, variant, size, speed, label]);
  // The svg is the library's host and the orb's accessible name, drawing
  // nothing: the dots go on the canvas.
  return (
    <span
      className={cn("relative block shrink-0 text-foreground will-change-transform [contain:strict]", className)}
      style={{ width: size, height: size }}
    >
      <svg ref={host} className="absolute inset-0 opacity-0" />
      <canvas ref={paper} className="block size-full" />
    </span>
  );
}

/// ~20fps: at 16px it reads the same as 60.
const GAP_MS = 45;

let themeEpoch = 0;
let themeWatch: MutationObserver | null = null;
const sleepers = new Set<() => void>();

/// Counts theme changes, which `applyTheme` stamps on the root element, so an
/// orb knows when its ink may have moved, and redraws the ones on screen.
/// Returns the current count.
function watchTheme(): number {
  if (!themeWatch) {
    themeWatch = new MutationObserver((records) => {
      themeEpoch++;
      // `style` alone is a tab drag writing its variables every frame, not a theme.
      if (records.some((r) => r.attributeName !== "style")) for (const wake of sleepers) wake();
    });
    themeWatch.observe(document.documentElement, { attributes: true });
  }
  return themeEpoch;
}

/// The library's dots, painted on a canvas. Its own render sets four attributes
/// on each of ~64 svg circles a frame, and building those strings was ~50 KB of
/// garbage a frame: with one task working, WebKit's heap climbed ~60 MB a minute
/// until a collection. Arcs on a canvas build none. `drawn` runs once each
/// frame is painted.
const painted = (canvas: HTMLCanvasElement, size: number, drawn: () => void): OrbRender => ({
  mount: () => {
    const scale = window.devicePixelRatio || 1;
    canvas.width = canvas.height = Math.round(size * scale);
    const ctx = canvas.getContext("2d")!;
    ctx.scale(scale, scale);
    const ink = getComputedStyle(canvas);
    let inked = -1;
    let fresh = true;
    const clear = () => {
      ctx.clearRect(0, 0, size, size);
      // Read again only after a theme change: each read is a new string.
      if (inked !== themeEpoch) {
        inked = watchTheme();
        ctx.fillStyle = ink.color;
      }
      fresh = false;
    };
    return {
      dot(_i, x, y, r, a) {
        if (fresh) clear();
        if (a < 0.005) return;
        ctx.globalAlpha = Math.min(1, a);
        ctx.beginPath();
        // The library's floor: smaller renders as a grey haze.
        ctx.arc(x, y, Math.max(0.45, r), 0, 2 * Math.PI);
        ctx.fill();
      },
      frame() {
        if (fresh) clear();
        fresh = true;
        drawn();
      },
    };
  },
});
