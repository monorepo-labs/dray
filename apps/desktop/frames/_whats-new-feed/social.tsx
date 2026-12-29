// A post as any social app draws one, in the brand's look.
import type { CSSProperties } from "react";

import { Arrow, BLUE, HEAD, Heart, INK, TINT } from "./parts";

export const DIM = "#71717A";
const WORD: CSSProperties = { ...HEAD, letterSpacing: "-0.03em" };

export function Name({ name, ago }: { name: string; ago: string }) {
  return (
    <p className="flex items-baseline gap-2 text-[23px] leading-[26px] whitespace-nowrap" style={WORD}>
      <span style={{ fontWeight: 500 }}>{name}</span>
      <span style={{ color: DIM }}>{ago}</span>
    </p>
  );
}

export function Says({ children }: { children: string }) {
  return (
    <p className="text-[30px] leading-[34px] whitespace-nowrap" style={WORD}>
      {children}
    </p>
  );
}

/// The picture in the post: a night view, which is dark mode and a photo at once.
export function Night({ width, height }: { width: number; height: number }) {
  const at = (x: number, y: number) => `${x * width} ${y * height}`;
  const r = height * 0.25;
  const moon = { x: width * 0.74, y: height * 0.14 };
  return (
    <svg viewBox={`0 0 ${width} ${height}`} width={width} height={height} aria-hidden className="block shrink-0">
      <path fill={BLUE} d={`M0 0H${width}V${height}H0Z`} />
      <path fill="#FFFFFF" d={`M${moon.x} ${moon.y}a${r} ${r} 0 1 0 ${r * 1.35} ${r * 1.35}a${r * 1.05} ${r * 1.05} 0 0 1 ${-r * 1.35} ${-r * 1.35}z`} />
      <path fill="#5A5AFF" d={`M${at(0.3, 1)}L${at(0.52, 0.42)}L${at(0.74, 1)}Z`} />
      <path fill={TINT} d={`M${at(0, 1)}V${height * 0.72}L${at(0.24, 0.24)}L${at(0.53, 1)}Z`} />
    </svg>
  );
}

export function Actions() {
  return (
    <div className="flex items-center gap-7 text-[23px] leading-[26px]" style={WORD}>
      <span className="flex items-center gap-2" style={{ color: BLUE, fontWeight: 500 }}>
        <Heart size={29} />
        Like
      </span>
      <span className="flex items-center gap-2" style={{ color: INK }}>
        <Arrow size={28} fill={DIM} />
        Reply
      </span>
    </div>
  );
}
