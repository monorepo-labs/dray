import { mountOrb, type OrbOptions, type OrbRender } from "@yogesharc/thinking-orbs/vanilla";
import { useEffect, useRef } from "react";

import { cn } from "@/lib/utils";

/// The thinking orb, in the page's ink and on a layer of its own.
///
/// It draws in `currentColor`, and `text-foreground` is the default because most
/// sites sit it in a muted timestamp slot, where inheriting would dim the one
/// thing in the row that says work is happening.
///
/// `will-change: transform` gives the svg a compositing layer of its own. It
/// redraws many times a second, and a small element paints into its parent's
/// layer — so each orb in a sidebar row was repainting the whole document's tile
/// set at animation rate, which on WebKit fed a leak of retired backing stores at
/// ~1GB per hour of use (DRA-159). On its own layer a frame repaints the orb and
/// nothing else.
///
/// `shrink-0` because the library sizes the svg by `width` alone, and every site
/// puts it in a flex row beside text that truncates — a long command squeezed
/// it to a sliver.
export default function Orb({
  state,
  variant,
  size = 20,
  speed = 1,
  label,
  className,
}: Pick<OrbOptions, "state" | "variant" | "size" | "speed" | "label"> & { className?: string }) {
  const ref = useRef<SVGSVGElement>(null);
  useEffect(() => {
    const svg = ref.current!;
    let timer = 0;
    let shown = false;
    // The library redraws on every animation frame, and in WebKit each one is a
    // whole rendering update — layout, layer positions, event regions — even for
    // an orb off screen in a hidden pane. One working orb kept the web view at
    // ~18% CPU. So it runs a frame at a time: drawn, paused, played again
    // `GAP_MS` later, and not at all while unseen. Its clock caps a gap at
    // 100ms, so the motion keeps its speed.
    const orb = mountOrb(svg, {
      state,
      variant,
      size,
      speed,
      label,
      render: batched(() =>
        // After the frame returns, since it asks for the next one once drawn.
        queueMicrotask(() => {
          orb.pause();
          clearTimeout(timer);
          if (shown) timer = window.setTimeout(() => orb.play(), GAP_MS);
        }),
      ),
    } as OrbOptions);
    const io = new IntersectionObserver((es) => {
      shown = es[es.length - 1]!.isIntersecting;
      clearTimeout(timer);
      if (shown) orb.play();
      else orb.pause();
    });
    io.observe(svg);
    return () => {
      clearTimeout(timer);
      io.disconnect();
      orb.destroy();
    };
  }, [state, variant, size, speed, label]);
  return (
    <svg
      ref={ref}
      width={size}
      height={size}
      viewBox={`0 0 ${size} ${size}`}
      fill="currentColor"
      className={cn("shrink-0 text-foreground will-change-transform [contain:strict]", className)}
    />
  );
}

/// ~20fps: at 16px it reads the same as 60.
const GAP_MS = 45;
const LEVELS = 12;

/// The library's dots, drawn as one path per opacity step rather than one
/// circle per dot. Its own render sets four attributes on each of ~64 circles a
/// frame; this sets at most `LEVELS`, and a 16px orb shows no difference at
/// twelve opacities. `drawn` runs once each frame is on the page.
const batched = (drawn: () => void): OrbRender => ({
  mount: ({ make }) => {
    const paths = Array.from({ length: LEVELS }, (_, i) => {
      const el = make("path");
      el.setAttribute("fill-opacity", ((i + 1) / LEVELS).toFixed(2));
      return el;
    });
    const shown: string[] = Array(LEVELS).fill("");
    const next: string[] = Array(LEVELS).fill("");
    return {
      dot(_i, x, y, r, a) {
        const level = Math.round(a * LEVELS) - 1;
        if (level < 0) return;
        // The library's floor: smaller renders as a grey haze.
        const rad = Math.max(0.45, r);
        const rr = rad.toFixed(2);
        const d = (2 * rad).toFixed(2);
        // A circle as two arcs.
        next[Math.min(level, LEVELS - 1)] += `M${(x - rad).toFixed(2)} ${y.toFixed(2)}a${rr} ${rr} 0 1 0 ${d} 0a${rr} ${rr} 0 1 0 -${d} 0`;
      },
      frame() {
        for (let i = 0; i < LEVELS; i++) {
          if (next[i] !== shown[i]) paths[i]!.setAttribute("d", (shown[i] = next[i]!));
          next[i] = "";
        }
        drawn();
      },
    };
  },
});
