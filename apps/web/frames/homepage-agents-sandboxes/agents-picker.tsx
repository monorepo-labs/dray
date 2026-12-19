import type { CSSProperties, ReactNode } from "react";
import { Check, ChevronDown, Plus } from "lucide-react";
import { AntigravityGlyph } from "@/components/AntigravityGlyph";
import { ClaudeGlyph } from "@/components/ClaudeGlyph";
import { FxGlyph } from "@/components/FxGlyph";
import { GrokGlyph } from "@/components/GrokGlyph";
import { OpenAIGlyph } from "@/components/OpenAIGlyph";
import { OpenCodeGlyph } from "@/components/OpenCodeGlyph";
import { PiGlyph } from "@/components/PiGlyph";
import { Wordmark } from "@/components/Wordmark";
import { Section, Title } from "@/components/home/Section";

/// omp's own mark from its brand art: a π in its pink-to-cyan gradient.
const OMP_PI = `url("data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 746 696"><path d="M0 0h746v150H0zM149 150h149v364H149zM448 150h149v546H448z"/></svg>')}")`;
function OmpMark({ className }: { className?: string }) {
  const style: CSSProperties = {
    background: "linear-gradient(135deg, #F84FC8 0%, #9361F2 50%, #4FC8EA 100%)",
    mask: `${OMP_PI} center / contain no-repeat`,
    WebkitMask: `${OMP_PI} center / contain no-repeat`,
  };
  return <span aria-hidden className={`inline-block shrink-0 ${className}`} style={style} />;
}

/// The eight built-in agents, each glyph drawn at whatever size the caller asks.
const AGENTS: [string, (c: string) => ReactNode][] = [
  ["Claude Code", (c) => <ClaudeGlyph className={c} />],
  ["Codex", (c) => <OpenAIGlyph className={`${c} opacity-80`} />],
  ["pi", (c) => <PiGlyph className={c} />],
  ["omp", (c) => <OmpMark className={c} />],
  ["OpenCode", (c) => <OpenCodeGlyph className={`${c} opacity-80`} />],
  ["Grok", (c) => <GrokGlyph className={`${c} opacity-80`} />],
  ["fx", (c) => <FxGlyph className={`${c} opacity-80`} />],
  ["Antigravity", (c) => <AntigravityGlyph className={c} />],
];

// Every ACP registry agent that isn't one of the eight, by registry id; the
// registry's single-colour marks are drawn as a mask over the text colour.
const ACP = [
  "amp-acp", "auggie", "autohand", "bob", "cline", "codebuddy-code", "cortex-code", "corust-agent", "crow-cli", "cursor",
  "deepagents", "devin", "dimcode", "dirac", "factory-droid", "fast-agent", "gemini", "github-copilot-cli", "gitlab-duo",
  "glm-acp-agent", "goose", "harn", "junie", "kilo", "kimchi", "kimi-code", "kiro", "minimax-code", "minion-code",
  "mistral-vibe", "muse-code", "nova", "poolside", "qoder", "qwen-code", "sigit", "stakpak", "vtcode",
];
// The homepage's own copies: the registry CDN sends no CORS header, which a
// cross-origin mask image needs in Firefox.
const REGISTRY = "/acp";

function AcpMark({ id, className = "size-7" }: { id: string; className?: string }) {
  const mask = `url("${REGISTRY}/${id}.svg") center / contain no-repeat`;
  return <span title={id} className={`block shrink-0 bg-current ${className}`} style={{ mask, WebkitMask: mask }} />;
}

function Page({ children }: { children: ReactNode }) {
  return (
    <div data-home className="min-h-screen bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <Section id="subscriptions" className="py-20">
        <Title lead="Bring your own agent subscription." />
        {children}
      </Section>
    </div>
  );
}

export const frame = { id: "yiviS", title: "Agents · Picker", width: 1440 };

const MENU = "w-[340px] rounded-[18px] bg-[#161616] p-2 shadow-[0_30px_80px_-20px_#000,inset_0_1px_0_#FFFFFF14] light:bg-white light:shadow-[0_24px_60px_-16px_#00000040,0_0_0_1px_#0000000F]";
const ROW = "flex h-11 items-center gap-3 rounded-[10px] px-3 text-[15px]";
const HEAD = "px-3 pt-3 pb-1.5 font-mono text-[11px] tracking-[0.06em] uppercase text-[#7C7C7C]";
const MORE = [["gemini", "Gemini CLI"], ["cursor", "Cursor"], ["github-copilot-cli", "GitHub Copilot"], ["goose", "Goose"]];

/// Picker: the app's own agent menu, opened large over the composer. Eight
/// built in at the top, ACP agents under them, and a way to add any other.
export default function AgentsPicker() {
  return (
    <Page>
      <div className="mx-auto mt-16 flex w-[620px] flex-col items-start">
        <div className={MENU}>
          <p className={HEAD}>Built in</p>
          {AGENTS.map(([name, glyph], i) => (
            <div key={name} className={`${ROW} ${i === 0 ? "bg-[#FFFFFF12] light:bg-[#F2F2F4]" : ""}`}>
              {glyph("size-5")}
              <span className="flex-1">{name}</span>
              {i === 0 && <Check className="size-4 text-[#9A9A9A]" />}
            </div>
          ))}
          <p className={`${HEAD} mt-1 border-t border-[#FFFFFF14] pt-4 light:border-[#0000000F]`}>ACP</p>
          {MORE.map(([id, name]) => (
            <div key={id} className={`${ROW} text-[#CFCFCF] light:text-[#3F3F46]`}>
              <AcpMark id={id} className="size-5" />
              {name}
            </div>
          ))}
          <div className={`${ROW} text-[#7C7C7C]`}>
            <Plus className="size-5" strokeWidth={1.5} />
            Add any ACP agent
          </div>
        </div>
        <div className="mt-3 w-full rounded-[22px] bg-[#161616] p-4 light:bg-[#F4F4F6]">
          <p className="h-16 text-[17px] text-[#7C7C7C]">Fix the flaky upload test</p>
          <div className="flex items-center gap-2">
            <span className="flex h-9 items-center gap-2 rounded-full bg-[#FFFFFF14] px-3 text-[14px] light:bg-white">
              {AGENTS[0][1]("size-4")}
              Claude Code
              <ChevronDown className="size-3.5 text-[#7C7C7C]" />
            </span>
            <span className="ml-auto size-9 rounded-full bg-[#1612F8]" />
          </div>
        </div>
      </div>
    </Page>
  );
}
