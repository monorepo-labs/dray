import type { ReactNode } from "react";
import { Laptop, Plus } from "lucide-react";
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

export const frame = { id: "URGRq", title: "Agents and sandboxes · Switchboard", width: 1440, of: "frame:homepage-agents-sandboxes/agents-sandboxes" };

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

const G = "size-4 shrink-0";
const AGENTS: [string, ReactNode, boolean?][] = [
  ["Claude Code", <ClaudeGlyph key="claude" className={G} />],
  ["Codex", <OpenAIGlyph key="codex" className={`${G} opacity-80`} />],
  ["pi", <PiGlyph key="pi" className={G} />],
  ["omp", <OmpGlyph key="omp" className={G} />, true],
  ["OpenCode", <OpenCodeGlyph key="opencode" className={`${G} opacity-80`} />],
  ["Grok", <GrokGlyph key="grok" className={`${G} opacity-80`} />],
  ["fx", <FxGlyph key="fx" className={`${G} opacity-80`} />],
  ["Antigravity", <AntigravityGlyph key="antigravity" className={G} />],
];
const MARK = `${G} text-[#CFCFCF] light:text-[#71717A]`;
const MACHINES: [string, ReactNode, string?][] = [
  ["This Mac", <Laptop key="mac" strokeWidth={1.5} className={MARK} />],
  ["Boat", <BoatMark key="boat" className={MARK} />],
  ["E2B", <BracketsMark key="e2b" className={MARK} />],
  ["Instabox", <CubeMark key="instabox" className={MARK} />],
  ["Agent37", <TerminalMark key="agent37" className={MARK} />],
  ["Cubicle", <LetterMark key="cubicle" letter="c" className="size-4 text-[16px] text-white" />, "Plugin"],
];

// The diagram's grid: 40px rows under a 30px header; the shorter machine list
// is centred on the agent list, and every line meets the task card's middle.
const ROW = 40;
const HEAD = 30;
const AGENT_ROWS = AGENTS.length + 1;
const MACHINE_ROWS = MACHINES.length + 1;
const HEIGHT = HEAD + AGENT_ROWS * ROW;
const MID = HEAD + (AGENT_ROWS * ROW) / 2;
const MACHINE_TOP = ((AGENT_ROWS - MACHINE_ROWS) * ROW) / 2;
const agentY = (i: number) => HEAD + ROW / 2 + i * ROW;
const machineY = (i: number) => MACHINE_TOP + HEAD + ROW / 2 + i * ROW;
const PICKED_AGENT = 3;
const PICKED_MACHINE = 5;

const NEW = `${LABEL} bg-[#FFE14D] px-1 py-0.5 text-[#0B0B0F] !text-[9px]`;
const LIST = "absolute flex w-[240px] flex-col";
const ROW_BASE = "flex h-10 items-center gap-2.5 border-t border-white/[0.06] px-3 text-[14px] leading-5 light:border-black/[0.06]";

