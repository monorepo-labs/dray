import type { ReactNode } from "react";

import { BEFORE_AND_NOW } from "@/demo/whatsNewData";

/// The 0.53.0 highlight's picture, `?art=less-memory`, and the takes before it:
/// three with multipliers, `?art=less-memory-bars-1` to `-3`,
/// and the five before them, `?art=less-memory-1` to `-5`.
/// Each draws in card pixels: the 504×262.5 a What's New card leaves inside its
/// 24px padding, so a size here is the size a reader sees.

const W = 504;
const H = 262.5;
const BLUE = "#1414FF";
const PALE = "#EBEBFF";
const INK = "#0A0A0A";
const DIM = "#71717A";
/// Inter's cap height, which is what lines a big number up with an edge.
const CAP = 0.727;
const STRUCK = { textDecoration: "line-through", textDecorationThickness: 0.9 };

const { memory, longTask, openApp } = BEFORE_AND_NOW;
const SHARE = memory.now / memory.before;

const said = (n: number, unit: string) => `${n} ${unit}`;

function Sheet({ children }: { children: ReactNode }) {
  return (
    <svg aria-hidden viewBox={`0 0 ${W} ${H}`} width={352} height={(352 * H) / W} className="block overflow-visible">
      {children}
    </svg>
  );
}

function Word({
  x,
  y,
  size,
  fill = INK,
  end,
  struck,
  tight = -0.03,
  weight = 300,
  children,
}: {
  x: number;
  y: number;
  size: number;
  fill?: string;
  end?: boolean;
  struck?: boolean;
  tight?: number;
  weight?: number;
  children: ReactNode;
}) {
  return (
    <text
      x={x}
      y={y}
      fill={fill}
      textAnchor={end ? "end" : "start"}
      style={{ fontFamily: "Inter, sans-serif", fontWeight: weight, fontSize: size, letterSpacing: `${tight}em`, ...(struck && STRUCK) }}
    >
      {children}
    </text>
  );
}

/// A time as two quiet lines: its name, then what it takes now beside what it
/// took. `y` is the lower line's baseline.
function Time({ of, x, y, dim = DIM, ink = INK }: { of: typeof longTask | typeof openApp; x: number; y: number; dim?: string; ink?: string }) {
  return (
    <>
      <Word x={x} y={y - 25} size={15} fill={dim} tight={-0.01}>
        {of.label}
      </Word>
      <text x={x} y={y} style={{ fontFamily: "Inter, sans-serif", fontWeight: 300, letterSpacing: "-0.02em" }}>
        <tspan fill={ink} fontSize={22}>
          {said(of.now, of.unit)}
        </tspan>
        <tspan dx={8} fill={dim} fontSize={15} style={STRUCK}>
          {said(of.before, of.unit)}
        </tspan>
      </text>
    </>
  );
}

/// 1 · Memory as ground: the whole picture is what it took, the blue its true share
/// of that area.
function Ground() {
  const side = Math.sqrt(SHARE);
  const w = W * side;
  const h = H * side;
  return (
    <Sheet>
      <rect width={W} height={H} fill={PALE} />
      <rect y={H - h} width={w} height={h} fill={BLUE} />
      <Word x={16} y={20 + 92 * CAP} size={92} fill="#A3A3F5" tight={-0.055}>
        {said(memory.before, memory.unit)}
      </Word>
      <Word x={20} y={H - h + 20 + 15 * CAP} size={15} fill="#FFFFFF" tight={-0.01}>
        {memory.label}
      </Word>
      <Word x={18} y={H - 20} size={46} fill="#FFFFFF" tight={-0.045}>
        {said(memory.now, memory.unit)}
      </Word>
      <Time of={longTask} x={w + 26} y={H - 20} dim="#6A6AB8" />
      <Time of={openApp} x={w + 166} y={H - 20} dim="#6A6AB8" />
    </Sheet>
  );
}

/// 2 · Type alone: the number edge to edge, and a quiet line under its parts.
function Giant() {
  const size = 262;
  return (
    <Sheet>
      <Word x={-14.5} y={size * CAP} size={size} fill={BLUE} tight={-0.065}>
        {memory.now}
      </Word>
      <Word x={W + 1} y={size * CAP} size={102} fill={BLUE} end tight={-0.055}>
        {memory.unit}
      </Word>
      <Word x={0} y={H - 25} size={15} fill={DIM} tight={-0.01}>
        {memory.label}
      </Word>
      <Word x={-1} y={H} size={22} fill={DIM} struck tight={-0.02}>
        {said(memory.before, memory.unit)}
      </Word>
      <Time of={longTask} x={184} y={H} />
      <Time of={openApp} x={410} y={H} />
    </Sheet>
  );
}

