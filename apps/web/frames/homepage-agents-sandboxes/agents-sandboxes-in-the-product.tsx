import type { ReactNode } from "react";
import { ArrowUp, Check, ChevronDown, Laptop, Plus } from "lucide-react";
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

export const frame = { id: "zLsCb", title: "Agents and sandboxes · In the product", width: 1440, of: "frame:homepage-agents-sandboxes/agents-sandboxes" };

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
  ["Claude Code", <ClaudeGlyph key="claude" className="size-4 shrink-0" />],
  ["Codex", <OpenAIGlyph key="codex" className="size-4 shrink-0 opacity-80" />],
  ["pi", <PiGlyph key="pi" className="size-4 shrink-0" />],
  ["omp", <OmpGlyph key="omp" className="size-4 shrink-0" />, true],
  ["OpenCode", <OpenCodeGlyph key="opencode" className="size-4 shrink-0 opacity-80" />],
  ["Grok", <GrokGlyph key="grok" className="size-4 shrink-0 opacity-80" />],
  ["fx", <FxGlyph key="fx" className="size-4 shrink-0 opacity-80" />],
  ["Antigravity", <AntigravityGlyph key="antigravity" className="size-4 shrink-0" />],
];
const MARK = "size-4 shrink-0 text-[#CFCFCF] light:text-[#71717A]";
const MACHINES: [string, ReactNode, string?][] = [
  ["This Mac", <Laptop key="mac" strokeWidth={1.5} className={MARK} />],
  ["Boat", <BoatMark key="boat" className={MARK} />],
  ["E2B", <BracketsMark key="e2b" className={MARK} />],
  ["Instabox", <CubeMark key="instabox" className={MARK} />],
  ["Agent37", <TerminalMark key="agent37" className={MARK} />],
  ["Cubicle", <LetterMark key="cubicle" letter="c" className="size-4 text-[16px] text-white" />, "Plugin"],
];

const NEW = `${LABEL} bg-[#FFE14D] px-1 py-0.5 text-[#0B0B0F] !text-[9px]`;
const BTN = "inline-flex h-10 items-center gap-2 rounded-[6px] px-4 text-[14px] leading-5 font-medium";
const STRIP_GLYPH = "[&>svg]:size-5 [&>span]:size-5 flex items-center";

