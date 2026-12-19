import type { ReactNode } from "react";
import { Laptop } from "lucide-react";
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

export const frame = { id: "b6zZU", title: "Agents and sandboxes · Fleet", width: 1440, of: "frame:homepage-agents-sandboxes/agents-sandboxes" };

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
const MARK = `${G} text-[#CFCFCF] light:text-[#71717A]`;
const TILE_MARK = "size-4 shrink-0 text-[16px] text-[#CFCFCF] light:text-[#71717A]";

type Agent = { name: string; mark: ReactNode; note?: string };
type Machine = { name: string; mark: ReactNode; note?: string };
type Status = "working" | "ready" | "waiting" | "done";

const A = {
  omp: { name: "omp", mark: <OmpGlyph className={G} />, note: "New" },
  claude: { name: "Claude Code", mark: <ClaudeGlyph className={G} /> },
  codex: { name: "Codex", mark: <OpenAIGlyph className={`${G} opacity-80`} /> },
  pi: { name: "pi", mark: <PiGlyph className={G} /> },
  goose: { name: "goose", mark: <LetterMark letter="g" className={TILE_MARK} ink="text-[#0A0A0A] light:text-white" />, note: "ACP" },
  grok: { name: "Grok", mark: <GrokGlyph className={`${G} opacity-80`} /> },
  mine: { name: "my-agent", mark: <LetterMark letter="m" className={TILE_MARK} ink="text-[#0A0A0A] light:text-white" />, note: "Your own" },
  opencode: { name: "OpenCode", mark: <OpenCodeGlyph className={`${G} opacity-80`} /> },
  fx: { name: "fx", mark: <FxGlyph className={`${G} opacity-80`} /> },
  antigravity: { name: "Antigravity", mark: <AntigravityGlyph className={G} /> },
} satisfies Record<string, Agent>;

const M = {
  mac: { name: "This Mac", mark: <Laptop strokeWidth={1.5} className={MARK} /> },
  boat: { name: "Boat", mark: <BoatMark className={MARK} /> },
  e2b: { name: "E2B", mark: <BracketsMark className={MARK} /> },
  instabox: { name: "Instabox", mark: <CubeMark className={MARK} /> },
  agent37: { name: "Agent37", mark: <TerminalMark className={MARK} /> },
  cubicle: { name: "Cubicle", mark: <LetterMark letter="c" className="size-4 shrink-0 text-[16px] text-[#1612F8]" ink="text-white" />, note: "Plugin" },
} satisfies Record<string, Machine>;

const TASKS: [string, Agent, Machine, Status][] = [
  ["Fix the login loop on Safari", A.omp, M.cubicle, "working"],
  ["Add dark mode to settings", A.claude, M.boat, "ready"],
  ["Migrate billing to Stripe v2", A.codex, M.e2b, "working"],
  ["Bump the Shiki version", A.pi, M.mac, "done"],
  ["Write the onboarding emails", A.goose, M.instabox, "waiting"],
  ["Find the flaky checkout test", A.grok, M.agent37, "working"],
  ["Profile the cold start", A.mine, M.boat, "working"],
  ["Port the CLI to Windows", A.opencode, M.e2b, "ready"],
  ["Tidy the README", A.fx, M.mac, "done"],
  ["Plan the search rewrite", A.antigravity, M.cubicle, "working"],
];

const STATUS: Record<Status, [string, string]> = {
  working: ["Working", "bg-[#1612F8]"],
  ready: ["PR ready", "bg-[#3FB950]"],
  waiting: ["Waiting on you", "bg-[#FFE14D]"],
  done: ["Done", "bg-[#5A5A5A]"],
};

const COLS = "grid grid-cols-[1fr_210px_190px_150px] items-center gap-4 px-5";
const NOTE = "font-mono text-[10px] leading-3 tracking-[0.04em] uppercase";

/// Direction 5: show the mix, not the menu. A board of ten running tasks,
/// each on its own agent and its own machine, omp and an ACP agent and a
/// plugged-in sandbox among them, counted up underneath.
export default function AgentsSandboxesFleet() {
  return (
    <div data-home className="min-h-screen bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <Section id="fleet" className="py-20">
        <Title lead="Every task picks its own agent and machine.">omp is built in now. Any ACP agent and any sandbox plug in beside the rest.</Title>

        <div className="mt-20 border border-[#FFFFFF26] light:border-black/10">
          <div className={`${COLS} h-10 border-b border-[#FFFFFF26] text-[#8A8A8A] light:border-black/10 ${LABEL}`}>
            <span>Task</span>
            <span>Agent</span>
            <span>Runs on</span>
            <span>Status</span>
          </div>
          {TASKS.map(([title, agent, machine, status], i) => (
            <div key={title} className={`${COLS} h-12 text-[14px] leading-5 ${i ? "border-t border-white/[0.06] light:border-black/[0.06]" : ""}`}>
              <span className="truncate">{title}</span>
              <Cell item={agent} />
              <Cell item={machine} />
              <span className="flex items-center gap-2 text-[#CFCFCF] light:text-[#3F3F46]">
                <span className={`size-1.5 rounded-full ${STATUS[status][1]}`} />
                {STATUS[status][0]}
              </span>
            </div>
          ))}
        </div>

        <div className="mt-[2px] grid grid-cols-3 gap-[2px]">
          <Count n="10" label="agents on one board" body="Eight built in, an ACP agent from the registry, and one of your own." />
          <Count n="6" label="machines" body="This Mac, four sandboxes built in, and Cubicle by plugin." />
          <Count n="1" label="app" body="Every task, its chat and its PR in one window." />
        </div>
      </Section>
    </div>
  );
}

function Cell({ item }: { item: Agent | Machine }) {
  return (
    <span className="flex min-w-0 items-center gap-2">
      {item.mark}
      <span className="truncate">{item.name}</span>
      {item.note === "New" ? (
        <span className={`bg-[#FFE14D] px-1 py-0.5 text-[#0B0B0F] ${NOTE}`}>New</span>
      ) : (
        item.note && <span className={`text-[#5A5A5A] light:text-[#A1A1A1] ${NOTE}`}>{item.note}</span>
      )}
    </span>
  );
}

function Count({ n, label, body }: { n: string; label: string; body: string }) {
  return (
    <div className={`flex flex-col gap-3 p-6 ${CARD}`}>
      <span className="flex items-baseline gap-2">
        <span className="text-[40px] leading-[44px] font-light tracking-[-0.03em]">{n}</span>
        <span className={`text-[#8A8A8A] ${LABEL}`}>{label}</span>
      </span>
      <p className={CARD_BODY}>{body}</p>
    </div>
  );
}
