"use client";

import { useEffect, useRef, useState, type CSSProperties } from "react";
import { AGENTS } from "@/components/home/agents";
import { CARD, CARD_TEXT, GRID, Section, Title } from "@/components/home/Section";

// Every agent in the ACP registry that isn't one of the eight built in, by its
// registry id. Their marks are the registry's own single-colour SVGs, kept in
// public/acp: its CDN sends no CORS header, and Firefox, as the spec says,
// draws no cross-origin mask image without one.
const ACP = [
  "amp-acp", "auggie", "autohand", "bob", "cline", "codebuddy-code", "cortex-code", "corust-agent", "crow-cli", "cursor",
  "deepagents", "devin", "dimcode", "dirac", "factory-droid", "fast-agent", "gemini", "github-copilot-cli", "gitlab-duo",
  "glm-acp-agent", "goose", "harn", "junie", "kilo", "kimchi", "kimi-code", "kiro", "minimax-code", "minion-code",
  "mistral-vibe", "muse-code", "nova", "poolside", "qoder", "qwen-code", "sigit", "stakpak", "vtcode",
];

/// The agents a reader already pays for: a title, two rows of logo cards, the
/// ACP marks on a globe under them, and the blue pixel field spilling off the
/// rows' corner. Every mark lights row by row from the top once in view, and
/// the globe turns toward the pointer so marks at its edge come round.
export function Subscriptions() {
  const { ref, on, still } = useOnceInView();
  const { wall, marks } = useGlobe(still);
  return (
    <Section id="subscriptions" className="py-20">
      <PixelField viewBox="0 0 480 300" className="pointer-events-none absolute top-0 left-[720px] h-[300px] w-[480px] max-lg:hidden" />
      <Title lead="Bring your own agent subscription." />
      <div ref={ref} className={`relative grid-cols-2 sm:grid-cols-4 ${GRID}`}>
        {AGENTS.map(([name, glyph], i) => (
          <div key={name} className={`flex h-[132px] flex-col justify-between p-6 sm:h-[180px] ${CARD}`}>
            <span className="w-fit" style={light(on, still, Math.floor(i / 4), { filter: "grayscale(1)", opacity: 0.35 }, { filter: "grayscale(0)", opacity: 1 })}>
              {glyph}
            </span>
            <span className={CARD_TEXT}>{name}</span>
          </div>
        ))}
        <div ref={wall} className={`col-span-full flex h-[300px] flex-col justify-between overflow-hidden pb-6 ${CARD}`}>
          <div className="relative flex-1 text-[#CFCFCF] light:text-[#52525B]">
            {SPOTS.map((s, i) => {
              const mask = `url("/acp/${s.id}.svg") center / contain no-repeat`;
              return (
                <span
                  key={s.id}
                  ref={(n) => {
                    marks.current[i] = n;
                  }}
                  className="absolute top-1/2 left-1/2 block size-10 origin-center"
                  style={place(s, { yaw: 0, pitch: TILT }, RX_AT_REST, RY)}
                >
                  <span
                    title={s.id}
                    className="block size-full bg-current"
                    style={{ mask, WebkitMask: mask, ...light(on, still, TILE_ROWS + s.row, { opacity: 0.22 }, { opacity: 1 }) }}
                  />
                </span>
              );
            })}
          </div>
          <span className={`px-6 ${CARD_TEXT}`}>Any ACP agent, even your own</span>
        </div>
      </div>
    </Section>
  );
}

/// Plays once: off until the grid is a third on screen, then on for good.
/// Reduced motion lands on the final state with no transition.
function useOnceInView() {
  const ref = useRef<HTMLDivElement>(null);
  const [on, setOn] = useState(false);
  const [still, setStill] = useState(false);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
      setStill(true);
      setOn(true);
      return;
    }
    const io = new IntersectionObserver(
      ([entry]) => {
        if (!entry.isIntersecting) return;
        setOn(true);
        io.disconnect();
      },
      { threshold: 0.35 },
    );
    io.observe(el);
    return () => io.disconnect();
  }, []);
  return { ref, on, still };
}

