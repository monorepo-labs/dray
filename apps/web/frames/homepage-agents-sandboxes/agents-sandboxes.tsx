import type { ReactNode } from "react";
import { Plus } from "lucide-react";
import { AntigravityGlyph } from "@/components/AntigravityGlyph";
import { ClaudeGlyph } from "@/components/ClaudeGlyph";
import { FxGlyph } from "@/components/FxGlyph";
import { GrokGlyph } from "@/components/GrokGlyph";
import { OpenAIGlyph } from "@/components/OpenAIGlyph";
import { OpenCodeGlyph } from "@/components/OpenCodeGlyph";
import { PiGlyph } from "@/components/PiGlyph";
import { Section, Title } from "@/components/home/Section";

// The homepage's own card and type classes, copied from home/Section.
const CARD_TITLE = "text-xl leading-[26px] tracking-[-0.02em] text-balance text-white light:text-[#0A0A0A]";
const CARD_BODY = "text-[15px] leading-[22px] text-[#8A8A8A] light:text-[#6B6B6B]";
const CARD_TEXT = "text-[17px] leading-6 tracking-[-0.01em] text-white light:text-[#0A0A0A]";
const LABEL = "font-mono text-[11px] leading-[14px] tracking-[0.06em] uppercase";
const CARD = "bg-[#FFFFFF1A] light:bg-[#EFEFF1]";
const GRID = "mt-12 grid gap-[2px] lg:mt-20";

export const frame = { id: "TTHwB", title: "Agents and sandboxes · Two grids", width: 1440 };

/// omp's mark as the app draws it: pi's symbol with a plug on its right leg.
function OmpGlyph({ className }: { className?: string }) {
  return (
    <svg viewBox="0 -15 120 120" fill="currentColor" className={className}>
      <path d="M10 8h100v12H10zM25 20h12v62H25zM75 20h12v40H75z" />
      <path
        fillRule="evenodd"
        fill="#f97316"
        d="M74 55H88A3 3 0 0 1 91 58V68A3 3 0 0 1 88 71H74A3 3 0 0 1 71 68V58A3 3 0 0 1 74 55ZM76 59V67H79V59ZM82 59V67H85V59Z"
      />
    </svg>
  );
}

const sandbox = (body: ReactNode) => ({ className }: { className?: string }) => (
  <svg viewBox="0 0 24 24" className={className}>
    {body}
  </svg>
);
const BoatMark = sandbox(
  <path fill="currentColor" d="M11 2v13H4zM13 4l7 11h-7zM2 17h20l-2.5 4.5h-15z" />,
);
const CubeMark = sandbox(
  <>
    <path d="M12 2 21 6.5v11L12 22l-9-4.5v-11z" fill="currentColor" />
    <path d="M3.5 7 12 11.3 20.5 7M12 11.3V21.5" fill="none" className="stroke-[#1A1A1A] light:stroke-[#EFEFF1]" strokeWidth="1.6" />
  </>,
);
const TerminalMark = sandbox(
  <>
    <path d="M8 3h8a5 5 0 0 1 5 5v8a5 5 0 0 1-5 5H8a5 5 0 0 1-5-5V8a5 5 0 0 1 5-5z" fill="currentColor" />
    <path d="m8 9 3 3-3 3M13 15h3" fill="none" className="stroke-[#1A1A1A] light:stroke-[#EFEFF1]" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
  </>,
);
const BracketsMark = sandbox(
  <>
    <path d="M8 3h8a5 5 0 0 1 5 5v8a5 5 0 0 1-5 5H8a5 5 0 0 1-5-5V8a5 5 0 0 1 5-5z" fill="currentColor" />
    <path d="M10 8H8.5v8H10M14 8h1.5v8H14" fill="none" className="stroke-[#1A1A1A] light:stroke-[#EFEFF1]" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
  </>,
);
/// A plugin's mark: its name's first letter on the rounded tile.
const LetterMark = ({ letter, className, ink = "text-[#1612F8]" }: { letter: string; className?: string; ink?: string }) => (
  <span className={`relative inline-flex shrink-0 items-center justify-center ${className}`}>
    <svg viewBox="0 0 24 24" className="absolute inset-0 size-full">
      <path d="M8 3h8a5 5 0 0 1 5 5v8a5 5 0 0 1-5 5H8a5 5 0 0 1-5-5V8a5 5 0 0 1 5-5z" fill="currentColor" />
    </svg>
    <span className={`relative text-[0.58em] leading-none font-bold ${ink}`}>{letter}</span>
  </span>
);

const AGENTS: [string, ReactNode, boolean?][] = [
  ["Claude Code", <ClaudeGlyph key="claude" className="size-10" />],
  ["Codex", <OpenAIGlyph key="codex" className="size-10 opacity-80" />],
  ["pi", <PiGlyph key="pi" className="size-10" />],
  ["omp", <OmpGlyph key="omp" className="size-10" />, true],
  ["OpenCode", <OpenCodeGlyph key="opencode" className="size-10 opacity-80" />],
  ["Grok", <GrokGlyph key="grok" className="size-10 opacity-80" />],
  ["fx", <FxGlyph key="fx" className="size-10 opacity-80" />],
  ["Antigravity", <AntigravityGlyph key="antigravity" className="size-10" />],
];

