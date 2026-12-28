import type { ReactNode } from "react";

import { BEFORE_AND_NOW } from "@/demo/whatsNewData";

/// Five ideas for the 0.53.0 highlight's picture, `?art=less-memory-1` to `-5`.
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

const { memory, switchTask, openApp } = BEFORE_AND_NOW;
const SHARE = memory.now / memory.before;

const said = (n: number, unit: "MB" | "ms") =>
  n < 1000 ? `${n} ${unit}` : `${(n / 1000).toFixed(1)} ${unit === "MB" ? "GB" : "s"}`;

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
  children,
}: {
  x: number;
  y: number;
  size: number;
  fill?: string;
  end?: boolean;
  struck?: boolean;
  tight?: number;
  children: ReactNode;
}) {
  return (
    <text
      x={x}
      y={y}
      fill={fill}
      textAnchor={end ? "end" : "start"}
      style={{ fontFamily: "Inter, sans-serif", fontWeight: 300, fontSize: size, letterSpacing: `${tight}em`, ...(struck && STRUCK) }}
    >
      {children}
    </text>
  );
}

/// A time as two quiet lines: its name, then what it takes now beside what it
/// took. `y` is the lower line's baseline.
function Time({ of, x, y, dim = DIM, ink = INK }: { of: typeof switchTask | typeof openApp; x: number; y: number; dim?: string; ink?: string }) {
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

/// 1 · Memory as ground: the whole picture is 1.9 GB, the blue its true share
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
      <Time of={switchTask} x={w + 36} y={H - 20} dim="#6A6AB8" />
      <Time of={openApp} x={w + 176} y={H - 20} dim="#6A6AB8" />
    </Sheet>
  );
}

/// 2 · Type alone: the number edge to edge, and under each digit a quiet line.
function Number() {
  const size = 262;
  const digit = size * 0.572;
  return (
    <Sheet>
      <Word x={-21} y={size * CAP} size={size} fill={BLUE} tight={-0.065}>
        {memory.now}
      </Word>
      <Word x={W} y={size * CAP} size={50} fill={BLUE} end tight={-0.05}>
        {memory.unit}
      </Word>
      <Word x={0} y={H - 25} size={15} fill={DIM} tight={-0.01}>
        {memory.label}
      </Word>
      <Word x={-1} y={H} size={22} fill={DIM} struck tight={-0.02}>
        {said(memory.before, memory.unit)}
      </Word>
      <Time of={switchTask} x={digit} y={H} />
      <Time of={openApp} x={digit * 2} y={H} />
    </Sheet>
  );
}

/// 3 · 475 cells of 4 MB each: every one was full, 70 and a half still are and
/// the rest are down to a speck.
function Cells() {
  const cols = 25;
  const rows = 19;
  const lit = memory.now / 4;
  const high = 9;
  const cell = 11.6;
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
      <Time of={switchTask} x={0} y={25 + 15 * CAP} />
      <Time of={openApp} x={0} y={89 + 15 * CAP} />
      <Word x={0} y={H - 42} size={15} fill={DIM} tight={-0.01}>
        {memory.label}
      </Word>
      <Word x={62} y={H - 42} size={15} fill={DIM} struck tight={-0.02}>
        {said(memory.before, memory.unit)}
      </Word>
      <Word x={-2} y={H} size={40} fill={BLUE} tight={-0.05}>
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

/// 4 · One moment, the new switch just landed: the old one is still halfway.
/// Each trace is as thick as the memory behind it.
function Race() {
  const thick = 126;
  const at = W * (switchTask.now / switchTask.before);
  const all = [memory, switchTask, openApp];
  const xs = [0, 202, 371];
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
/// as thin beside it as 282 MB is beside 1.9 GB.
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
      <Word x={W} y={15 * CAP} size={15} fill={DIM} end tight={-0.01}>
        {memory.label}
      </Word>
      <Word x={252} y={60 * CAP} size={60} fill="#A3A3F5" tight={-0.05}>
        {said(memory.before, memory.unit)}
      </Word>
      <Time of={switchTask} x={255} y={142} />
      <Time of={openApp} x={391} y={142} />
      <Word x={251} y={H} size={76} fill={BLUE} tight={-0.055}>
        {said(memory.now, memory.unit)}
      </Word>
    </Sheet>
  );
}

export const LESS_MEMORY = {
  "less-memory-1": { name: "1 · Memory as ground", Art: Ground, pad: true },
  "less-memory-2": { name: "2 · Type alone", Art: Number, pad: true },
  "less-memory-3": { name: "3 · 2 MB a cell", Art: Cells, pad: true },
  "less-memory-4": { name: "4 · The race", Art: Race, pad: true },
  "less-memory-5": { name: "5 · Dray's mark in slabs", Art: Slabs, pad: true },
};