/// Direction 2: one section, one picture. Every agent on the left, every
/// machine on the right, wired through a task in the middle; one route lit.
export default function AgentsSandboxesSwitchboard() {
  const curve = (x1: number, y1: number, x2: number, y2: number) => `M${x1} ${y1}C${(x1 + x2) / 2} ${y1} ${(x1 + x2) / 2} ${y2} ${x2} ${y2}`;
  return (
    <div data-home className="min-h-screen bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <Section id="anywhere" className="py-20">
        <Title lead="Any agent, on any machine.">Pick both when you start a task. Swap in your own for either.</Title>

        <div className="relative mt-20" style={{ height: HEIGHT }}>
          <svg viewBox={`0 0 960 ${HEIGHT}`} className="absolute inset-0 size-full" fill="none">
            {AGENTS.map((_, i) => (
              <path key={`a${i}`} d={curve(240, agentY(i), 360, MID)} className="stroke-white/15 light:stroke-black/15" />
            ))}
            <path d={curve(240, agentY(AGENTS.length), 360, MID)} strokeDasharray="3 3" className="stroke-white/15 light:stroke-black/15" />
            {MACHINES.map((_, i) => (
              <path key={`m${i}`} d={curve(600, MID, 720, machineY(i))} className="stroke-white/15 light:stroke-black/15" />
            ))}
            <path d={curve(600, MID, 720, machineY(MACHINES.length))} strokeDasharray="3 3" className="stroke-white/15 light:stroke-black/15" />
            <path d={curve(240, agentY(PICKED_AGENT), 360, MID)} stroke="#1612F8" strokeWidth="2" />
            <path d={curve(600, MID, 720, machineY(PICKED_MACHINE))} stroke="#1612F8" strokeWidth="2" />
          </svg>

          <div className={`left-0 top-0 ${LIST} ${CARD}`}>
            <div className={`flex h-[30px] items-center px-3 text-[#8A8A8A] ${LABEL}`}>Agent</div>
            {AGENTS.map(([name, glyph, isNew], i) => (
              <div key={name} className={`${ROW_BASE} ${i === PICKED_AGENT ? "!border-transparent bg-[#1612F8] text-white" : ""}`}>
                {glyph}
                {name}
                {isNew && <span className={`ml-auto ${NEW}`}>New</span>}
              </div>
            ))}
            <div className={`${ROW_BASE} text-[#8A8A8A]`}>
              <Plus strokeWidth={1.5} className={G} />
              Any ACP agent
              <span className="ml-auto font-mono text-[10px] leading-3 text-[#5A5A5A] light:text-[#A1A1A1]">or yours</span>
            </div>
          </div>

          <div className="absolute left-[360px] flex w-[240px] -translate-y-1/2 flex-col gap-4 bg-[#0A0A0A] p-5 shadow-[0_0_0_1px_#1612F8,0_10px_40px_-10px_#1612F880] light:bg-white" style={{ top: MID }}>
            <span className={`text-[#8A8A8A] ${LABEL}`}>New task</span>
            <p className="text-[17px] leading-6 tracking-[-0.01em]">Fix the login loop on Safari</p>
            <div className="flex flex-wrap gap-1.5">
              <span className="flex h-6 items-center gap-1.5 bg-[#FFFFFF1A] px-2 font-mono text-[11px] light:bg-[#EFEFF1]">
                <OmpGlyph className="size-3" />
                omp
              </span>
              <span className="flex h-6 items-center gap-1.5 bg-[#FFFFFF1A] px-2 font-mono text-[11px] light:bg-[#EFEFF1]">
                <LetterMark letter="c" className="size-3 text-[12px] text-current" ink="text-black light:text-white" />
                Cubicle
              </span>
            </div>
          </div>

          <div className={`left-[720px] ${LIST} ${CARD}`} style={{ top: MACHINE_TOP }}>
            <div className={`flex h-[30px] items-center px-3 text-[#8A8A8A] ${LABEL}`}>Runs on</div>
            {MACHINES.map(([name, mark, note], i) => (
              <div key={name} className={`${ROW_BASE} ${i === PICKED_MACHINE ? "!border-transparent bg-[#1612F8] text-white" : ""}`}>
                {mark}
                {name}
                {note && <span className={`ml-auto ${LABEL} !text-[9px] opacity-70`}>{note}</span>}
              </div>
            ))}
            <div className={`${ROW_BASE} text-[#8A8A8A]`}>
              <Plus strokeWidth={1.5} className={G} />
              Your sandbox
              <span className="ml-auto font-mono text-[10px] leading-3 text-[#5A5A5A] light:text-[#A1A1A1]">plugin</span>
            </div>
          </div>
        </div>

        <div className="mt-20 grid grid-cols-3 divide-x divide-[#FFFFFF26] border border-[#FFFFFF26] light:divide-black/10 light:border-black/10">
          <Column title="Eight agents built in." body="Claude Code, Codex, pi, omp, OpenCode, Grok, fx and Antigravity, on the plan you already pay for." />
          <Column title="Or any ACP agent." body="Add one of the 44 in the ACP registry, or your own command. It takes tasks like the rest." />
          <Column title="Any sandbox, by plugin." body="Boat, E2B, Instabox and Agent37 are built in. Cubicle plugs in, and yours can too." />
        </div>
      </Section>
    </div>
  );
}

function Column({ title, body }: { title: string; body: string }) {
  return (
    <div className="flex flex-col gap-2 p-6">
      <h3 className={CARD_TITLE}>{title}</h3>
      <p className={CARD_BODY}>{body}</p>
    </div>
  );
}
