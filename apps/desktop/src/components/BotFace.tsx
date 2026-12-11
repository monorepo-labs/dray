import { useEffect, useMemo, useRef, useState } from "react";

import { SHAPES, seededAvatar } from "@/lib/botAvatar";
import { EYE, EYE_CENTRE, SHAPE_PATHS } from "@/lib/botShapes";
import { cn } from "@/lib/utils";
import type { BotAvatar as Avatar } from "@/types/events";
import "./BotFace.css";

/// Every shape a face can take, in picker order: Blobatar's nine, then the
/// clover it never had.
export const FACE_SHAPES = [...SHAPES.map((s) => s.name), "clover"] as const;

const isShape = (name: string): name is keyof typeof SHAPE_PATHS => name in SHAPE_PATHS;

/// The picker's colours, flat fills in the order Yogesh's palette draws them.
/// A bot stores `hue`, so the eight Blobatar offered keep theirs and a saved
/// pick keeps its colour; white, brown, yellow and grey have no hue of their
/// own and take values past 360 no hue picker ever gives.
export const COLOURS = [
  { name: "White", hue: 360, fill: "#ffffff" },
  { name: "Brown", hue: 361, fill: "#996e42" },
  { name: "Red", hue: 25, fill: "#e84447" },
  { name: "Orange", hue: 50, fill: "#e87031" },
  { name: "Amber", hue: 80, fill: "#e9993a" },
  { name: "Yellow", hue: 362, fill: "#f8d648" },
  { name: "Green", hue: 145, fill: "#5ac078" },
  { name: "Teal", hue: 185, fill: "#55b5a4" },
  { name: "Blue", hue: 250, fill: "#3e82f4" },
  { name: "Purple", hue: 295, fill: "#895df3" },
  { name: "Pink", hue: 340, fill: "#e74897" },
  { name: "Grey", hue: 363, fill: "#777777" },
] as const;

const WHITE = 360;

/// The body's fill: the palette's own where `hue` is one of its colours, and
/// near its lightness for any other hue, such as one given in degrees to
/// `dray bot new --colour`.
export function bodyColour(hue: number): string {
  return COLOURS.find((c) => c.hue === hue)?.fill ?? `oklch(0.68 0.15 ${hue})`;
}

/// One dark ink for every face's eyes, so they read on white and yellow alike.
const EYE_INK = "#202020";

/// How a face moves: `full` at chat-header and dialog sizes, `subtle` at row
/// sizes, where the same motion reads as twitching. Without one it is still.
export type FaceMotion = "full" | "subtle";

/// A bot's face drawn from our own shapes: an upright body and two upright
/// pill eyes, the same size on every shape. A bot with no pick takes one
/// seeded from `seed`. With `motion` it breathes, glances and blinks, and
/// rolls its eyes around while pointed at.
export default function BotFace({
  seed,
  avatar,
  className,
  motion,
}: {
  seed: string;
  avatar: Avatar | null | undefined;
  className?: string;
  motion?: FaceMotion;
}) {
  const face = avatar ?? seededAvatar(seed);
  const name = isShape(face.shape) ? face.shape : "round";
  const top = EYE_CENTRE[name] - EYE.height / 2;
  const eyes = useRef<(SVGGElement | null)[]>([]);
  const [rolling, setRolling] = useState(false);
  const roll = useRoll(name, eyes, setRolling);
  // Faces side by side must not breathe and blink in step.
  const delay = useMemo(() => `${-(hashSeed(seed) % 5000) / 1000}s`, [seed]);
  return (
    <svg
      viewBox="0 0 100 100"
      aria-hidden
      className={cn("bot-face shrink-0", className)}
      data-motion={motion}
      data-rolling={rolling || undefined}
      style={{ "--bf-delay": delay } as React.CSSProperties}
      onPointerEnter={motion ? roll.start : undefined}
      onPointerLeave={motion ? roll.stop : undefined}
    >
      <g className="bf-breathe">
        {/* White alone gets a hairline, or it melts into a light background. */}
        <path
          d={SHAPE_PATHS[name]}
          fill={bodyColour(face.hue)}
          {...(face.hue === WHITE && { stroke: "rgb(0 0 0 / 0.14)", strokeWidth: 2, paintOrder: "stroke" })}
        />
        <g className="bf-glance">
          {[50 - EYE.gap / 2 - EYE.width, 50 + EYE.gap / 2].map((x, i) => (
            <g key={x} ref={(el) => void (eyes.current[i] = el)}>
              <rect className="bf-blink" x={x} y={top} width={EYE.width} height={EYE.height} rx={EYE.width / 2} fill={EYE_INK} />
            </g>
          ))}
        </g>
      </g>
    </svg>
  );
}

function hashSeed(seed: string): number {
  let hash = 0;
  for (const ch of seed) hash = (Math.imul(hash, 31) + ch.charCodeAt(0)) >>> 0;
  return hash;
}

/// The face as a ball turning: the eyes sit on a sphere of this radius about
/// the box's centre, so a turn slides them toward an edge, tilts them and
/// narrows the far one, as Grok Bot's face does under the pointer.
const SPHERE = 36;

type Gaze = { yaw: number; pitch: number };
type Affine = [number, number, number, number, number, number];

/// Where a hovered face looks, in degrees: Grok Bot's wander, which favours up
/// and to the right and does not follow the pointer.
const LOOKS: Gaze[] = [
  { yaw: 22, pitch: 32 },
  { yaw: 4, pitch: 36 },
  { yaw: 34, pitch: 8 },
  { yaw: 2, pitch: 8 },
  { yaw: -24, pitch: 26 },
  { yaw: -32, pitch: 4 },
  { yaw: 26, pitch: -12 },
];