// The wave: top row to bottom over the whole grid, the two rows of tiles and
// then the wall's three, each taking 0.3s to light and each row starting 0.12s
// after the one above, so everything is lit in under 0.8s.
const LIGHT_MS = 300;
const ROW_MS = 120;
const TILE_ROWS = 2;

function light(on: boolean, still: boolean, row: number, off: CSSProperties, lit: CSSProperties): CSSProperties {
  return {
    ...(on ? lit : off),
    transition: still ? "none" : `filter ${LIGHT_MS}ms ease-out ${row * ROW_MS}ms, opacity ${LIGHT_MS}ms ease-out ${row * ROW_MS}ms`,
  };
}

// The wall as a band round a globe: three rows of marks at these latitudes,
// spaced in longitude so the outer ones sit at the limb, half turned away.
const LATS = [-0.36, 0, 0.36];
const LON_STEP = 0.235;
const ROWS = [ACP.slice(0, 13), ACP.slice(13, 26), ACP.slice(26)];
const SPOTS = ROWS.flatMap((row, r) =>
  row.map((id, i) => ({ id, row: r, lat: LATS[r], lon: (i - (row.length - 1) / 2 + (r === 1 ? 0.5 : 0)) * LON_STEP })),
);
// How far the pointer turns it, in radians, at the wall's very edge.
const MAX_YAW = 0.6;
const MAX_PITCH = 0.2;
// Tipped toward the reader at rest, so the rows bow like lines of latitude.
const TILT = 0.16;
const MARK = 40;
const RY = 185;
// The server's guess at the wall's half-width; the first frame measures the real one.
const RX_AT_REST = 552;
// The 960 wall's own radius. A narrower wall shrinks its marks with it, down
// to MIN_SIZE, so a row on a phone still fits without piling up.
const RX_FULL = 456;
const MIN_SIZE = 0.6;

type Turn = { yaw: number; pitch: number };

/// Where a mark lands with the globe turned `turn`: its offset from the wall's
/// centre (lowered by the rest tilt, so the wall sits centred), its size, and
/// how much it fades for facing away.
function place(s: (typeof SPOTS)[number], turn: Turn, rx: number, ry: number): CSSProperties {
  const size = Math.min(1, Math.max(MIN_SIZE, rx / RX_FULL));
  const x = Math.cos(s.lat) * Math.sin(s.lon);
  const y = Math.sin(s.lat);
  const z = Math.cos(s.lat) * Math.cos(s.lon);
  const x1 = x * Math.cos(turn.yaw) + z * Math.sin(turn.yaw);
  const z1 = z * Math.cos(turn.yaw) - x * Math.sin(turn.yaw);
  const y2 = y * Math.cos(turn.pitch) - z1 * Math.sin(turn.pitch);
  const z2 = y * Math.sin(turn.pitch) + z1 * Math.cos(turn.pitch);
  const scale = (0.45 + 0.55 * Math.max(z2, 0)) * size;
  return {
    transform: `translate(${(x1 * rx - MARK / 2).toFixed(1)}px, ${(y2 * ry + ry * Math.sin(TILT) - MARK / 2).toFixed(1)}px) scale(${scale.toFixed(3)})`,
    opacity: Math.min(1, Math.max(0, (z2 - 0.08) / 0.45)).toFixed(3),
  };
}

