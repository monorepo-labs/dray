import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";

import { type Colour, bodyColour, colourOf, seededAvatar, shapeOf } from "@/lib/botAvatar";
import { EYES, SHAPE_PATHS } from "@/lib/botShapes";
import { type FaceFinish, useFaceFinish } from "@/lib/faceFinish";
import { cn } from "@/lib/utils";
import type { BotAvatar as Avatar } from "@/types/events";
import "./BotFace.css";

/// One dark ink for every flat face's eyes, so they read on white and yellow alike.
const EYE_INK = "#202020";

/// Colours too pale for light eyes, which keep dark ones in the gradient finish
/// whatever the theme.
const PALE = new Set(["white", "yellow"]);

const mix = (colour: string, other: string, amount: number) => `color-mix(in oklab, ${colour}, ${other} ${amount}%)`;

/// The stops of a glossy body, top left first. White shades white to a light
/// grey, so it reads as a soft ball rather than white on white.
function glossStops(avatar: Avatar): [string, string, string] {
  // Pearly, after Yogesh's reference but half as tinted: a hint of blue
  // through lavender, its edge glow faintly pink. Through variables, so the dark theme can deepen them
  // (BotFace.css).
  if (colourOf(avatar)?.name === "white")
    return ["#ffffff", "var(--bf-white-mid, #e5e7f2)", "var(--bf-white-deep, #acb0cc)"];
  const base = bodyColour(avatar);
  return [mix(base, "white", GLOW.highlight), base, mix(base, "black", 22)];
}

/// The highlight's share of white and the edge glow's opacity: Yogesh's pick
/// in the app, about a quarter softer than the first take (45, 0.7).
const GLOW = { highlight: 34, rim: 0.53 };

/// A picker swatch in the same finish as the faces.
export function swatchBackground(colour: Colour, finish: FaceFinish = "gradient"): string {
  const avatar = { shape: "round", hue: colour.hue, colour: colour.name };
  if (finish === "flat") return colour.fill;
  const [light, mid, deep] = glossStops(avatar);
  return `radial-gradient(circle at 32% 24%, ${light}, ${mid} 55%, ${deep})`;
}

/// How a face moves: `full` at chat-header and dialog sizes, `subtle` at row
/// sizes, where the same motion reads as twitching, and `auto` either by the
/// size it is drawn at. Without one it is still whatever its state, and its
/// eyes do not follow the pointer.
export type FaceMotion = "full" | "subtle" | "auto";

/// The widest a face moves `subtle` at under `auto`.
const ROW_SIZE = 20;

/// What the bot is doing, as its face shows it: `idle` holds still,
/// `alive` breathes, glances and blinks, and `working` does the same at
/// half the reach, its eyes turned into three pulsing typing dots.
export type FaceState = "idle" | "working" | "alive";

