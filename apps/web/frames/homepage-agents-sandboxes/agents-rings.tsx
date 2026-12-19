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

export const frame = { id: "z7e46", title: "Agents · Rings", width: 1440 };

const W = 1200;
const H = 640;
const at = (i: number, n: number, rx: number, ry: number, start = -90) => {
  const a = ((start + (360 / n) * i) * Math.PI) / 180;
  return { x: W / 2 + rx * Math.cos(a), y: H / 2 + ry * Math.sin(a) };
};
function ring(rx: number, ry: number) {
  return `M${W / 2 - rx} ${H / 2}a${rx} ${ry} 0 1 0 ${2 * rx} 0a${rx} ${ry} 0 1 0 ${-2 * rx} 0Z`;
}

/// Rings: Dray in the middle, the eight built-in agents close around it in
/// colour, and every ACP agent on a wide outer ring in grey. One picture
/// that says "all of them".
export default function AgentsRings() {
  return (
    <Page>
      <div className="relative mx-auto mt-12" style={{ width: W, height: H }}>
        <svg viewBox={`0 0 ${W} ${H}`} className="absolute inset-0 size-full" fill="none">
          <path d={ring(290, 160)} stroke="currentColor" className="text-[#262626] light:text-[#E2E2E6]" />
          <path d={ring(560, 300)} stroke="currentColor" strokeDasharray="2 6" className="text-[#262626] light:text-[#D2D2D8]" />
        </svg>
        <span
          className="absolute flex h-[80px] w-[190px] items-center justify-center rounded-[22px] bg-white text-black light:bg-[#0A0A0A] light:text-white"
          style={{ left: W / 2 - 95, top: H / 2 - 40, boxShadow: "0 0 90px -10px #1612F8" }}
        >
          <Wordmark className="h-6" />
        </span>
        {AGENTS.map(([name, glyph], i) => {
          const p = at(i, AGENTS.length, 290, 160, -67.5);
          return (
            <span
              key={name}
              title={name}
              className="absolute flex size-[76px] items-center justify-center rounded-full bg-[#1A1A1A] light:bg-white light:shadow-[0_1px_3px_#00000026,0_0_0_1px_#0000000F]"
              style={{ left: p.x - 38, top: p.y - 38 }}
            >
              {glyph("size-9")}
            </span>
          );
        })}
        {ACP.map((id, i) => {
          const p = at(i, ACP.length, 560, 300);
          return (
            <span key={id} className="absolute text-[#8A8A8A] light:text-[#71717A]" style={{ left: p.x - 14, top: p.y - 14 }}>
              <AcpMark id={id} />
            </span>
          );
        })}
      </div>
      <p className="mt-6 text-center font-mono text-[11px] tracking-[0.06em] uppercase text-[#7C7C7C]">
        8 built in · any ACP agent, even your own
      </p>
    </Page>
  );
}
