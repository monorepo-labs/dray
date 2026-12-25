import { useEffect, useRef, useState } from "react";
import { BorderBeam } from "border-beam";

import { useTheme } from "@/hooks/useTheme";
import { useDriven } from "@/lib/browser";
import { voiceLevel } from "@/lib/voiceLevel";

/// The box the package lights, one element for good. Its effects run again on
/// new children and set state each time, and the composer keeps a beam mounted,
/// so a `<span />` written in place gave every render of the app an update to
/// follow it. React counts those, and a pane dragged on a slow machine reached
/// its limit of 50 and took the app down (#2715).
const HELD = <span />;

/// The glow along a tab's edge while the agent drives it, beside the orb its
/// favicon turns into.
export function DrivenBeam({ tab, top = false }: { tab: number; top?: boolean }) {
  return <AgentBeam active={useDriven(tab) !== null} top={top} />;
}

/// A beam along one edge of whatever positioned box it is laid over, on while
/// `active`. Laid over rather than wrapped round: the package's wrapper clips
/// its overflow and spends both pseudo-elements, which would take the strip
/// tab's flared foot with it. Mount it for the box's whole life, so turning it
/// off fades it out rather than cutting it.
///
/// With `level` it is the composer's dictation beam: held still at the centre
/// and driven by the voice instead of travelling ([VoiceBeam]).
///
/// The style is inline because the package injects its own `position:
/// relative` on the same element, after Tailwind's sheet.
///
/// The preset's glow is 60px tall and a tab 28px, so unmasked it lights the
/// overlay's whole rounded outline; the mask keeps it to the one edge.
/// `top` flips it onto the top edge for the titlebar strip, whose lit tab runs
/// into the sheet — `line` has no top preset, and a vertical flip keeps the beam
/// travelling the same way. The mask is written pre-flip, so `to top`.
export default function AgentBeam({
  active,
  top = false,
  level,
}: {
  active: boolean;
  top?: boolean;
  /// The voice's level, 0–1, which makes this the dictation beam.
  level?: number;
}) {
  const { resolvedMode } = useTheme();
  if (level !== undefined) return <VoiceBeam active={active} level={level} mode={resolvedMode} />;
  return (
    <BorderBeam
      size="line"
      theme={resolvedMode}
      active={active}
      borderRadius={8}
      aria-hidden
      style={{
        position: "absolute",
        inset: 0,
        pointerEvents: "none",
        // Second layer: off the rounded corners, so the line stays straight.
        maskImage:
          "linear-gradient(to top, #000 30%, transparent 70%), linear-gradient(to right, transparent 8px, #000 14px, #000 calc(100% - 14px), transparent calc(100% - 8px))",
        maskComposite: "intersect",
        WebkitMaskComposite: "source-in",
        transform: top ? "scaleY(-1)" : undefined,
        // Back and forth rather than left to right and restart. Reaches every
        // animation in the preset's list; the one-shot fades are unmoved,
        // since `alternate` only turns even iterations round.
        animationDirection: "alternate",
      }}
    >
      {HELD}
    </BorderBeam>
  );
}

/// The light is laid out at 1/STRETCH of the card and scaled back up from the
/// left: the package sizes it in fixed px, and this widens it while its
/// position, a percentage, still means the centre.
const STRETCH = 2.6;

/// The beam on the composer's bottom edge while dictating: louder is brighter,
/// quiet fades to a faint line.
///
/// The package animates its beam through registered custom properties
/// (`--beam-x-<id>`, `-w-`, `-h-`, `-opacity-`…) from its own keyframes, so
/// `animation: none` stops the travel and a frame loop writes those properties
/// straight onto the element: no React render per frame, and the package's
/// colours, hue drift and bloom stay as on a tab. Smoothed like the old level
/// bars (fast attack, quicker release than the bars), so a syllable lights at
/// once and a pause sinks within half a second rather than blinking out.
///
/// The level is mapped in decibels ([voiceLevel]) and every property swings
/// wide — a faint short line at rest, a bright spread with a taller glow when
/// loud — since the first take moved each a little and read as not listening.
///
/// The package's `active` stays on, since its fade-out would stop the frame
/// loop's properties applying; on and off fade in the same loop instead. A CSS
/// transition on the wrapper's opacity never ran in WebKitGTK, so stopping cut
/// the beam dead. The masks sit on the unscaled wrapper so the corner inset
/// stays in real px.
///
/// The composer mounts this for its whole life, so once the fade is done the
/// beam leaves layout and the loop ends, or both would run and repaint all day.
function VoiceBeam({ active, level, mode }: { active: boolean; level: number; mode: "light" | "dark" }) {
  const el = useRef<HTMLDivElement>(null);
  const target = useRef(0);
  const on = useRef(active);
  target.current = active ? voiceLevel(level) : 0;
  on.current = active;
  const [lit, setLit] = useState(active);
  if (active && !lit) setLit(true);

  useEffect(() => {
    if (!lit) return;
    let v = 0;
    let shown = 0;
    let raf = 0;
    const step = () => {
      const t = target.current;
      v = t > v ? v + (t - v) * 0.5 : v + (t - v) * 0.12;
      shown += ((on.current ? 1 : 0) - shown) * (on.current ? 0.15 : 0.08);
      const opacity = shown * (0.08 + v * 0.92);
      // Under what `set` rounds to nothing. The loop runs on until the render
      // this asks for ends it, so dictation starting meanwhile keeps it.
      if (!on.current && opacity < 0.0005) setLit(false);
      const node = el.current;
      const id = node?.dataset.beam;
      if (node && id) {
        const set = (k: string, x: number) => node.style.setProperty(`--beam-${k}-${id}`, x.toFixed(3));
        set("x", 0.5);
        set("edge", 1);
        set("spike", 1);
        set("spike2", 0.8 + v * 0.8);
        set("opacity", opacity);
        set("w", 0.6 + v * 1.8);
        set("h", 0.6 + v * 1.1);
      }
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [lit]);

  return (
    <div
      aria-hidden
      hidden={!lit}
      className="pointer-events-none absolute inset-0 overflow-hidden rounded-2xl"
      style={{
        maskImage:
          "linear-gradient(to top, #000 40%, transparent 85%), linear-gradient(to right, transparent 14px, #000 22px, #000 calc(100% - 22px), transparent calc(100% - 14px))",
        maskComposite: "intersect",
        WebkitMaskComposite: "source-in",
      }}
    >
      <BorderBeam
        ref={el}
        size="line"
        theme={mode}
        active
        borderRadius={16}
        brightness={2.2}
        glowSize={1.3}
        style={{
          position: "absolute",
          top: 0,
          left: 0,
          height: "100%",
          width: `${100 / STRETCH}%`,
          transform: `scaleX(${STRETCH})`,
          transformOrigin: "left",
          animation: "none",
        }}
      >
        {HELD}
      </BorderBeam>
    </div>
  );
}