/// Turns the globe toward the pointer while it is over the wall, easing back
/// to face front when it leaves. Writes straight to the marks, never React,
/// and redraws when the wall's width changes. Under reduced motion it still
/// measures the wall, or the rest guess clips a narrow one, but never turns.
function useGlobe(still: boolean) {
  const wall = useRef<HTMLDivElement>(null);
  const marks = useRef<(HTMLSpanElement | null)[]>([]);
  useEffect(() => {
    const el = wall.current;
    if (!el) return;
    const now: Turn = { yaw: 0, pitch: TILT };
    const goal: Turn = { yaw: 0, pitch: TILT };
    let frame = 0;
    const draw = () => {
      now.yaw += (goal.yaw - now.yaw) * 0.12;
      now.pitch += (goal.pitch - now.pitch) * 0.12;
      const rx = el.clientWidth / 2 - 24;
      SPOTS.forEach((s, i) => Object.assign(marks.current[i]?.style ?? {}, place(s, now, rx, RY)));
      const done = Math.abs(goal.yaw - now.yaw) < 1e-3 && Math.abs(goal.pitch - now.pitch) < 1e-3;
      frame = done ? 0 : requestAnimationFrame(draw);
    };
    const aim = (yaw: number, pitch: number) => {
      goal.yaw = yaw;
      goal.pitch = pitch;
      if (!frame) frame = requestAnimationFrame(draw);
    };
    const move = (e: PointerEvent) => {
      const r = el.getBoundingClientRect();
      const px = ((e.clientX - r.left) / r.width) * 2 - 1;
      const py = ((e.clientY - r.top) / r.height) * 2 - 1;
      aim(-px * MAX_YAW, TILT + py * MAX_PITCH);
    };
    const leave = () => aim(0, TILT);
    // Fires once on observe too, which is the first measured draw.
    const resize = new ResizeObserver(() => aim(goal.yaw, goal.pitch));
    resize.observe(el);
    if (!still) {
      el.addEventListener("pointermove", move);
      el.addEventListener("pointerleave", leave);
    }
    return () => {
      cancelAnimationFrame(frame);
      resize.disconnect();
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerleave", leave);
    };
  }, [still]);
  return { wall, marks };
}

// [column, row, shade] on a 20px grid, drawn once in Paper and kept as drawn:
// a cluster rising from the cards' top-right corner, brightest nearest it.
const SHADES = ["#08066B", "#0B09A0", "#110ED0", "#1612F8", "#3B38FF"];
const PIXELS = [
  [6,0,1],[7,0,2],[8,0,2],[11,0,3],[17,0,1],[4,1,1],[5,1,1],[7,1,2],[9,1,2],[11,1,2],[15,1,1],[16,1,2],[18,1,1],[19,1,0],
  [8,2,2],[12,2,3],[14,2,3],[15,2,3],[16,2,2],[17,2,2],[20,2,1],[6,3,2],[7,3,3],[8,3,2],[9,3,4],[10,3,3],[11,3,3],[13,3,3],
  [15,3,2],[4,4,2],[5,4,2],[6,4,3],[9,4,4],[10,4,4],[11,4,3],[13,4,4],[14,4,4],[15,4,3],[17,4,3],[20,4,1],[21,4,0],[7,5,3],
  [11,5,4],[12,5,4],[13,5,4],[14,5,4],[15,5,3],[12,6,4],[13,6,4],[16,6,2],[18,6,1],[13,7,3],[15,7,3],[18,7,2],[19,7,1],
  [12,8,4],[13,8,4],[14,8,2],[12,9,3],[13,9,3],[14,9,2],[15,9,2],[12,10,3],[13,10,2],[14,10,2],[12,11,2],[12,13,2],[13,13,1],
];

/// The heart: off the column's right edge on wide screens, where it bleeds
/// toward the page edge and the cards sit over what would fall behind them.
function PixelField({ viewBox, className }: { viewBox: string; className: string }) {
  return (
    <svg aria-hidden viewBox={viewBox} preserveAspectRatio="xMidYMid meet" className={className}>
      {PIXELS.map(([x, y, s]) => (
        <rect key={`${x}-${y}`} x={x * 20} y={y * 20} width="20" height="20" fill={SHADES[s]} />
      ))}
    </svg>
  );
}
