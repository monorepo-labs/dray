import type { ReactNode } from "react";

import { Plus } from "lucide-react";
import { Section, Title } from "@/components/home/Section";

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

export const frame = { id: "E1WnB", title: "Any sandbox · Cubes", width: 1440, of: "frame:homepage-agents-sandboxes/any-sandbox" };

const TOP = "M60 0L120 34L60 68L0 34Z";
const LEFT = "M0 34L60 68L60 138L0 104Z";
const RIGHT = "M120 34L60 68L60 138L120 104Z";

const SHADES = {
  dark: ["#2E2E2E", "#1B1B1B", "#121212"],
  light: ["#EDEDF1", "#DCDCE2", "#C9C9D1"],
  blue: ["#3B38FF", "#1612F8", "#110ED0"],
};

function CubeFaces({ shades, className }: { shades: string[]; className?: string }) {
  return (
    <svg viewBox="0 0 120 138" className={`absolute inset-0 size-full ${className ?? ""}`}>
      <path d={TOP} fill={shades[0]} />
      <path d={LEFT} fill={shades[1]} />
      <path d={RIGHT} fill={shades[2]} />
    </svg>
  );
}

/// A logo laid flat on the cube's top face: rotate a square 45° and squash it
/// to the rhombus's height.
function OnTop({ children }: { children: ReactNode }) {
  return (
    <span className="absolute flex size-[86px] items-center justify-center" style={{ left: "50%", top: "24.6%", transform: "translate(-50%,-50%) scaleY(0.567) rotate(45deg)" }}>
      <span className="flex size-[60px] items-center justify-center" style={{ transform: "rotate(-45deg) scale(1.5)" }}>
        {children}
      </span>
    </span>
  );
}

function Cube({ sandbox }: { sandbox: Sandbox }) {
  const { mark, plugin } = sandbox;
  return (
    <span className="relative block h-[184px] w-[160px]" style={plugin ? { transform: "translateY(-56px)", filter: "drop-shadow(0 30px 40px #1612F880)" } : undefined}>
      {plugin ? (
        <CubeFaces shades={SHADES.blue} />
      ) : (
        <>
          <CubeFaces shades={SHADES.dark} className="light:hidden" />
          <CubeFaces shades={SHADES.light} className="hidden light:block" />
        </>
      )}
      <OnTop>
        {plugin ? (
          <span className="flex size-12 items-center justify-center rounded-[10px] bg-white">{mark}</span>
        ) : (
          mark
        )}
      </OnTop>
    </span>
  );
}

function EmptyCube() {
  return (
    <span className="relative block h-[184px] w-[160px]">
      <svg viewBox="-1 -1 122 140" className="absolute inset-0 size-full" fill="none" strokeWidth="1.2" strokeDasharray="5 5">
        <path d={`${TOP}M0 34V104L60 138L120 104V34M60 68V138`} className="stroke-[#4A4A4A] light:stroke-[#B4B4BC]" stroke="currentColor" />
      </svg>
      <OnTop>
        <Plus className="size-9 text-[#5A5A5A] light:text-[#9A9AA2]" strokeWidth={1.5} />
      </OnTop>
    </span>
  );
}

/// Cubes: each sandbox is a box your task runs in. The built-in ones stand in
/// a row, Cubicle drops in as a plugin, and a dashed outline waits for yours.
/// Solid objects, where the agents above are a flat grid.
export default function AnySandboxCubes() {
  return (
    <div data-home className="min-h-screen bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <Section id="sandboxes" className="py-20">
        <Title lead="Run tasks on any sandbox.">Or plug in your own.</Title>
        <div className="mt-32 flex justify-center gap-6">
          {SANDBOXES.map((s) => (
            <div key={s.name} className="flex flex-col items-center gap-5">
              <Cube sandbox={s} />
              <span className={`font-mono text-[11px] tracking-[0.04em] ${s.plugin ? "text-white light:text-[#0A0A0A]" : "text-[#7C7C7C]"}`}>
                {s.name}
              </span>
            </div>
          ))}
          <div className="flex flex-col items-center gap-5">
            <EmptyCube />
            <span className="font-mono text-[11px] tracking-[0.04em] text-[#7C7C7C]">Yours</span>
          </div>
        </div>
      </Section>
    </div>
  );
}
