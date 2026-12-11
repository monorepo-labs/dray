import { useEffect, useId, useMemo, useRef, useState } from "react";

import { SHAPES, seededAvatar } from "@/lib/botAvatar";
import { EYE, EYE_CENTRE, SHAPE_BOUNDS, SHAPE_PATHS } from "@/lib/botShapes";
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

/// One dark ink for every flat face's eyes, so they read on white and yellow alike.
const EYE_INK = "#202020";

/// How a face is painted: the palette's flat fill, or the glossy take after
/// Yogesh's reference: lighter top left, deeper at the foot, a soft glow
/// inside the edge and a coloured shadow under it.
export type FaceFinish = "flat" | "gradient";

/// Colours too pale for light eyes, which keep dark ones in the gradient finish.
const PALE = new Set([360, 362]);

const mix = (colour: string, other: string, amount: number) => `color-mix(in oklab, ${colour}, ${other} ${amount}%)`;

/// The stops of a glossy body, top left first. White shades white to a light
/// grey, so it reads as a soft ball rather than white on white.
function glossStops(hue: number): [string, string, string] {
  const base = bodyColour(hue);
  if (hue === WHITE) return ["#ffffff", "#ececee", "#c4c4c8"];
  return [mix(base, "white", 45), base, mix(base, "black", 22)];
}