/// 3 · 500 cells of memory: every one was full, 100 still are and the rest are
/// down to a speck.
function Cells() {
  const cols = 25;
  const rows = 20;
  const lit = cols * rows * SHARE;
  const high = 10;
  const cell = 11;
  const speck = 2.4;
  const pitch = (H - cell / 2 - speck / 2) / (rows - 1);
  const left = W - speck / 2 - cell / 2 - (cols - 1) * pitch;
  return (
    <Sheet>
      {Array.from({ length: cols * rows }, (_, i) => {
        const col = Math.floor(i / rows);
        const up = i % rows;
        const share = up < high ? Math.min(1, Math.max(0, lit - (col * high + up))) : 0;
        const side = share ? cell * Math.sqrt(share) : speck;
        return (
          <rect
            key={i}
            x={left + cell / 2 + col * pitch - side / 2}
            y={H - cell / 2 - up * pitch - side / 2}
            width={side}
            height={side}
            fill={share ? BLUE : "#8C8CF0"}
          />
        );
      })}
      <Time of={longTask} x={0} y={25 + 15 * CAP} />
      <Time of={openApp} x={0} y={89 + 15 * CAP} />
      <Word x={0} y={H - 45} size={15} fill={DIM} tight={-0.01}>
        {memory.label}
      </Word>
      <Word x={62} y={H - 45} size={15} fill={DIM} struck tight={-0.02}>
        {said(memory.before, memory.unit)}
      </Word>
      <Word x={-2} y={H} size={44} fill={BLUE} tight={-0.05}>
        {said(memory.now, memory.unit)}
      </Word>
    </Sheet>
  );
}

/// A trace flying right: upright stripes that widen to solid at its head.
function Trace({ y, h, to, fill }: { y: number; h: number; to: number; fill: string }) {
  const n = Math.round(to / 6);
  const pitch = to / n;
  return (
    <>
      {Array.from({ length: n }, (_, i) => {
        const w = pitch * Math.min(1, 0.06 + 0.98 * ((i + 1) / n) ** 1.6);
        return <rect key={i} x={i * pitch} y={y} width={w + (w >= pitch ? 0.2 : 0)} height={h} fill={fill} />;
      })}
    </>
  );
}

/// 4 · One moment, the new app has just opened the task: the old one is still halfway.
/// Each trace is as thick as the memory behind it.
function Race() {
  const thick = 126;
  const at = W * (longTask.now / longTask.before);
  const all = [memory, longTask, openApp];
  const xs = [0, 219, 420];
  return (
    <Sheet>
      <Trace y={0} h={thick} to={at} fill="#C4C4F8" />
      <Trace y={thick + 16} h={thick * SHARE} to={W} fill={BLUE} />
      {all.map((of, i) => (
        <Word key={of.label} x={at + 20} y={26 * CAP + (i * (thick - 26 * CAP)) / 2} size={26} fill="#8C8CDD" tight={-0.03}>
          {said(of.before, of.unit)}
        </Word>
      ))}
      {all.map((of, i) => (
        <g key={of.label}>
          <Word x={xs[i]} y={H - 42} size={15} fill={DIM} tight={-0.01}>
            {of.label}
          </Word>
          <Word x={xs[i] - 2} y={H} size={42} fill={BLUE} tight={-0.045}>
            {said(of.now, of.unit)}
          </Word>
        </g>
      ))}
    </Sheet>
  );
}

const D_MARK =
  "M48.2787 0C49.9989 5.053e-08 51.3934 1.4046 51.3934 3.13726V8.78431C51.3934 17.4476 58.3661 24.4706 66.9672 24.4706H72.8852C74.6055 24.4706 76 25.8752 76 27.6078V68.3922C76 70.1248 74.6055 71.5294 72.8852 71.5294H66.9672C58.3661 71.5294 51.3934 78.5524 51.3934 87.2157V92.8627C51.3934 94.5954 49.9989 96 48.2787 96H0.155738C0.0697261 96 0 95.9298 0 95.8431V64.7843C0 64.6977 0.0697261 64.6275 0.155738 64.6275H29.2787C37.8798 64.6275 44.8525 57.6045 44.8525 48.9412V47.0588C44.8525 38.3955 37.8798 31.3726 29.2787 31.3726H0.155738C0.0697261 31.3726 0 31.3023 0 31.2157V0.156863C0 0.0702299 0.0697261 0 0.155738 0H48.2787Z";

