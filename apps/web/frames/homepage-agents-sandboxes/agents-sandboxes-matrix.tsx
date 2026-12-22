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

export const frame = { id: "NYvlk", title: "Agents and sandboxes · Matrix", width: 1440, of: "frame:homepage-agents-sandboxes/agents-sandboxes" };

const AGENTS: [string, ReactNode][] = [
  ["Claude Code", <ClaudeGlyph key="c" className="size-5" />],
  ["Codex", <OpenAIGlyph key="x" className="size-5 opacity-80" />],
  ["pi", <PiGlyph key="p" className="size-5" />],
  ["omp", <OmpMark key="o" className="h-[18px] w-5" />],
  ["OpenCode", <OpenCodeGlyph key="oc" className="size-5 opacity-80" />],
  ["Grok", <GrokGlyph key="g" className="size-5 opacity-80" />],
  ["fx", <FxGlyph key="f" className="size-5 opacity-80" />],
  ["Antigravity", <AntigravityGlyph key="a" className="size-5" />],
];
const SANDBOXES: [string, ReactNode][] = [
  ["This Mac", <AppleGlyph key="m" className="size-5" />],
  ["Boat", <Logo key="b" name="boat" className="size-6" />],
  ["E2B", <Logo key="e" name="e2b" className="size-6" />],
  ["Instabox", <Logo key="i" name="instabox" className="size-6" />],
  ["Agent37", <Logo key="a" name="agent37" className="size-6" />],
  ["Cubicle", <CubicleMark key="c" className="size-6" />],
];
const OMP_ROW = 3;
const CUBICLE_COL = 5;

// The blue pixel field's own shades (home/Subscriptions), darkest first.
const SHADES = ["#08066B", "#0B09A0", "#110ED0", "#1612F8", "#3B38FF"];
// A fixed scatter of shades, so the field shimmers without a random seed.
const shade = (r: number, c: number) => SHADES[(r * 7 + c * 3 + ((r * c) % 4)) % 3];

const CELL_W = 76;
const CELL_H = 52;
const HEAD_W = 168;

/// Matrix: the homepage's blue pixels as a truth table. Agents down the
/// side, sandboxes across the top, a lit square wherever they meet, which is
/// everywhere. omp's row and Cubicle's column burn brightest; a last row and
/// column of empty squares wait for your ACP agent and your plugin. Pixels,
/// not cards, between Everywhere's drawing and Island's cards.
export default function AgentsSandboxesMatrix() {
  const cols = SANDBOXES.length + 1;
  const grid = { display: "grid", gridTemplateColumns: `${HEAD_W}px repeat(${cols}, ${CELL_W}px)`, gridAutoRows: `${CELL_H}px` };
  return (
    <div data-home className="min-h-screen bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <Section id="matrix" className="py-20">
        <h2 className={`text-center text-balance ${TITLE_TYPE}`}>
          Any agent, on any sandbox.
        </h2>
        <div className="mt-20 flex justify-center">
          <div style={grid}>
            <span />
            {SANDBOXES.map(([name, mark]) => (
              <span key={name} title={name} className="flex items-end justify-center pb-3">
                {mark}
              </span>
            ))}
            <span className="flex items-end justify-center pb-3 font-mono text-[11px] text-[#7C7C7C]">+ yours</span>

            {AGENTS.map(([name, mark], r) => (
              <Row key={name} name={name} mark={mark} isNew={r === OMP_ROW}>
                {SANDBOXES.map(([col], c) => (
                  <Pixel key={col} color={r === OMP_ROW || c === CUBICLE_COL ? "#3B38FF" : shade(r, c)} hot={r === OMP_ROW && c === CUBICLE_COL} />
                ))}
                <Pixel />
              </Row>
            ))}
            <Row name="any ACP agent" muted>
              {Array.from({ length: cols }, (_, c) => (
                <Pixel key={c} />
              ))}
            </Row>
          </div>
        </div>
      </Section>
    </div>
  );
}

function Row({ name, mark, isNew, muted, children }: { name: string; mark?: ReactNode; isNew?: boolean; muted?: boolean; children: ReactNode }) {
  return (
    <>
      <span className={`flex items-center gap-2.5 pr-4 text-[15px] ${muted ? "font-mono !text-[12px] text-[#7C7C7C]" : ""}`}>
        {mark}
        {muted ? `+ ${name}` : name}
        {isNew && <span className={NEW}>New</span>}
      </span>
      {children}
    </>
  );
}

/// One meeting point: a lit square, or an empty outline where yours goes.
function Pixel({ color, hot }: { color?: string; hot?: boolean }) {
  return (
    <span className="flex items-center justify-center">
      {color ? (
        <span
          className="block"
          style={{
            width: hot ? 26 : 18,
            height: hot ? 26 : 18,
            background: hot ? "#FFFFFF" : color,
            boxShadow: hot ? "0 0 0 4px #1612F8, 0 0 40px 8px #3B38FF" : undefined,
          }}
        />
      ) : (
        <span className="block size-[18px] border border-dashed border-[#5A5A5A] light:border-[#A1A1A1]" />
      )}
    </span>
  );
}
