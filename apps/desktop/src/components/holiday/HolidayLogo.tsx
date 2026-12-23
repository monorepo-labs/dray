import { useEffect, useRef, useState } from "react";

import { useTheme } from "@/hooks/useTheme";
import { whileSeen } from "./clock";
import { drawLogoSnow, PAD, settled, settleNext, SNOW_H, SNOW_W } from "./logoSnow";
import { useStillness } from "./useStillness";

/// How deep it lies on a still page, from bare at 0 to full at 1; where it starts
/// on one that plays, and the seconds it takes from there to full.
const LIES = 0.645;
const BARE = 0.2;
const SETTLES = 16;

/// Snow on the letters of the wordmark it is laid over, settling as the scene
/// opens and then done.
export default function HolidayLogo({ on, byHand }: { on: boolean; byHand: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const night = useTheme().resolvedMode === "dark";
  const still = useStillness();
  const snow = useRef(BARE);
  const [up, setUp] = useState(!byHand && settled());

  useEffect(() => {
    if (still === null) return;
    const el = canvas.current!;
    const scale = Math.max(2, window.devicePixelRatio || 1);
    el.width = SNOW_W * scale;
    el.height = SNOW_H * scale;
    const draw = () => {
      drawLogoSnow(el, still ? LIES : snow.current, night, scale);
      setUp(true);
    };
    const grows = () => !still && snow.current < 1;
    if (settled()) draw();
    if (settled() && !grows()) return;
    return whileSeen(el, () => (settled() ? 12 : 60), (dt) => {
      if (!settled()) {
        if (!settleNext()) return true;
      } else if (grows()) snow.current = Math.min(1, snow.current + (dt * (1 - BARE)) / SETTLES);
      else return false;
      draw();
      return grows();
    }).stop;
  }, [night, still]);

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
