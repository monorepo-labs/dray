import { useEffect, useId, useMemo, useRef, useState } from "react";

import { SHAPES, seededAvatar } from "@/lib/botAvatar";
import { EYE, EYE_CENTRE, SHAPE_PATHS } from "@/lib/botShapes";
import { cn } from "@/lib/utils";
import type { BotAvatar as Avatar } from "@/types/events";
import "./BotFace.css";

/// Every shape a face can take, in picker order: Blobatar's nine, then the
/// clover, ghost and brain it never had.
export const FACE_SHAPES = [...SHAPES.map((s) => s.name), "clover", "ghost", "brain"] as const;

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
/// inside the edge.
export type FaceFinish = "flat" | "gradient";

/// Colours too pale for light eyes, which keep dark ones in the gradient finish.
const PALE = new Set([360, 362]);

const mix = (colour: string, other: string, amount: number) => `color-mix(in oklab, ${colour}, ${other} ${amount}%)`;

/// The stops of a glossy body, top left first. White shades white to a light
/// grey, so it reads as a soft ball rather than white on white.
function glossStops(hue: number): [string, string, string] {
  const base = bodyColour(hue);
  if (hue === WHITE) return ["#ffffff", "#e3e3e8", "#a3a3ad"];
  return [mix(base, "white", 45), base, mix(base, "black", 22)];
}

/// A picker swatch in the same finish as the faces.
export function swatchBackground(hue: number, finish: FaceFinish = "flat"): string {
  if (finish === "flat") return bodyColour(hue);
  const [light, mid, deep] = glossStops(hue);
  return `radial-gradient(circle at 32% 24%, ${light}, ${mid} 55%, ${deep})`;
}

/// How a face moves: `full` at chat-header and dialog sizes, `subtle` at row
/// sizes, where the same motion reads as twitching. Without one it is still
/// whatever its state, and its eyes do not follow the pointer.
export type FaceMotion = "full" | "subtle";

/// What the bot is doing, as its face shows it: `idle` holds still,
/// `attention` breathes, glances and blinks, and `working` does the same at
/// half the reach beside a three-dot typing bubble.
export type FaceState = "idle" | "working" | "attention";

/// A bot's face drawn from our own shapes: an upright body and two upright
/// pill eyes, the same size on every shape. A bot with no pick takes one
/// seeded from `seed`. With `motion` it moves as its `state` says, and its
/// eyes follow the pointer while it is over the face. `pace`, 0 to 1, takes
/// needs-attention from chill to urgent.
export default function BotFace({
  seed,
  avatar,
  className,
  motion,
  finish = "flat",
  state = "idle",
  pace = 0.5,
}: {
  seed: string;
  avatar: Avatar | null | undefined;
  className?: string;
  motion?: FaceMotion;
  finish?: FaceFinish;
  state?: FaceState;
  pace?: number;
}) {
  const face = avatar ?? seededAvatar(seed);
  const name = isShape(face.shape) ? face.shape : "round";
  const top = EYE_CENTRE[name] - EYE.height / 2;
  const eyes = useRef<(SVGGElement | null)[]>([]);
  const [rolling, setRolling] = useState(false);
  const follow = useFollow(name, eyes, setRolling);
  // Faces side by side must not breathe and blink in step.
  const delay = useMemo(() => `${-(hashSeed(seed) % 5000) / 1000}s`, [seed]);
  // useId hands out characters a url(#…) reference trips on.
  const id = `bf${useId().replace(/[^a-zA-Z0-9]/g, "")}`;
  const gloss = finish === "gradient";
  const [light, mid, deep] = glossStops(face.hue);
  const lightEyes = gloss && !PALE.has(face.hue);
  return (
    <svg
      viewBox="0 0 100 100"
      aria-hidden
      className={cn("bot-face shrink-0", className)}
      data-motion={motion}
      data-state={state}
      data-rolling={rolling || undefined}
      style={{ "--bf-delay": delay, ...paceVars(motion, state === "working" ? null : pace) } as React.CSSProperties}
      onPointerEnter={motion ? follow.track : undefined}
      onPointerMove={motion ? follow.track : undefined}
      onPointerLeave={motion ? follow.home : undefined}
      // The breath grows a body that fills its box past the box's edge.
      overflow="visible"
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
          </defs>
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
            style={{ stroke: face.hue === WHITE ? "#d8d8de" : mix(light, "white", 30) }}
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
      {state === "working" && <TypingBubble small={motion === "subtle"} />}
    </svg>
  );
}

/// Three dots in a bubble at the face's bottom right, over its edge, the way
/// a chat shows someone typing. Larger against the face at row sizes, so its
/// dots still read at 16px. White with a hairline, so it holds on light and
/// dark alike.
function TypingBubble({ small }: { small: boolean }) {
  const k = small ? 1.35 : 1;
  const [w, h] = [34 * k, 19 * k];
  const [x, y] = [104 - w, 100 - h];
  return (
    <g>
      <rect x={x} y={y} width={w} height={h} rx={h / 2} fill="#ffffff" stroke="rgb(0 0 0 / 0.18)" strokeWidth={1.5} />
      {[-1, 0, 1].map((i) => (
        <circle key={i} className="bf-dot" cx={x + w / 2 + i * 9 * k} cy={y + h / 2} r={3.2 * k} fill="#5f5f66" />
      ))}
    </g>
  );
}