/// Direction 3: say it at the top, then show it where it happens. The hero
/// gains a two-line "works with" strip under its buttons, and a section further
/// down draws the new-task composer with both pickers open.
export default function AgentsSandboxesInTheProduct() {
  return (
    <div data-home className="min-h-screen bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <Section id="hero" className="pt-[81px] pb-20">
        <div className="lg:ml-[102px] lg:max-w-[756px]">
          <p className="mb-4 text-[14px] leading-5 tracking-[-0.01em] text-white/30 light:text-black/40">Free and open source</p>
          <h1 className="text-[46px] leading-[54px] font-[350] tracking-[-0.03em] text-balance">
            Work on dozens of coding tasks without getting overwhelmed.
          </h1>
          <div className="mt-8 flex items-center gap-3">
            <span className={`${BTN} bg-white text-[#0B0B0F] light:bg-[#0A0A0A] light:text-white`}>Download for Mac</span>
            <span className={`${BTN} border border-white/20 light:border-black/15`}>Linux</span>
            <span className={`${BTN} border border-white/20 light:border-black/15`}>Windows</span>
          </div>

          <div className="mt-10 flex flex-col border-y border-white/15 light:border-black/10">
            <StripRow label="Any agent">
              {AGENTS.map(([name, glyph, isNew]) => (
                <span key={name} title={name} className={`${STRIP_GLYPH} gap-1.5`}>
                  {glyph}
                  {isNew && <span className={`!size-auto ${NEW}`}>New</span>}
                </span>
              ))}
              <span className="text-[14px] leading-5 text-[#8A8A8A]">+ any ACP agent</span>
            </StripRow>
            <StripRow label="Any sandbox">
              {MACHINES.slice(1).map(([name, mark]) => (
                <span key={name} className="flex items-center gap-1.5 text-[14px] leading-5">
                  {name === "Cubicle" ? <LetterMark letter="c" className="size-4 text-[16px] text-[#1612F8]" ink="text-white" /> : mark}
                  {name}
                </span>
              ))}
              <span className="text-[14px] leading-5 text-[#8A8A8A]">+ yours</span>
            </StripRow>
          </div>
        </div>
        <div className="mt-12 flex h-[120px] items-center justify-center bg-[#FFFFFF0D] font-mono text-[11px] tracking-[0.06em] text-[#5A5A5A] uppercase light:bg-[#F4F4F5]">
          The live app window, as today
        </div>
      </Section>

      <Section id="pick" className="py-20">
        <Title lead="Pick the agent and the machine for every task.">omp is new. Any ACP agent and any sandbox plug in beside the rest.</Title>

        <div className="relative mt-20 flex justify-center">
          <div className="relative w-[720px] pt-[400px]">
            <Menu className="bottom-[142px] left-4" title="Agent" footer="Add ACP agent">
              {AGENTS.map(([name, glyph, isNew]) => (
                <MenuRow key={name} picked={name === "omp"}>
                  {glyph}
                  {name}
                  {isNew && <span className={`ml-auto ${NEW}`}>New</span>}
                </MenuRow>
              ))}
            </Menu>
            <Menu className="bottom-[142px] left-[272px]" title="Runs on" footer="Add sandbox plugin">
              {MACHINES.map(([name, mark, note]) => (
                <MenuRow key={name} picked={name === "Cubicle"}>
                  {mark}
                  {name}
                  {note && <span className="ml-auto font-mono text-[10px] leading-3 opacity-60">{note}</span>}
                </MenuRow>
              ))}
            </Menu>

            <div className="rounded-[14px] bg-[#1C1C1E] p-4 shadow-[0_0_0_1px_#FFFFFF14,0_20px_60px_-20px_#000] light:bg-white light:shadow-[0_0_0_1px_#0000001A,0_20px_60px_-30px_#0000004D]">
              <p className="min-h-12 text-[15px] leading-[22px]">Fix the login loop on Safari, then open a PR.</p>
              <div className="mt-3 flex items-center gap-1.5">
                <Chip>
                  <OmpGlyph className="size-3.5" />
                  omp
                </Chip>
                <Chip>
                  <LetterMark letter="c" className="size-3.5 text-[14px] text-current" ink="text-[#1C1C1E] light:text-white" />
                  Cubicle
                </Chip>
                <span className="ml-auto flex size-8 items-center justify-center rounded-full bg-[#1612F8] text-white">
                  <ArrowUp strokeWidth={2} className="size-4" />
                </span>
              </div>
            </div>
          </div>
        </div>
      </Section>
    </div>
  );
}

function StripRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex min-h-12 items-center gap-5 border-t border-white/15 py-3 first:border-t-0 light:border-black/10">
      <span className={`w-[104px] shrink-0 text-[#8A8A8A] ${LABEL}`}>{label}</span>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">{children}</div>
    </div>
  );
}

function Menu({ className, title, footer, children }: { className: string; title: string; footer: string; children: ReactNode }) {
  return (
    <div className={`absolute flex w-[240px] flex-col rounded-[10px] bg-[#232325] p-1 shadow-[0_0_0_1px_#FFFFFF14,0_16px_40px_-12px_#000000CC] light:bg-white light:shadow-[0_0_0_1px_#0000001A,0_16px_40px_-16px_#00000040] ${className}`}>
      <span className={`px-2.5 pt-1.5 pb-1 text-[#8A8A8A] ${LABEL} !text-[10px]`}>{title}</span>
      {children}
      <div className="my-1 h-px bg-white/[0.08] light:bg-black/[0.08]" />
      <div className="flex h-8 items-center gap-2.5 rounded-[6px] px-2.5 text-[13px] text-[#CFCFCF] light:text-[#3F3F46]">
        <Plus strokeWidth={1.5} className="size-4 shrink-0" />
        {footer}
      </div>
    </div>
  );
}

function MenuRow({ picked, children }: { picked?: boolean; children: ReactNode }) {
  return (
    <div className={`flex h-8 items-center gap-2.5 rounded-[6px] px-2.5 text-[13px] ${picked ? "bg-[#1612F8] text-white" : ""}`}>
      {children}
      {picked && <Check strokeWidth={2} className="size-3.5 shrink-0" />}
    </div>
  );
}

function Chip({ children }: { children: ReactNode }) {
  return (
    <span className="flex h-8 items-center gap-1.5 rounded-[8px] bg-[#FFFFFF14] px-2.5 text-[13px] light:bg-[#F4F4F5]">
      {children}
      <ChevronDown strokeWidth={1.5} className="size-3.5 opacity-60" />
    </span>
  );
}
