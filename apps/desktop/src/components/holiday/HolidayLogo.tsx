import { useEffect, useRef, useState } from "react";

import { useTheme } from "@/hooks/useTheme";
import { whileSeen } from "./clock";
import { drawLogoSnow, PAD, settle, settled, SNOW_H, SNOW_W } from "./logoSnow";
import { useStillness } from "./useStillness";

/// How deep it lies as the page opens, and seconds from bare to full.
const START = 0.645;
const FILL = 240;
/// The same where it settles with the opening of the scene and is then done.
const BARE = 0.2;
const SETTLES = 16;

/// Snow on the letters of the wordmark it is laid over, still settling as the
/// page is read. It grows a fiftieth of a px a second, so it is drawn every
/// other second, and not at all once it is full.
export default function HolidayLogo({ on, byHand, settles = false }: { on: boolean; byHand: boolean; settles?: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const night = useTheme().resolvedMode === "dark";
  const still = useStillness();
  const snow = useRef(settles && !still ? BARE : START);
  const [up, setUp] = useState(!byHand && settled());

  useEffect(() => {
    const el = canvas.current!;
    const scale = Math.max(2, window.devicePixelRatio || 1);
    el.width = SNOW_W * scale;
    el.height = SNOW_H * scale;
    let stop: (() => void) | null = null;
    let live = true;
    const draw = () => drawLogoSnow(el, snow.current, night, scale);
    const start = () => {
      draw();
      if (still || snow.current >= 1) return;
      stop = whileSeen(el, () => (settles ? 12 : 0.5), (dt) => {
        snow.current = Math.min(1, snow.current + (settles ? (1 - BARE) / SETTLES : 1 / FILL) * dt);
        draw();
        if (snow.current >= 1) stop?.();
      });
    };
    if (settled()) start();
    else void settle().then(() => live && start());
    void settle().then(() => live && setUp(true));
    return () => {
      live = false;
      stop?.();
    };
  }, [night, still, settles]);

  return (
    <canvas
      ref={canvas}
      className="pointer-events-none absolute"
      style={{
        width: SNOW_W,
        height: SNOW_H,
        left: -PAD,
        top: -PAD,
        maxWidth: "none",
        opacity: on && up ? 1 : 0,
        transition: still ? undefined : "opacity 700ms ease",
      }}
    />
  );
}