/// A picker swatch in the same finish as the faces.
export function swatchBackground(hue: number, finish: FaceFinish = "flat"): string {
  if (finish === "flat") return bodyColour(hue);
  const [light, mid, deep] = glossStops(hue);
  return `radial-gradient(circle at 32% 24%, ${light}, ${mid} 55%, ${deep})`;
}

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
  finish = "flat",
}: {
  seed: string;
  avatar: Avatar | null | undefined;
  className?: string;
  motion?: FaceMotion;
  finish?: FaceFinish;
}) {
  const face = avatar ?? seededAvatar(seed);
  const name = isShape(face.shape) ? face.shape : "round";
  const top = EYE_CENTRE[name] - EYE.height / 2;
  const eyes = useRef<(SVGGElement | null)[]>([]);
  const [rolling, setRolling] = useState(false);
  const roll = useRoll(name, eyes, setRolling);
  // Faces side by side must not breathe and blink in step.
  const delay = useMemo(() => `${-(hashSeed(seed) % 5000) / 1000}s`, [seed]);
  // useId hands out characters a url(#…) reference trips on.
  const id = `bf${useId().replace(/[^a-zA-Z0-9]/g, "")}`;
  const gloss = finish === "gradient";
  const [light, mid, deep] = glossStops(face.hue);
  const [left, right, , bottom] = SHAPE_BOUNDS[name];
  const lightEyes = gloss && !PALE.has(face.hue);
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
      // The gradient finish's shadow and glow reach past the box.
      overflow={gloss ? "visible" : undefined}
    >
      {gloss && (
        <>
          <defs>
            <radialGradient id={`${id}b`} cx="0.32" cy="0.22" r="0.95">
              <stop offset="0" style={{ stopColor: light }} />
              <stop offset="0.55" style={{ stopColor: mid }} />
              <stop offset="1" style={{ stopColor: deep }} />
            </radialGradient>
            <linearGradient id={`${id}e`} x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" stopColor="white" stopOpacity="0.95" />
              <stop offset="1" stopColor="white" stopOpacity="0.72" />
            </linearGradient>
            <clipPath id={`${id}c`}>
              <path d={SHAPE_PATHS[name]} />
            </clipPath>
            <filter id={`${id}g`} x="-20%" y="-20%" width="140%" height="140%">
              <feGaussianBlur stdDeviation="3" />
            </filter>
            <filter id={`${id}s`} x="-50%" y="-200%" width="200%" height="500%">
              <feGaussianBlur stdDeviation="3.5" />
            </filter>
          </defs>
          <ellipse
            cx="50"
            cy={bottom + 4}
            rx={(right - left) * 0.34}
            ry="4.5"
            style={{ fill: mid }}
            opacity="0.45"
            filter={`url(#${id}s)`}
          />
        </>
      )}
      <g className="bf-breathe">
        {/* White alone gets a hairline flat, or it melts into a light background. */}
        <path
          d={SHAPE_PATHS[name]}
          fill={gloss ? `url(#${id}b)` : bodyColour(face.hue)}
          {...(face.hue === WHITE && !gloss && { stroke: "rgb(0 0 0 / 0.14)", strokeWidth: 2, paintOrder: "stroke" })}
        />
        {gloss && (
          <path
            d={SHAPE_PATHS[name]}
            fill="none"
            strokeWidth="9"
            style={{ stroke: face.hue === WHITE ? "#ffffff" : mix(light, "white", 30) }}
            opacity="0.7"
            clipPath={`url(#${id}c)`}
            filter={`url(#${id}g)`}
          />
        )}
        <g className="bf-glance">
          {[50 - EYE.gap / 2 - EYE.width, 50 + EYE.gap / 2].map((x, i) => (
            <g key={x} ref={(el) => void (eyes.current[i] = el)}>
              <rect className="bf-blink" x={x} y={top} width={EYE.width} height={EYE.height} rx={EYE.width / 2} fill={lightEyes ? `url(#${id}e)` : gloss ? "#1d2440" : EYE_INK} />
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

/// Degrees: `yaw` turns right, `pitch` tips up, `roll` tilts the face
/// anticlockwise, which Grok Bot's does through its whole look-around.
type Gaze = { yaw: number; pitch: number; roll: number };
type Affine = [number, number, number, number, number, number];

/// The look-around a pointed-at face plays, the same every time: the eye path
/// from Grok Bot's video, measured off its frames and turned into angles, each
/// look glided to and held. Its moves are slower than the video's, whose first
/// was a 0.2s jump. After the last look it goes round again from the second.
/// Where the pointer is plays no part: the video's eyes never followed it.
/// Yaw and pitch are solved so the eyes, once tilted, land where the video's do.
const PATH: { to: Gaze; move: number; hold: number }[] = [
  { to: { yaw: 26, pitch: 12, roll: 28 }, move: 600, hold: 400 },
  { to: { yaw: 17, pitch: 28, roll: 28 }, move: 700, hold: 300 },
  { to: { yaw: 2, pitch: 5, roll: 18 }, move: 700, hold: 700 },
  { to: { yaw: 32, pitch: -5, roll: 22 }, move: 900, hold: 1000 },
  { to: { yaw: 27, pitch: 12, roll: 32 }, move: 700, hold: 600 },
];
const HOME: Gaze = { yaw: 0, pitch: 0, roll: 0 };

function turn([x, y, z]: number[], { yaw, pitch, roll }: Gaze): [number, number] {
  const [a, b, c] = [(yaw * Math.PI) / 180, (pitch * Math.PI) / 180, (-roll * Math.PI) / 180];
  const x1 = x * Math.cos(a) + z * Math.sin(a);
  const z1 = -x * Math.sin(a) + z * Math.cos(a);
  const y2 = y * Math.cos(b) - z1 * Math.sin(b);
  return [50 + x1 * Math.cos(c) - y2 * Math.sin(c), 50 + x1 * Math.sin(c) + y2 * Math.cos(c)];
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
  return compose(eyeFrame(centre, gaze), invert(eyeFrame(centre, HOME)));
}

/// Ease-in-out cubic: every glide starts and lands at rest.
const ease = (t: number) => (t < 0.5 ? 4 * t * t * t : 1 - (-2 * t + 2) ** 3 / 2);

/// Drives the eyes while the face is pointed at, along `PATH`, and glides them
/// home in 0.5s on leave. Reads no pointer position, only that one arrived or
/// left. Writes transforms straight onto the eye groups, so a frame renders
/// nothing.
function useRoll(
  name: keyof typeof SHAPE_PATHS,
  eyes: React.RefObject<(SVGGElement | null)[]>,
  setRolling: (on: boolean) => void,
) {
  const state = useRef<{ frame: number; from: Gaze; to: Gaze; at: number; move: number; hold: number; step: number } | null>(
    null,
  );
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

  const at = (now: number): Gaze => {
    const s = state.current;
    if (!s) return HOME;
    const k = ease(Math.min(Math.max((now - s.at) / s.move, 0), 1));
    const lerp = (key: keyof Gaze) => s.from[key] + (s.to[key] - s.from[key]) * k;
    return { yaw: lerp("yaw"), pitch: lerp("pitch"), roll: lerp("roll") };
  };

  const tick = (now: number) => {
    const s = state.current;
    if (!s) return;
    paint(at(now));
    const done = now - s.at >= s.move;
    if (done && s.step < 0) {
      eyes.current?.forEach((el) => el?.removeAttribute("transform"));
      state.current = null;
      setRolling(false);
      return;
    }
    if (done && now - s.at >= s.move + s.hold) {
      const step = s.step + 1 < PATH.length ? s.step + 1 : 1;
      Object.assign(s, { from: s.to, to: PATH[step].to, at: now, move: PATH[step].move, hold: PATH[step].hold, step });
    }
    s.frame = requestAnimationFrame(tick);
  };

  return {
    start: () => {
      const now = performance.now();
      const from = at(now);
      cancelAnimationFrame(state.current?.frame ?? 0);
      state.current = { frame: 0, from, to: PATH[0].to, at: now, move: PATH[0].move, hold: PATH[0].hold, step: 0 };
      setRolling(true);
      state.current.frame = requestAnimationFrame(tick);
    },
    stop: () => {
      const s = state.current;
      if (!s) return;
      const now = performance.now();
      Object.assign(s, { from: at(now), to: HOME, at: now, move: 500, hold: 0, step: -1 });
    },
  };
}