/// 5 · Dray's mark in slabs over its own ghost, the top one whole and the last
/// as thin beside it
/// as memory is now beside before.
function Slabs() {
  const n = 12;
  const pitch = H / (n - 1 + SHARE);
  const k = H / 96;
  return (
    <Sheet>
      <clipPath id="d-mark">
        <path d={D_MARK} transform={`scale(${k})`} />
      </clipPath>
      <path d={D_MARK} transform={`scale(${k})`} fill={PALE} />
      <g clipPath="url(#d-mark)">
        {Array.from({ length: n }, (_, i) => (
          <rect key={i} y={i * pitch} width={76 * k} height={pitch * (1 - (1 - SHARE) * (i / (n - 1))) + (i ? 0 : 0.5)} fill={BLUE} />
        ))}
      </g>
      <Word x={255} y={H - 75} size={15} fill={DIM} tight={-0.01}>
        {memory.label}
      </Word>
      <Word x={252} y={60 * CAP} size={60} fill="#A3A3F5" tight={-0.05}>
        {said(memory.before, memory.unit)}
      </Word>
      <Time of={longTask} x={255} y={128} />
      <Time of={openApp} x={398} y={128} />
      <Word x={251} y={H} size={83} fill={BLUE} tight={-0.055}>
        {said(memory.now, memory.unit)}
      </Word>
    </Sheet>
  );
}

/// The four of them, a pair of bars and a multiplier each.
const ALL = Object.values(BEFORE_AND_NOW);
type Metric = (typeof ALL)[number];

const times = (m: Metric) => `${Number((m.before / m.now).toFixed(1))}x`;

/// The multiplier, its first digit's own side bearing taken off so every row
/// starts on the same edge. `y` is its top.
function Times({ of, x, y, size, fill = BLUE }: { of: Metric; x: number; y: number; size: number; fill?: string }) {
  const said = times(of);
  const bearing: Record<string, number> = { "1": 0.054, "2": 0.081, "5": 0.066 };
  return (
    <Word x={x - size * (bearing[said[0]] ?? 0.07)} y={y + size * CAP} size={size} fill={fill} tight={-0.055}>
      {said}
    </Word>
  );
}

/// Bars 1 · Hairline pairs beside a column of multipliers.
function Hairlines() {
  const size = 64;
  const tall = size * CAP;
  const step = (H - tall) / 3;
  const left = 154;
  const bar = 7;
  return (
    <Sheet>
      {ALL.map((m, i) => {
        const y = i * step;
        return (
          <g key={m.label}>
            <Times of={m} x={0} y={y} size={size} />
            <Word x={left} y={y + 15 * CAP} size={15} tight={-0.01}>
              {m.label}
            </Word>
            <Word x={W - 72} y={y + 15 * CAP} size={15} fill={BLUE} end tight={-0.01}>
              {said(m.now, m.unit)}
            </Word>
            <Word x={W} y={y + 15 * CAP} size={15} fill={DIM} end tight={-0.01}>
              {said(m.before, m.unit)}
            </Word>
            <rect x={left} y={y + tall - bar * 2 - 3} width={W - left} height={bar} fill="#C4C4F8" />
            <rect x={left} y={y + tall - bar} width={((W - left) * m.now) / m.before} height={bar} fill={BLUE} />
          </g>
        );
      })}
    </Sheet>
  );
}

/// Bars 2 · Four bands edge to edge: what it takes now in blue, what is gone in
/// pale, the whole band what it took.
function Bands() {
  const gap = 2;
  const tall = (H - gap * 3) / 4;
  const size = 60;
  return (
    <Sheet>
      {ALL.map((m, i) => {
        const y = i * (tall + gap);
        const now = (W * m.now) / m.before;
        return (
          <g key={m.label}>
            <rect y={y} width={W} height={tall} fill={PALE} />
            <rect y={y} width={now} height={tall} fill={BLUE} />
            <Times of={m} x={14} y={y + (tall - size * CAP) / 2} size={size} fill="#FFFFFF" />
            <Word x={292} y={y + 14 + 15 * CAP} size={15} tight={-0.01}>
              {m.label}
            </Word>
            <Word x={292} y={y + tall - 14} size={15} fill={BLUE} tight={-0.01}>
              {said(m.now, m.unit)}
            </Word>
            <Word x={W - 14} y={y + tall - 14} size={15} fill="#6A6AB8" end tight={-0.01}>
              {said(m.before, m.unit)}
            </Word>
          </g>
        );
      })}
    </Sheet>
  );
}

