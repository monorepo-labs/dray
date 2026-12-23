import { useEffect, useRef, useState } from "react";

import { useTheme } from "@/hooks/useTheme";
import { REST, whileSeen } from "./clock";
import { drawLogoSnow, PAD, settled, settleNext, SNOW_H, SNOW_W } from "./logoSnow";
import { useStillness } from "./useStillness";

/// How deep it lies as the page opens, and seconds from bare to full.
const START = 0.645;
const FILL = 240;

/// Snow on the letters of the wordmark it is laid over, settling for as long as
/// the snow falls. It grows a fiftieth of a px a second, so it is drawn every
/// other second.
export default function HolidayLogo({ on, byHand }: { on: boolean; byHand: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const night = useTheme().resolvedMode === "dark";
  const still = useStillness();
  const snow = useRef(START);
  const [up, setUp] = useState(!byHand && settled());

  useEffect(() => {
    const el = canvas.current!;
    const scale = Math.max(2, window.devicePixelRatio || 1);
    el.width = SNOW_W * scale;
    el.height = SNOW_H * scale;
    const draw = () => {
      drawLogoSnow(el, snow.current, night, scale);
      setUp(true);
    };
    const most = START + REST / FILL;
    const grows = () => !still && snow.current < most;
    if (settled()) draw();
    if (settled() && !grows()) return;
    return whileSeen(el, () => (settled() ? 0.5 : 60), (dt) => {
      if (!settled()) {
        if (!settleNext()) return true;
      } else if (grows()) snow.current = Math.min(most, snow.current + dt / FILL);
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