/// The CSS variables that size and time a face's motion. Pace runs the
/// needs-attention cycle from half speed (10s breath, 4s blink: barely
/// moving) through Grok Bot's own (5s, 2s) to double (2.5s, 1s), and its reach
/// from 0.6 to 1.4 of Grok Bot's. No pace, as when working, is Grok Bot's
/// speed at half its reach. Row sizes move at 0.4 of the reach.
function paceVars(motion: FaceMotion | undefined, pace: number | null) {
  const size = motion === "subtle" ? 0.4 : 1;
  const speed = pace === null ? 1 : 2 ** (2 * (pace - 0.5));
  const reach = (pace === null ? 0.5 : 0.6 + 0.8 * pace) * size;
  return {
    "--bf-amp": size,
    "--bf-cycle": `${(5 / speed).toFixed(2)}s`,
    "--bf-blink": `${(2 / speed).toFixed(2)}s`,
    "--bf-breathe": (1 + 0.075 * reach).toFixed(4),
    "--bf-left": `${(-6 * reach).toFixed(2)}px`,
    "--bf-right": `${(4 * reach).toFixed(2)}px`,
  };
}

function hashSeed(seed: string): number {
  let hash = 0;
  for (const ch of seed) hash = (Math.imul(hash, 31) + ch.charCodeAt(0)) >>> 0;
  return hash;
}

/// The face as a ball turning: the eyes sit on a sphere of this radius about
/// the box's centre, so a turn slides them toward an edge, tilts them and
/// narrows the far one, as Grok Bot's face does.
const SPHERE = 36;

/// Degrees: `yaw` turns right, `pitch` tips up, `roll` tilts the face
/// anticlockwise, as Grok Bot's does when it looks aside.
type Gaze = { yaw: number; pitch: number; roll: number };
type Affine = [number, number, number, number, number, number];

/// How far the eyes turn with the pointer at the face's edge, in degrees, and
/// how much the face tilts per degree of turn, after Grok Bot's.
const REACH = 32;
const TILT = 0.6;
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

/// The stiffness of the eyes' spring toward the pointer, in rad/s. Critically
/// damped, so they never overshoot: halfway in 35ms, 90% in 81ms, within 2% by
/// 121ms. A spring keeps its speed through a new pointer move, where easing
/// toward each new target restarted from a standstill and read as a stutter.
const SPRING = 48;

/// Drives the eyes while the pointer is over the face: they turn toward it,
/// eased every frame, and glide home once it leaves. Writes transforms
/// straight onto the eye groups, so a frame renders nothing.
function useFollow(
  name: keyof typeof SHAPE_PATHS,
  eyes: React.RefObject<(SVGGElement | null)[]>,
  setRolling: (on: boolean) => void,
) {
  const state = useRef<{ frame: number; gaze: Gaze; speed: Gaze; target: Gaze; last: number } | null>(null);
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
    // A tab in the background hands back one long frame; cap it.
    const dt = Math.min(now - s.last, 64) / 1000;
    s.last = now;
    // The exact step of a critically damped spring, so no frame rate can
    // make it ring or blow up.
    const decay = Math.exp(-SPRING * dt);
    let rest = 0;
    for (const key of ["yaw", "pitch", "roll"] as const) {
      const off = s.gaze[key] - s.target[key];
      const v = s.speed[key];
      const pull = v + SPRING * off;
      s.gaze[key] = s.target[key] + (off + pull * dt) * decay;
      s.speed[key] = (v - SPRING * pull * dt) * decay;
      rest += Math.abs(s.gaze[key] - s.target[key]) + Math.abs(s.speed[key]) / SPRING;
    }
    paint(s.gaze);
    const settled = rest < 0.05;
    if (settled && s.target === HOME) {
      eyes.current?.forEach((el) => el?.removeAttribute("transform"));
      state.current = null;
      setRolling(false);
      return;
    }
    s.frame = requestAnimationFrame(tick);
  };

  return {
    track: (event: React.PointerEvent<SVGSVGElement>) => {
      const box = event.currentTarget.getBoundingClientRect();
      const clamp = (v: number) => Math.max(-1, Math.min(1, v));
      const x = clamp(((event.clientX - box.left) / box.width - 0.5) * 2);
      const y = clamp(((event.clientY - box.top) / box.height - 0.5) * 2);
      const target = { yaw: x * REACH, pitch: -y * REACH, roll: x * REACH * TILT };
      if (state.current) {
        state.current.target = target;
        return;
      }
      state.current = { frame: 0, gaze: { ...HOME }, speed: { ...HOME }, target, last: performance.now() };
      setRolling(true);
      state.current.frame = requestAnimationFrame(tick);
    },
    home: () => {
      if (state.current) state.current.target = HOME;
    },
  };
}