function turn([x, y, z]: number[], { yaw, pitch }: Gaze): [number, number] {
  const [a, b] = [(yaw * Math.PI) / 180, (pitch * Math.PI) / 180];
  const x1 = x * Math.cos(a) + z * Math.sin(a);
  const z1 = -x * Math.sin(a) + z * Math.cos(a);
  return [50 + x1, 50 + y * Math.cos(b) - z1 * Math.sin(b)];
}

/// The eye at `centre` (box units) seen on the turned sphere, as the affine
/// map from the eye's own frame to the box.
function eyeFrame(centre: [number, number], gaze: Gaze): Affine {
  const onSphere = (x: number, y: number) => {
    const [dx, dy] = [x - 50, y - 50];
    const z = Math.sqrt(Math.max(SPHERE * SPHERE - dx * dx - dy * dy, 1));
    const k = SPHERE / Math.hypot(dx, dy, z);
    return [dx * k, dy * k, z * k];
  };
  const d = 0.5;
  const [cx, cy] = turn(onSphere(...centre), gaze);
  const [rx, ry] = turn(onSphere(centre[0] + d, centre[1]), gaze);
  const [ux, uy] = turn(onSphere(centre[0], centre[1] + d), gaze);
  return [(rx - cx) / d, (ry - cy) / d, (ux - cx) / d, (uy - cy) / d, cx, cy];
}

/// `a` after `b`, both box to box.
function compose(a: Affine, b: Affine): Affine {
  return [
    a[0] * b[0] + a[2] * b[1],
    a[1] * b[0] + a[3] * b[1],
    a[0] * b[2] + a[2] * b[3],
    a[1] * b[2] + a[3] * b[3],
    a[0] * b[4] + a[2] * b[5] + a[4],
    a[1] * b[4] + a[3] * b[5] + a[5],
  ];
}

function invert([a, b, c, d, e, f]: Affine): Affine {
  const det = a * d - b * c;
  return [d / det, -b / det, -c / det, a / det, (c * f - d * e) / det, (b * e - a * f) / det];
}

/// The map that moves an eye drawn flat at `centre` to where `gaze` puts it:
/// the turned frame after undoing the resting one, so looking ahead is the
/// flat drawing exactly.
function eyeTransform(centre: [number, number], gaze: Gaze): Affine {
  return compose(eyeFrame(centre, gaze), invert(eyeFrame(centre, { yaw: 0, pitch: 0 })));
}

const ease = (t: number) => (t < 0.5 ? 2 * t * t : 1 - (-2 * t + 2) ** 2 / 2);

/// Drives the eyes while the face is pointed at: a quick look on the way in,
/// a wander between looks held 0.6 to 1.4s, and an ease back home on leave.
/// Writes transforms straight onto the eye groups, so a frame renders nothing.
function useRoll(
  name: keyof typeof SHAPE_PATHS,
  eyes: React.RefObject<(SVGGElement | null)[]>,
  setRolling: (on: boolean) => void,
) {
  const state = useRef<{ frame: number; from: Gaze; to: Gaze; at: number; span: number; hold: number; leaving: boolean } | null>(null);
  const centres = useMemo<[number, number][]>(
    () => [
      [50 - EYE.gap / 2 - EYE.width / 2, EYE_CENTRE[name]],
      [50 + EYE.gap / 2 + EYE.width / 2, EYE_CENTRE[name]],
    ],
    [name],
  );
  useEffect(() => () => cancelAnimationFrame(state.current?.frame ?? 0), []);

  const paint = (gaze: Gaze) => {
    centres.forEach((centre, i) => {
      const m = eyeTransform(centre, gaze).map((v) => v.toFixed(3));
      eyes.current?.[i]?.setAttribute("transform", `matrix(${m.join(" ")})`);
    });
  };

  const tick = (now: number) => {
    const s = state.current;
    if (!s) return;
    const t = Math.min((now - s.at) / s.span, 1);
    const k = ease(t);
    const gaze = { yaw: s.from.yaw + (s.to.yaw - s.from.yaw) * k, pitch: s.from.pitch + (s.to.pitch - s.from.pitch) * k };
    paint(gaze);
    if (t >= 1 && s.leaving) {
      eyes.current?.forEach((el) => el?.removeAttribute("transform"));
      state.current = null;
      setRolling(false);
      return;
    }
    if (t >= 1 && now - s.at - s.span > s.hold) {
      const next = LOOKS.filter((g) => g !== s.to)[Math.floor(Math.random() * (LOOKS.length - 1))];
      Object.assign(s, { from: s.to, to: next, at: now, span: 300 + Math.random() * 500, hold: 600 + Math.random() * 800 });
    }
    s.frame = requestAnimationFrame(tick);
  };

  const current = (): Gaze => {
    const s = state.current;
    if (!s) return { yaw: 0, pitch: 0 };
    const k = ease(Math.min((performance.now() - s.at) / s.span, 1));
    return { yaw: s.from.yaw + (s.to.yaw - s.from.yaw) * k, pitch: s.from.pitch + (s.to.pitch - s.from.pitch) * k };
  };

  return {
    start: () => {
      const from = current();
      cancelAnimationFrame(state.current?.frame ?? 0);
      const to = LOOKS[Math.floor(Math.random() * LOOKS.length)];
      state.current = { frame: 0, from, to, at: performance.now(), span: 150, hold: 600 + Math.random() * 800, leaving: false };
      setRolling(true);
      state.current.frame = requestAnimationFrame(tick);
    },
    stop: () => {
      if (!state.current) return;
      const from = current();
      Object.assign(state.current, { from, to: { yaw: 0, pitch: 0 }, at: performance.now(), span: 200, leaving: true });
    },
  };
}
