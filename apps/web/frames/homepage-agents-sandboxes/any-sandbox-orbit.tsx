import type { ReactNode } from "react";

import { Plus } from "lucide-react";
import { Section, Title } from "@/components/home/Section";
import { Wordmark } from "@/components/Wordmark";

// The homepage's label type, copied from home/Section.
const LABEL = "font-mono text-[11px] leading-[14px] tracking-[0.06em] uppercase";

/// Agent37's mark is black and white, so it has a light twin.
function Logo({ name, className }: { name: string; className?: string }) {
  if (name === "agent37")
    return (
      <>
        <img alt="" src="/everywhere/logo-agent37.svg" className={`shrink-0 light:hidden ${className}`} />
        <img alt="" src="/everywhere/logo-agent37-light.svg" className={`hidden shrink-0 light:block ${className}`} />
      </>
    );
  return <img alt="" src={`/everywhere/logo-${name}.svg`} className={`shrink-0 ${className}`} />;
}

// Cubicle's icon from its plugin repo (the marketplace listing's `icon`), drawn inline.
const CUBICLE_QUARTER = "M24 20H118a4 4 0 0 1 4 4V122a4 4 0 0 1-4 4H25a3 3 0 0 1-3-3V118a3 3 0 0 1 3-3H78V75A16 16 0 0 0 62 59H24a4 4 0 0 1-4-4V24a4 4 0 0 1 4-4Z";
function CubicleMark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 256 256" fill="#b05930" className={`shrink-0 ${className}`}>
      <path d={CUBICLE_QUARTER} />
      <path d={CUBICLE_QUARTER} transform="matrix(-1 0 0 1 256 0)" />
      <path d={CUBICLE_QUARTER} transform="matrix(1 0 0 -1 0 256)" />
      <path d={CUBICLE_QUARTER} transform="matrix(-1 0 0 -1 256 256)" />
    </svg>
  );
}


type Sandbox = { name: string; mark: ReactNode; plugin?: boolean };
const SANDBOXES: Sandbox[] = [
  { name: "Boat", mark: <Logo name="boat" className="size-10" /> },
  { name: "E2B", mark: <Logo name="e2b" className="size-10" /> },
  { name: "Instabox", mark: <Logo name="instabox" className="size-10" /> },
  { name: "Agent37", mark: <Logo name="agent37" className="size-10" /> },
  { name: "Cubicle", mark: <CubicleMark className="size-10" />, plugin: true },
];

export const frame = { id: "3n2WX", title: "Any sandbox · Orbit", width: 1440, of: "frame:homepage-agents-sandboxes/any-sandbox" };

const W = 1040;
const H = 500;
const RX = 440;
const RY = 190;
const NODE = 96;

// Six spots on the ellipse, starting top right and going clockwise; the last is yours.
const SPOTS = [-60, 0, 60, 120, 180, 240].map((deg) => {
  const a = (deg * Math.PI) / 180;
  return { x: W / 2 + RX * Math.cos(a), y: H / 2 + RY * Math.sin(a) };
});

function ring(rx: number, ry: number) {
  return `M${W / 2 - rx} ${H / 2}a${rx} ${ry} 0 1 0 ${2 * rx} 0a${rx} ${ry} 0 1 0 ${-2 * rx} 0Z`;
}

const NODE_CLASS = "absolute flex items-center justify-center rounded-full bg-[#161616] shadow-[inset_0_1px_0_#FFFFFF14] light:bg-white light:shadow-[0_1px_3px_#00000026,0_0_0_1px_#0000000F]";

/// Orbit: Dray in the middle, the sandboxes around it on one ring. Cubicle's
/// line lights up as the plugin, and an open dashed spot waits for yours.
/// A single round picture, where the agents above are a grid.
export default function AnySandboxOrbit() {
  const yours = SPOTS[5];
  return (
    <div data-home className="min-h-screen bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <Section id="sandboxes" className="py-20">
        <Title lead="Run tasks on any sandbox.">Or plug in your own.</Title>
        <div className="relative mx-auto mt-16" style={{ width: W, height: H + 40 }}>
          <svg viewBox={`0 0 ${W} ${H}`} className="absolute inset-x-0 top-0" style={{ height: H }} fill="none">
            <path d={ring(RX, RY)} className="stroke-[#262626] light:stroke-[#E2E2E6]" stroke="currentColor" />
            <path d={ring(RX * 0.62, RY * 0.62)} className="stroke-[#1A1A1A] light:stroke-[#EDEDF0]" stroke="currentColor" />
            {SPOTS.map((p, i) => (
              <path
                key={i}
                d={`M${W / 2} ${H / 2}L${p.x} ${p.y}`}
                strokeWidth={i === 4 ? 2 : 1}
                strokeDasharray={i === 5 ? "4 6" : undefined}
                stroke={i === 4 ? "#1612F8" : "currentColor"}
                className={i === 4 ? "" : "stroke-[#333] light:stroke-[#D2D2D8]"}
              />
            ))}
          </svg>
          <span
            className="absolute flex h-[88px] w-[200px] items-center justify-center rounded-[24px] bg-white text-black light:bg-[#0A0A0A] light:text-white"
            style={{ left: W / 2 - 100, top: H / 2 - 44, boxShadow: "0 0 80px -10px #FFFFFF40" }}
          >
            <Wordmark className="h-7" />
          </span>
          {SANDBOXES.map(({ name, mark, plugin }, i) => {
            const p = SPOTS[i];
            return (
              <span key={name} className="absolute flex flex-col items-center gap-3" style={{ left: p.x - NODE / 2, top: p.y - NODE / 2, width: NODE }}>
                <span
                  className={`${NODE_CLASS} relative`}
                  style={{ width: NODE, height: NODE, ...(plugin ? { boxShadow: "0 0 0 2px #1612F8, 0 0 50px -4px #1612F8" } : {}) }}
                >
                  {mark}
                </span>
                <span className={`font-mono text-[11px] tracking-[0.04em] ${plugin ? "text-white light:text-[#0A0A0A]" : "text-[#7C7C7C]"}`}>{name}</span>
              </span>
            );
          })}
          <span className="absolute flex flex-col items-center gap-3" style={{ left: yours.x - NODE / 2, top: yours.y - NODE / 2, width: NODE }}>
            <span
              className="flex items-center justify-center rounded-full border-[1.5px] border-dashed border-[#3A3A3A] bg-black light:border-[#B4B4BC] light:bg-white"
              style={{ width: NODE, height: NODE }}
            >
              <Plus className="size-8 text-[#5A5A5A] light:text-[#9A9AA2]" strokeWidth={1.5} />
            </span>
            <span className="font-mono text-[11px] tracking-[0.04em] text-[#7C7C7C]">Yours</span>
          </span>
        </div>
      </Section>
    </div>
  );
}
