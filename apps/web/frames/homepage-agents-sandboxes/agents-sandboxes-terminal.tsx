import type { ReactNode } from "react";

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

export const frame = { id: "H6vWh", title: "Agents and sandboxes · Terminal", width: 1440, of: "frame:homepage-agents-sandboxes/agents-sandboxes" };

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

const G = "size-3.5 shrink-0";
const MARK = `${G} text-[#CFCFCF] light:text-[#71717A]`;

const HARNESSES: [string, ReactNode, boolean?][] = [
  ["claude_code", <ClaudeGlyph key="c" className={G} />],
  ["codex", <OpenAIGlyph key="x" className={`${G} opacity-80`} />],
  ["pi", <PiGlyph key="p" className={G} />],
  ["omp", <OmpGlyph key="o" className={G} />, true],
  ["opencode", <OpenCodeGlyph key="oc" className={`${G} opacity-80`} />],
  ["grok", <GrokGlyph key="g" className={`${G} opacity-80`} />],
  ["fx", <FxGlyph key="f" className={`${G} opacity-80`} />],
  ["antigravity", <AntigravityGlyph key="a" className={G} />],
];
const MACHINES: [string, ReactNode][] = [
  ["boat", <BoatMark key="b" className={MARK} />],
  ["e2b", <BracketsMark key="e" className={MARK} />],
  ["instabox", <CubeMark key="i" className={MARK} />],
  ["agent37", <TerminalMark key="a" className={MARK} />],
  ["cubicle", <LetterMark key="c" letter="c" className="size-3.5 shrink-0 text-[14px] text-[#1612F8]" ink="text-white" />],
];

const MONO = "font-mono text-[13px] leading-[22px] tracking-[-0.02em]";
const CHIP = "flex h-7 items-center gap-1.5 border border-white/15 px-2 font-mono text-[12px] light:border-black/10";

/// Direction 6: for the reader who lives in a terminal. The pitch is three
/// real `dray` commands: add a sandbox plugin, connect it, start an omp task
/// on it. Under the window, every value `--harness` and `--machine` take.
export default function AgentsSandboxesTerminal() {
  return (
    <div data-home className="min-h-screen bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <Section id="cli" className="py-20">
        <Title lead="Any agent. Any sandbox. One line.">Name both when you start a task, from the app or the command line.</Title>

        <div className="mt-20 overflow-clip bg-[#0A0A0A] shadow-[inset_0_0_0_1px_#FFFFFF1F]">
          <div className="flex h-9 items-center gap-2 border-b border-white/[0.08] px-4">
            <span className="size-3 rounded-full bg-[#3D3D3D]" />
            <span className="size-3 rounded-full bg-[#3D3D3D]" />
            <span className="size-3 rounded-full bg-[#3D3D3D]" />
            <span className="mx-auto font-mono text-[11px] text-[#5A5A5A]">~/pennant</span>
          </div>
          <div className={`flex flex-col gap-1 px-6 py-6 text-[#CFCFCF] ${MONO}`}>
            <Cmd>
              dray plugin add <B>cubicle</B>
            </Cmd>
            <Out>Cubicle 1.0.0 by yogesharc, pinned at c079a88. Installed.</Out>
            <Cmd>
              dray sandbox connect <B>cubicle</B> --key-file ~/.keys/cubicle
            </Cmd>
            <Out>Connected.</Out>
            <Cmd>
              dray session new --harness <B>omp</B> --machine <B>cubicle</B> &quot;Fix the login loop on Safari&quot;
            </Cmd>
            <Out>
              Started <span className="text-white">Fix the login loop on Safari</span>: omp on a fresh Cubicle box.
            </Out>
            <div className="mt-2 flex items-center gap-2">
              <span className="text-[#3FB950]">$</span>
              <span className="h-4 w-2 bg-[#CFCFCF]" />
            </div>
          </div>
        </div>

        <div className="mt-[2px] grid grid-cols-2 gap-[2px]">
          <Flag flag="--harness" body="Eight built in, omp the newest. Add any ACP agent in Settings, from the registry or your own command, and give it tasks the same way.">
            {HARNESSES.map(([name, glyph, isNew]) => (
              <span key={name} className={`${CHIP} ${isNew ? "!border-[#FFE14D]" : ""}`}>
                {glyph}
                {name}
                {isNew && <span className="bg-[#FFE14D] px-1 text-[10px] text-[#0B0B0F] uppercase">New</span>}
              </span>
            ))}
            <span className={`${CHIP} border-dashed text-[#8A8A8A]`}>+ any ACP agent</span>
          </Flag>
          <Flag flag="--machine" body="This Mac by default. Four sandboxes built in; any other plugs in with dray plugin add.">
            {MACHINES.map(([name, mark]) => (
              <span key={name} className={CHIP}>
                {mark}
                {name}
              </span>
            ))}
            <span className={`${CHIP} border-dashed text-[#8A8A8A]`}>+ your plugin</span>
          </Flag>
        </div>
      </Section>
    </div>
  );
}

function Cmd({ children }: { children: ReactNode }) {
  return (
    <p className="mt-2 first:mt-0">
      <span className="mr-2 text-[#3FB950]">$</span>
      {children}
    </p>
  );
}

function Out({ children }: { children: ReactNode }) {
  return <p className="pl-4 text-[#7C7C7C]">{children}</p>;
}

function B({ children }: { children: ReactNode }) {
  return <span className="text-white">{children}</span>;
}

function Flag({ flag, body, children }: { flag: string; body: string; children: ReactNode }) {
  return (
    <div className={`flex flex-col gap-4 p-6 ${CARD}`}>
      <span className="font-mono text-[15px] leading-5 text-white light:text-[#0A0A0A]">{flag}</span>
      <div className="flex flex-wrap gap-1.5">{children}</div>
      <p className={CARD_BODY}>{body}</p>
    </div>
  );
}