const REGISTRY = [
  ["A", "Amp"],
  ["G", "Gemini CLI"],
  ["g", "goose"],
  ["C", "Cursor"],
];

const NEW = `${LABEL} bg-[#FFE14D] px-1.5 py-1 text-[#0B0B0F]`;
const TILE = `flex h-[180px] flex-col justify-between p-6 ${CARD}`;

/// Direction 1: today's agent grid grows a ninth row for ACP, and a twin grid
/// for sandboxes sits right under it in the same card language.
export default function AgentsSandboxes() {
  return (
    <div data-home className="min-h-screen bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <Section id="agents" className="pt-20 pb-10">
        <Title lead="Bring any agent.">Eight are built in. Anything that speaks ACP runs too, even your own.</Title>
        <div className={`grid-cols-4 ${GRID}`}>
          {AGENTS.map(([name, glyph, isNew]) => (
            <div key={name} className={`relative ${TILE}`}>
              {glyph}
              {isNew && <span className={`absolute top-6 right-6 ${NEW}`}>New</span>}
              <span className={CARD_TEXT}>{name}</span>
            </div>
          ))}
          <div className={`col-span-4 grid grid-cols-2 gap-10 p-6 ${CARD}`}>
            <div className="flex flex-col justify-between gap-10">
              <span className="flex size-10 items-center justify-center border border-dashed border-white/30 text-white/60 light:border-black/25 light:text-black/50">
                <Plus strokeWidth={1.5} className="size-5" />
              </span>
              <div className="flex flex-col gap-2">
                <h3 className={CARD_TITLE}>Any ACP agent.</h3>
                <p className={`max-w-[360px] ${CARD_BODY}`}>
                  Add one of the 44 in the ACP registry, or point Dray at your own command. It gets tasks like any other agent.
                </p>
              </div>
            </div>
            <div className="flex flex-col bg-[#0A0A0A] light:bg-white light:shadow-[0_0_0_1px_#0000000F]">
              <div className={`flex h-9 items-center px-3 text-[#8A8A8A] ${LABEL}`}>Add agent</div>
              {REGISTRY.map(([l, name]) => (
                <div key={name} className="flex h-9 items-center gap-2.5 border-t border-white/[0.06] px-3 light:border-black/[0.06]">
                  <LetterMark letter={l} ink="text-[#0A0A0A] light:text-white" className="size-4 text-[16px] text-[#CFCFCF] light:text-[#3F3F46]" />
                  <span className="font-mono text-xs leading-4 tracking-[-0.04em] text-[#CFCFCF] light:text-[#3F3F46]">{name}</span>
                  <span className="ml-auto font-mono text-[10px] leading-3 text-[#5A5A5A] light:text-[#A1A1A1]">ACP registry</span>
                </div>
              ))}
              <div className="flex h-9 items-center gap-2.5 bg-[#1612F8] px-3">
                <Plus strokeWidth={2} className="size-4 text-white" />
                <span className="font-mono text-xs leading-4 tracking-[-0.04em] text-white">Your own command</span>
                <span className="ml-auto font-mono text-[10px] leading-3 text-white/70">./my-agent --acp</span>
              </div>
            </div>
          </div>
        </div>
      </Section>

      <Section id="sandboxes" className="pt-10 pb-20">
        <Title lead="Run tasks on any sandbox.">Boat, E2B, Instabox and Agent37 are built in. Plug in any other.</Title>
        <div className={`grid-cols-3 ${GRID}`}>
          <SandboxTile name="Boat" mark={<BoatMark className="size-10 text-[#CFCFCF] light:text-[#71717A]" />} />
          <SandboxTile name="E2B" mark={<BracketsMark className="size-10 text-[#CFCFCF] light:text-[#71717A]" />} />
          <SandboxTile name="Instabox" mark={<CubeMark className="size-10 text-[#CFCFCF] light:text-[#71717A]" />} />
          <SandboxTile name="Agent37" mark={<TerminalMark className="size-10 text-[#CFCFCF] light:text-[#71717A]" />} />
          <div className="flex h-[180px] flex-col justify-between bg-[#1612F8] p-6">
            <div className="flex items-start justify-between">
              <LetterMark letter="c" className="size-10 text-[40px] text-white" />
              <span className={`${LABEL} text-white/70`}>Plugin</span>
            </div>
            <span className={`${CARD_TEXT} !text-white`}>Cubicle</span>
          </div>
          <div className="flex h-[180px] flex-col justify-between border border-dashed border-white/25 p-6 light:border-black/20">
            <Plus strokeWidth={1.5} className="size-10 text-[#5A5A5A] light:text-[#A1A1A1]" />
            <div className="flex flex-col gap-1">
              <span className={`${CARD_TEXT} !text-[#7C7C7C]`}>Yours</span>
              <span className="font-mono text-[11px] leading-[14px] text-[#5A5A5A] light:text-[#A1A1A1]">dray plugin add ./my-provider</span>
            </div>
          </div>
        </div>
      </Section>
    </div>
  );
}

function SandboxTile({ name, mark }: { name: string; mark: ReactNode }) {
  return (
    <div className={TILE}>
      {mark}
      <span className={CARD_TEXT}>{name}</span>
    </div>
  );
}