/// Bars 3 · Three columns: memory across the top, its multiplier in the first
/// and its bars over the other two, then a time in each. Every bar is a trace
/// of upright lines.
function Traces() {
  const gutter = 24;
  const wide = (W - gutter * 2) / 3;
  const step = wide + gutter;
  const [first, ...rest] = ALL;
  const big = 140;
  const tall = big * CAP;
  const size = 50;
  const top = 156;
  return (
    <Sheet>
      <Times of={first} x={0} y={0} size={big} />
      <Word x={step} y={15 * CAP} size={15} tight={-0.01}>
        {first.label}
      </Word>
      <Word x={W - 72} y={15 * CAP} size={15} fill={BLUE} end tight={-0.01}>
        {said(first.now, first.unit)}
      </Word>
      <Word x={W} y={15 * CAP} size={15} fill={DIM} end tight={-0.01}>
        {said(first.before, first.unit)}
      </Word>
      <g transform={`translate(${step} 0)`}>
        <Trace y={tall - 63} h={30} to={W - step} fill="#C4C4F8" />
        <Trace y={tall - 30} h={30} to={((W - step) * first.now) / first.before} fill={BLUE} />
      </g>
      {rest.map((m, i) => (
        <g key={m.label} transform={`translate(${i * step} 0)`}>
          <Times of={m} x={0} y={top} size={size} />
          <Word x={wide} y={top + 15 * CAP} size={15} fill={DIM} end tight={-0.01}>
            {said(m.before, m.unit)}
          </Word>
          <Word x={wide} y={top + size * CAP} size={15} fill={BLUE} end tight={-0.01}>
            {said(m.now, m.unit)}
          </Word>
          <Word x={0} y={top + size * CAP + 13 + 15 * CAP} size={15} tight={-0.01}>
            {m.label}
          </Word>
          <Trace y={H - 25} h={11} to={wide} fill="#C4C4F8" />
          <Trace y={H - 11} h={11} to={(wide * m.now) / m.before} fill={BLUE} />
        </g>
      ))}
    </Sheet>
  );
}

/// The pick · Bars 1's pairs, thicker, in Bars 2's rows: the old number inside
/// its bar, the new one just past the end of its own.
function Rows() {
  const gap = 3;
  const tall = (H - gap * 3) / 4;
  const pad = 10;
  const bar = (tall - pad * 2 - 2) / 2;
  const left = 257;
  const long = W - 14 - left;
  const size = 52;
  const inBar = (bar + 15 * CAP) / 2;
  return (
    <Sheet>
      {ALL.map((m, i) => {
        const now = (long * m.now) / m.before;
        return (
          <g key={m.label} transform={`translate(0 ${i * (tall + gap)})`}>
            <rect width={W} height={tall} fill="#F0F0FF" />
            <Word x={12} y={(tall + size * CAP) / 2} size={size} fill={BLUE} tight={-0.05} weight={500}>
              {times(m)}
            </Word>
            <Word x={122} y={(tall + 15 * CAP) / 2} size={15} tight={-0.01}>
              {m.label}
            </Word>
            <rect x={left} y={pad} width={long} height={bar} fill="#BFBFFA" />
            <Word x={W - 14 - 8} y={pad + inBar} size={15} end tight={-0.01}>
              {said(m.before, m.unit)}
            </Word>
            <rect x={left} y={tall - pad - bar} width={now} height={bar} fill={BLUE} />
            <Word x={left + now + 8} y={tall - pad - bar + inBar} size={15} fill={BLUE} tight={-0.01}>
              {said(m.now, m.unit)}
            </Word>
          </g>
        );
      })}
    </Sheet>
  );
}

export const LESS_MEMORY = {
  "less-memory": { name: "The pick · A pair of bars a row", Art: Rows, pad: true },
  "less-memory-bars-1": { name: "Bars 1 · Hairlines", Art: Hairlines, pad: true },
  "less-memory-bars-2": { name: "Bars 2 · Bands", Art: Bands, pad: true },
  "less-memory-bars-3": { name: "Bars 3 · Traces", Art: Traces, pad: true },
  "less-memory-1": { name: "1 · Memory as ground", Art: Ground, pad: true },
  "less-memory-2": { name: "2 · Type alone", Art: Giant, pad: true },
  "less-memory-3": { name: "3 · 2 MB a cell", Art: Cells, pad: true },
  "less-memory-4": { name: "4 · The race", Art: Race, pad: true },
  "less-memory-5": { name: "5 · Dray's mark in slabs", Art: Slabs, pad: true },
};
