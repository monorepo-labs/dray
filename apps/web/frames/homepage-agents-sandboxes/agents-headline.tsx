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

export const frame = { id: "w09bR", title: "Agents · Headline", width: 1440 };

const BIG = "text-[52px] leading-[76px] font-light tracking-[-0.035em]";
const FIRST = ["gemini", "cursor", "goose", "cline", "kiro"];

/// Headline: the agents are the picture. Every built-in name set big with its
/// mark, running on like one sentence, and ending on the ACP agents as a
/// small stack of marks: nothing to read past the names themselves.
export default function AgentsHeadline() {
  return (
    <Page>
      <p className={`mx-auto mt-16 max-w-[1120px] text-center ${BIG}`}>
        {AGENTS.map(([name, glyph]) => (
          <span key={name} className="mx-3 inline-flex items-center gap-3 whitespace-nowrap align-middle">
            {glyph("size-11")}
            {name}
          </span>
        ))}
        <span className="mx-3 inline-flex items-center gap-4 whitespace-nowrap align-middle text-[#7C7C7C] light:text-[#71717A]">
          <span className="flex items-center">
            {FIRST.map((id, i) => (
              <span
                key={id}
                className="flex size-14 items-center justify-center rounded-full border-4 border-black bg-[#262626] text-[#E5E5E5] light:border-white light:bg-[#EFEFF1] light:text-[#3F3F46]"
                style={{ marginLeft: i ? -16 : 0 }}
              >
                <AcpMark id={id} className="size-6" />
              </span>
            ))}
          </span>
          any ACP agent, even your own
        </span>
      </p>
    </Page>
  );
}
