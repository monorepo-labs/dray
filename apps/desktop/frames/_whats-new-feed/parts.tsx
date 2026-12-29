// What every take of the Feed's What's New picture is drawn from.
import type { CSSProperties, ReactNode } from "react";

import { EYES, SHAPE_PATHS } from "@/lib/botShapes";

import "./inter.css";

/// The shipped pictures' own colours: Dray blue, and the two tints
/// less-memory.png sets it on.
export const BLUE = "#1414FF";
export const TINT = "#BFBFFA";
export const PALE = "#F0F0FF";
export const INK = "#0A0A0A";

export const HEAD: CSSProperties = { fontFamily: "Inter, sans-serif", fontWeight: 300, letterSpacing: "-0.04em" };

/// 2560×1440, laid out in a What's New card's own pixels: 552×310.5 with 24
/// on every side, so 504×262.5 to draw in, as whatsNewIllustrations.tsx's `pad`.
export function Picture({ children }: { children: ReactNode }) {
  return (
    <div className="h-[1440px] w-[2560px] overflow-hidden bg-white">
      <div style={{ zoom: 2560 / 552, color: INK }} className="h-[310.5px] w-[552px] p-6 antialiased">
        <div className="relative h-[262.5px] w-[504px]">{children}</div>
      </div>
    </div>
  );
}

const pill = (x: number, y: number, w: number, h: number) =>
  `M${x} ${y + w / 2}a${w / 2} ${w / 2} 0 0 1 ${w} 0v${h - w}a${w / 2} ${w / 2} 0 0 1 ${-w} 0z`;

/// A bot's face, flat: its shape and two eyes, cropped to the shape's own box
/// so its edge can sit on the padding. `look` is how far its eyes turn, right
/// and down.
export function Face({
  shape,
  size,
  fill = BLUE,
  eyes = "#FFFFFF",
  look: [dx, dy] = [0, 0],
}: {
  shape: keyof typeof SHAPE_PATHS;
  size: number;
  fill?: string;
  eyes?: string;
  look?: [number, number];
}) {
  const eye = EYES[shape];
  const top = eye.centre - eye.height / 2 + dy;
  return (
    <svg viewBox="4 4 92 92" width={size} height={size} aria-hidden className="block shrink-0">
      <path d={SHAPE_PATHS[shape]} fill={fill} />
      <path d={pill(50 + dx - eye.gap / 2 - eye.width, top, eye.width, eye.height) + pill(50 + dx + eye.gap / 2, top, eye.width, eye.height)} fill={eyes} />
    </svg>
  );
}

/// The app's own Like. `size` is its width; it fills its box edge to edge.
export function Heart({ size, fill = BLUE }: { size: number; fill?: string }) {
  return (
    <svg viewBox="2 4 20 17" width={size} height={size * 0.85} aria-hidden className="block shrink-0">
      <path fill={fill} d="M2 9.5a5.5 5.5 0 0 1 9.591-3.676.56.56 0 0 0 .818 0A5.49 5.49 0 0 1 22 9.5c0 2.29-1.5 4-3 5.5l-5.492 5.313a2 2 0 0 1-3 .019L5 15c-1.5-1.5-3-3.2-3-5.5" />
    </svg>
  );
}

export function Arrow({ size, fill = BLUE }: { size: number; fill?: string }) {
  return (
    <svg viewBox="1.35 2.35 13.4 11.4" width={size} height={(size * 11.4) / 13.4} aria-hidden className="block shrink-0">
      <path
        fill={fill}
        d="M6.32 2.68a.85.85 0 0 1 1.43.62v2.2c3.95.3 6.6 2.75 7 7.02.06.62-.72.93-1.1.44-1.45-1.85-3.25-2.62-5.9-2.68v2.42a.85.85 0 0 1-1.43.62L1.63 8.62a.85.85 0 0 1 0-1.24z"
      />
    </svg>
  );
}