/// A bot's face drawn from our own shapes: an upright body and two upright
/// pill eyes, the same size on every shape. A bot with no pick takes one
/// seeded from `seed`. With `motion` it moves as its `state` says, and its
/// eyes follow the pointer while it is over the face. `pace`, 0 to 1, takes
/// alive from chill to urgent. `clock`, a `performance.now()` time, runs the
/// breath and glance as if they started then, so faces mounted one after
/// another stay in step, while the blink counts from the face coming alive,
/// so one taking over never arrives blinking; `rareBlink` blinks half as
/// often at the same speed.
export default function BotFace({
  seed,
  avatar,
  className,
  motion,
  finish,
  state = "idle",
  pace = 0.5,
  clock,
  rareBlink = false,
}: {
  seed: string;
  avatar: Avatar | null | undefined;
  className?: string;
  motion?: FaceMotion;
  finish?: FaceFinish;
  state?: FaceState;
  pace?: number;
  clock?: number;
  rareBlink?: boolean;
}) {
  const face = avatar ?? seededAvatar(seed);
  const name = shapeOf(face);
  const devFinish = useFaceFinish();
  const svg = useRef<SVGSVGElement>(null);
  const [small, setSmall] = useState(motion === "subtle");
  useLayoutEffect(() => {
    if (motion === "auto") setSmall((svg.current?.getBoundingClientRect().width ?? 0) <= ROW_SIZE);
    else setSmall(motion === "subtle");
  }, [motion]);
  const moves = motion ? (small ? "subtle" : "full") : undefined;
  const EYE = EYES[name];
  const top = EYE.centre - EYE.height / 2;
  const eyes = useRef<(SVGGElement | null)[]>([]);
  const [rolling, setRolling] = useState(false);
  const grown = useRef<SVGGElement>(null);
  const follow = useFollow(name, eyes, grown, setRolling);
  // Faces side by side must not breathe and blink in step.
  // Read again when the motion starts, since a still face mounted earlier.
  const delay = useMemo(
    () => `${-(clock === undefined ? hashSeed(seed) % 5000 : performance.now() - clock) / 1000}s`,
    [seed, clock, moves],
  );
  // useId hands out characters a url(#…) reference trips on.
  const id = `bf${useId().replace(/[^a-zA-Z0-9]/g, "")}`;
  const gloss = (finish ?? devFinish) === "gradient";
  const colour = colourOf(face)?.name;
  const [light, mid, deep] = glossStops(face);
  const lightEyes = gloss && !PALE.has(colour ?? "");
  const eyeFill = lightEyes ? `url(#${id}e)` : gloss ? "#1d2440" : EYE_INK;
  // Flat eyes go light in the light theme too, bar on yellow; white is drawn
  // black there, so its eyes go light as well. Gradient eyes go dark in the
  // dark theme (BotFace.css).
  const ink = !gloss && colour !== "yellow" ? "bf-ink" : lightEyes ? "bf-gloss-ink" : undefined;
  return (
    <svg
      ref={svg}
      viewBox="0 0 100 100"
      aria-hidden
      className={cn("bot-face shrink-0", className)}
      data-motion={moves}
      data-state={state}
      data-rolling={rolling || undefined}
      data-blink={rareBlink ? "rare" : undefined}
      style={{ "--bf-delay": delay, "--bf-blink-delay": clock === undefined ? delay : "0s", ...paceVars(moves, state === "working" ? null : pace, rareBlink) } as React.CSSProperties}
      onPointerEnter={moves ? follow.track : undefined}
      onPointerMove={moves ? follow.track : undefined}
      onPointerLeave={moves ? follow.home : undefined}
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
      <g ref={grown}>
        <g className="bf-breathe">
          {/* White alone gets a hairline flat, or it melts into a light background. */}
          <path
            d={SHAPE_PATHS[name]}
            className={!gloss && colour === "white" ? "bf-white" : undefined}
            fill={gloss ? `url(#${id}b)` : bodyColour(face)}
            {...(colour === "white" && !gloss && { stroke: "rgb(0 0 0 / 0.14)", strokeWidth: 2, paintOrder: "stroke" })}
          />
          {gloss && (
            <path
              d={SHAPE_PATHS[name]}
              fill="none"
              strokeWidth="9"
              style={{ stroke: colour === "white" ? "var(--bf-white-rim, #e5cde3)" : mix(light, "white", 30) }}
              opacity={GLOW.rim}
              clipPath={`url(#${id}c)`}
              filter={`url(#${id}g)`}
            />
          )}
          <g className="bf-glance">
            {[50 - EYE.gap / 2 - EYE.width, 50 + EYE.gap / 2].map((x, i) => (
              <g key={x} ref={(el) => void (eyes.current[i] = el)}>
                <g className={i ? "bf-eye-r" : "bf-eye-l"}>
                  <rect className={cn("bf-blink", ink)} x={x} y={top} width={EYE.width} height={EYE.height} rx={EYE.width / 2} fill={eyeFill} />
                </g>
              </g>
            ))}
            {/* Third in the follow's list, so the typing dots turn with the pointer as the eyes do. */}
            <g ref={(el) => void (eyes.current[2] = el)}>
              <EyeDots eye={EYE} fill={eyeFill} ink={ink} />
            </g>
          </g>
        </g>
      </g>
    </svg>
  );
}

/// The eyes as a typing indicator: three dots in the eyes' place, the outer
/// two where the eyes squash down to, spread a little so a 16px face still
/// shows three. Always drawn, so BotFace.css can fade them in and out.
/// Sized off the face's own eyes: a dot a little wider than an eye, the outer
/// two a little past where the eyes were.
function EyeDots({ eye, fill, ink }: { eye: (typeof EYES)[keyof typeof EYES]; fill: string; ink?: string }) {
  const r = eye.width * 0.54;
  const step = (eye.gap + eye.width) / 2 + 3 * (eye.width / 12);
  return (
    <g className="bf-eye-dots">
      {[-1, 0, 1].map((i) => (
        <circle key={i} className={cn("bf-dot", ink)} cx={50 + i * step} cy={eye.centre} r={r} fill={fill} />
      ))}
    </g>
  );
}

