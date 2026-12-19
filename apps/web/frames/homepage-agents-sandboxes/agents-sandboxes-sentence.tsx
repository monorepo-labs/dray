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

export const frame = { id: "wERA0", title: "Agents and sandboxes · Sentence", width: 1440, of: "frame:homepage-agents-sandboxes/agents-sandboxes" };

// The reels: the other choices above and below the picked word, nearest first.
// The open-ended ones sit nearest, so they read even mid-scroll.
const AGENT_ABOVE = ["pi", "Codex", "Claude Code"];
const AGENT_BELOW = ["any ACP agent", "OpenCode", "Grok", "fx", "Antigravity"];
const MACHINE_ABOVE = ["E2B", "Boat", "This Mac"];
const MACHINE_BELOW = ["your plugin", "Instabox", "Agent37"];
// Inline, not classes: Tailwind doesn't scan frames, so an unused opacity step isn't generated.
const FADE = [0.36, 0.2, 0.11, 0.06, 0.035];
const OPEN = new Set(["any ACP agent", "your plugin"]);

/// Sentence: no cards and no picture, the section is its own headline. One
/// line set huge, the agent and the sandbox as reels of every other choice.
/// Sits between Everywhere's drawing and Island's cards, a page of pure type.
export default function AgentsSandboxesSentence() {
  return (
    <div data-home className="min-h-screen bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <Section id="any">
        {/* Room for the reels: three words above the line, five below. */}
        <div style={{ paddingTop: 300, paddingBottom: 460 }}>
        <h2 className="flex items-center justify-center text-[64px] leading-[76px] font-[300] tracking-[-0.045em] whitespace-nowrap">
          Give&nbsp;
          <Reel above={AGENT_ABOVE} below={AGENT_BELOW}>
            <OmpMark className="mr-4 h-[46px] w-[50px]" />
            omp
            <span className={`ml-3 self-start mt-3 ${NEW}`}>New</span>
          </Reel>
          &nbsp;a task on&nbsp;
          <Reel above={MACHINE_ABOVE} below={MACHINE_BELOW}>
            <CubicleMark className="mr-4 size-12" />
            Cubicle
          </Reel>
          .
        </h2>
        </div>
      </Section>
    </div>
  );
}

function Reel({ above, below, children }: { above: string[]; below: string[]; children: ReactNode }) {
  const word = (w: string, i: number) => (
    <span key={w} style={{ opacity: FADE[i] }} className={OPEN.has(w) ? "italic" : ""}>
      {w}
    </span>
  );
  return (
    <span className="relative inline-flex">
      <span className="absolute bottom-full left-0 flex flex-col-reverse whitespace-nowrap">{above.map(word)}</span>
      <span className="inline-flex items-center border-b-[3px] border-[#1612F8]">{children}</span>
      <span className="absolute top-full left-0 flex flex-col whitespace-nowrap">{below.map(word)}</span>
    </span>
  );
}
