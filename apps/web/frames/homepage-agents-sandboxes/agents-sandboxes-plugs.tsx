import type { CSSProperties, ReactNode } from "react";
import { AntigravityGlyph } from "@/components/AntigravityGlyph";
import { AppleGlyph } from "@/components/AppleGlyph";
import { ClaudeGlyph } from "@/components/ClaudeGlyph";
import { FxGlyph } from "@/components/FxGlyph";
import { GrokGlyph } from "@/components/GrokGlyph";
import { OpenAIGlyph } from "@/components/OpenAIGlyph";
import { OpenCodeGlyph } from "@/components/OpenCodeGlyph";
import { PiGlyph } from "@/components/PiGlyph";
import { Section } from "@/components/home/Section";

// The homepage's own type, copied from home/Section.
const TITLE_TYPE = "font-inter text-[28px] leading-[32px] font-light tracking-[-0.03em] sm:text-[36px] sm:leading-[40px]";
const LABEL = "font-mono text-[11px] leading-[14px] tracking-[0.06em] uppercase";

/// omp's own mark from its brand art: a π in its pink-to-cyan gradient. A
/// gradient painted through the π's outline, so it needs no SVG defs.
const OMP_PI = `url("data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 746 696"><path d="M0 0h746v150H0zM149 150h149v364H149zM448 150h149v546H448z"/></svg>')}")`;
function OmpMark({ className }: { className?: string }) {
  const style: CSSProperties = {
    background: "linear-gradient(135deg, #F84FC8 0%, #9361F2 50%, #4FC8EA 100%)",
    maskImage: OMP_PI,
    WebkitMaskImage: OMP_PI,
    maskSize: "contain",
    WebkitMaskSize: "contain",
    maskRepeat: "no-repeat",
    WebkitMaskRepeat: "no-repeat",
    maskPosition: "center",
    WebkitMaskPosition: "center",
  };
  return <span aria-hidden className={`inline-block shrink-0 ${className}`} style={style} />;
}

/// A sandbox provider's logo, as the Everywhere section draws it.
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

const NEW = `${LABEL} bg-[#FFE14D] px-1.5 py-1 text-[#0B0B0F]`;

export const frame = { id: "J6GsX", title: "Agents and sandboxes · Plugs", width: 1440, of: "frame:homepage-agents-sandboxes/agents-sandboxes" };

const G = "size-10";
const AGENTS: [string, ReactNode][] = [
  ["Claude Code", <ClaudeGlyph key="c" className={G} />],
  ["Codex", <OpenAIGlyph key="x" className={`${G} opacity-80`} />],
  ["pi", <PiGlyph key="p" className={G} />],
  ["omp", <OmpMark key="o" className="h-9 w-10" />],
  ["OpenCode", <OpenCodeGlyph key="oc" className={`${G} opacity-80`} />],
  ["Grok", <GrokGlyph key="g" className={`${G} opacity-80`} />],
  ["fx", <FxGlyph key="f" className={`${G} opacity-80`} />],
  ["Antigravity", <AntigravityGlyph key="a" className={G} />],
];
const SANDBOXES: [string, ReactNode][] = [
  ["This Mac", <AppleGlyph key="m" className="size-9" />],
  ["Boat", <Logo key="b" name="boat" className="size-10" />],
  ["E2B", <Logo key="e" name="e2b" className="size-10" />],
  ["Instabox", <Logo key="i" name="instabox" className="size-10" />],
  ["Agent37", <Logo key="a" name="agent37" className="size-10" />],
  ["Cubicle", <CubicleMark key="c" className="size-10" />],
];

const STRIP = "flex items-end gap-3 rounded-[28px] bg-[#151515] p-3 shadow-[inset_0_1px_0_#FFFFFF14,0_30px_60px_-30px_#000] light:bg-[#EDEDF0] light:shadow-[inset_0_1px_0_#FFFFFF,0_20px_40px_-24px_#0000004D]";
const SOCKET = "relative size-[88px] shrink-0 rounded-[18px] bg-[#070707] shadow-[inset_0_2px_6px_#000] light:bg-[#D9D9DE] light:shadow-[inset_0_2px_5px_#0000002E]";
const PLUG = "absolute inset-1 flex items-center justify-center rounded-[15px] bg-[#262626] shadow-[inset_0_1px_0_#FFFFFF1A,0_2px_4px_#00000080] light:bg-white light:shadow-[0_1px_3px_#00000033]";

/// Plugs: one object, read in a glance. Two power strips, every agent and
/// every sandbox a plug sitting in its socket, omp being pushed in right now,
/// and one empty socket at the end of each strip for yours. Rounded and
/// physical where Everywhere above is a line drawing and Island below is cards.
export default function AgentsSandboxesPlugs() {
  return (
    <div data-home className="min-h-screen bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <Section id="plugs" className="py-20">
        <h2 className={`text-center text-balance ${TITLE_TYPE}`}>Plug in any agent, and any sandbox.</h2>
        <div className="mt-24 flex flex-col items-center gap-14">
          <Strip items={AGENTS} lifted="omp" open="any ACP agent" />
          <Strip items={SANDBOXES} open="your plugin" />
        </div>
      </Section>
    </div>
  );
}

function Strip({ items, lifted, open }: { items: [string, ReactNode][]; lifted?: string; open: string }) {
  return (
    <div className="flex flex-col items-center gap-3">
      <div className={STRIP}>
        {items.map(([name, mark]) => (
          <span key={name} title={name} className={SOCKET}>
            {name === lifted ? (
              <span className={`${PLUG} -translate-y-7`} style={{ boxShadow: "0 0 0 2px #1612F8, 0 18px 40px -4px #1612F8B3" }}>
                {mark}
                <span className={`absolute -top-3 -right-3 ${NEW}`}>New</span>
              </span>
            ) : (
              <span className={PLUG}>{mark}</span>
            )}
          </span>
        ))}
        <span className={`${SOCKET} flex items-center justify-center gap-2.5`}>
          <span className="h-5 w-1.5 rounded-full bg-[#2A2A2A] light:bg-[#BDBDC4]" />
          <span className="h-5 w-1.5 rounded-full bg-[#2A2A2A] light:bg-[#BDBDC4]" />
        </span>
      </div>
      <span className="self-end pr-3 font-mono text-[12px] text-[#7C7C7C]">↑ {open}</span>
    </div>
  );
}