/// The CSS variables that size and time a face's motion. Pace runs the
/// alive cycle from half speed (10s breath, 4s blink: barely
/// moving) through Grok Bot's own (5s, 2s) to double (2.5s, 1s), and its reach
/// from 0.6 to 1.4 of Grok Bot's. No pace, as when working, is Grok Bot's
/// speed at half its reach. Row sizes move at 0.4 of the reach.
function paceVars(motion: FaceMotion | undefined, pace: number | null, rareBlink: boolean) {
  const size = motion === "subtle" ? 0.4 : 1;
  const speed = pace === null ? 1 : 2 ** (2 * (pace - 0.5));
  const reach = (pace === null ? 0.5 : 0.6 + 0.8 * pace) * size;
  return {
    "--bf-amp": size,
    "--bf-cycle": `${(5 / speed).toFixed(2)}s`,
    "--bf-blink": `${((rareBlink ? 4 : 2) / speed).toFixed(2)}s`,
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

/// How much a pointed-at face grows, in percent, riding the eyes' spring.
const GROW = 6;

/// Everything the pointer moves: where the eyes look, and `grow`, in percent.
type Pose = Gaze & { grow: number };
const REST: Pose = { ...HOME, grow: 0 };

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

/// Drives the face while the pointer is over it: the eyes turn toward it and
/// the face grows a little, eased every frame, and both glide back once it
/// leaves. Writes transforms straight onto the eye and grow groups, so a frame
/// renders nothing.
function useFollow(
  name: keyof typeof SHAPE_PATHS,
  eyes: React.RefObject<(SVGGElement | null)[]>,
  grow: React.RefObject<SVGGElement | null>,
  setRolling: (on: boolean) => void,
) {
  const state = useRef<{ frame: number; pose: Pose; speed: Pose; target: Pose; last: number } | null>(null);
  const centres = useMemo<[number, number][]>(
    () => [
      [50 - EYES[name].gap / 2 - EYES[name].width / 2, EYES[name].centre],
      [50 + EYES[name].gap / 2 + EYES[name].width / 2, EYES[name].centre],
      [50, EYES[name].centre],
    ],
    [name],
  );
  useEffect(() => () => cancelAnimationFrame(state.current?.frame ?? 0), []);

  const paint = (pose: Pose) => {
    centres.forEach((centre, i) => {
      const m = eyeTransform(centre, pose).map((v) => v.toFixed(3));
      eyes.current?.[i]?.setAttribute("transform", `matrix(${m.join(" ")})`);
    });
    const k = (1 + pose.grow / 100).toFixed(4);
    grow.current?.setAttribute("transform", `translate(50 50) scale(${k}) translate(-50 -50)`);
  };

  const tick = (now: number) => {
    const s = state.current;
    if (!s) return;
    // A tab in the background hands back one long frame, so cap it; and a
    // frame's timestamp can fall before the pointer event that started the
    // spring, a negative step that blew the face up, so floor it at zero.
    const dt = Math.min(Math.max(now - s.last, 0), 64) / 1000;
    s.last = now;
    // The exact step of a critically damped spring, so no frame rate can
    // make it ring or blow up.
    const decay = Math.exp(-SPRING * dt);
    let rest = 0;
    for (const key of ["yaw", "pitch", "roll", "grow"] as const) {
      const off = s.pose[key] - s.target[key];
      const v = s.speed[key];
      const pull = v + SPRING * off;
      s.pose[key] = s.target[key] + (off + pull * dt) * decay;
      s.speed[key] = (v - SPRING * pull * dt) * decay;
      rest += Math.abs(s.pose[key] - s.target[key]) + Math.abs(s.speed[key]) / SPRING;
    }
    paint(s.pose);
    const settled = rest < 0.05;
    if (settled && s.target === REST) {
      eyes.current?.forEach((el) => el?.removeAttribute("transform"));
      grow.current?.removeAttribute("transform");
      state.current = null;
      setRolling(false);
      return;
    }
    // Settled on a still pointer: no frames until it moves or leaves.
    s.frame = settled ? 0 : requestAnimationFrame(tick);
  };

  const wake = (s: NonNullable<typeof state.current>) => {
    if (s.frame) return;
    s.last = performance.now();
    s.frame = requestAnimationFrame(tick);
  };

  return {
    track: (event: React.PointerEvent<SVGSVGElement>) => {
      if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
      const box = event.currentTarget.getBoundingClientRect();
      const clamp = (v: number) => Math.max(-1, Math.min(1, v));
      const x = clamp(((event.clientX - box.left) / box.width - 0.5) * 2);
      const y = clamp(((event.clientY - box.top) / box.height - 0.5) * 2);
      const target = { yaw: x * REACH, pitch: -y * REACH, roll: x * REACH * TILT, grow: GROW };
      if (state.current) {
        state.current.target = target;
        wake(state.current);
        return;
      }
      state.current = { frame: 0, pose: { ...REST }, speed: { ...REST }, target, last: performance.now() };
      setRolling(true);
      state.current.frame = requestAnimationFrame(tick);
    },
    home: () => {
      if (!state.current) return;
      state.current.target = REST;
      wake(state.current);
    },
  };
}
