import type { ReactNode } from "react";
import { AntigravityGlyph } from "@/components/AntigravityGlyph";
import { ClaudeGlyph } from "@/components/ClaudeGlyph";
import { FxGlyph } from "@/components/FxGlyph";
import { GrokGlyph } from "@/components/GrokGlyph";
import { OpenAIGlyph } from "@/components/OpenAIGlyph";
import { OmpGlyph } from "@/components/OmpGlyph";
import { OpenCodeGlyph } from "@/components/OpenCodeGlyph";
import { PiGlyph } from "@/components/PiGlyph";
import { CARD, CARD_TEXT, GRID, Section, Title } from "@/components/home/Section";

export const AGENTS: [string, ReactNode][] = [
  ["Claude Code", <ClaudeGlyph key="claude" className="size-10" />],
  ["Codex", <OpenAIGlyph key="codex" className="size-10 opacity-80" />],
  ["pi", <PiGlyph key="pi" className="size-10" />],
  ["omp", <OmpGlyph key="omp" className="h-9 w-10" />],
  ["OpenCode", <OpenCodeGlyph key="opencode" className="size-10 opacity-80" />],
  ["Grok", <GrokGlyph key="grok" className="size-10 opacity-80" />],
  ["fx", <FxGlyph key="fx" className="size-10 opacity-80" />],
  ["Antigravity", <AntigravityGlyph key="antigravity" className="size-10" />],
];

// Every agent in the ACP registry that isn't one of the eight above, by its
// registry id. Their marks are the registry's own single-colour SVGs, kept in
// public/acp since its CDN sends no CORS header and a mask image needs one.
const ACP = [
  "amp-acp", "auggie", "autohand", "bob", "cline", "codebuddy-code", "cortex-code", "corust-agent", "crow-cli", "cursor",
  "deepagents", "devin", "dimcode", "dirac", "factory-droid", "fast-agent", "gemini", "github-copilot-cli", "gitlab-duo",
  "glm-acp-agent", "goose", "harn", "junie", "kilo", "kimchi", "kimi-code", "kiro", "minimax-code", "minion-code",
  "mistral-vibe", "muse-code", "nova", "poolside", "qoder", "qwen-code", "sigit", "stakpak", "vtcode",
];
const ACP_ROWS = [ACP.slice(0, 13), ACP.slice(13, 26), ACP.slice(26)];
const FADE = "linear-gradient(90deg, transparent 0, #000 18%, #000 82%, transparent 100%)";

/// The agents a reader already pays for: a title, two rows of logo cards, a
/// wall of ACP marks running off both edges of the last one, and the blue pixel
/// field spilling off the rows' corner.
export function Subscriptions() {
  return (
    <Section id="subscriptions" className="py-20">
      <PixelField viewBox="0 0 480 300" className="pointer-events-none absolute top-0 left-[720px] h-[300px] w-[480px] max-lg:hidden" />
      <Title lead="Bring your own agent subscription." />
      <div className={`relative grid-cols-2 sm:grid-cols-4 ${GRID}`}>
        {AGENTS.map(([name, glyph]) => (
          <div
            key={name}
            className={`flex h-[132px] flex-col justify-between p-6 sm:h-[180px] ${CARD}`}
          >
            {glyph}
            <span className={CARD_TEXT}>{name}</span>
          </div>
        ))}
        <div className={`col-span-full flex h-[300px] flex-col justify-between overflow-hidden py-6 ${CARD}`}>
          <div aria-hidden className="flex flex-col gap-6 text-[#CFCFCF] light:text-[#52525B]" style={{ maskImage: FADE, WebkitMaskImage: FADE }}>
            {ACP_ROWS.map((row, i) => (
              <div key={i} className="flex justify-center gap-14" style={{ marginLeft: i === 1 ? 92 : 0 }}>
                {row.map((id) => {
                  const mask = `url("/acp/${id}.svg") center / contain no-repeat`;
                  return <span key={id} className="block size-10 shrink-0 bg-current" style={{ mask, WebkitMask: mask }} />;
                })}
              </div>
            ))}
          </div>
          <span className={`px-6 ${CARD_TEXT}`}>Any ACP agent, even your own</span>
        </div>
      </div>
    </Section>
  );
}

// [column, row, shade] on a 20px grid, drawn once in Paper and kept as drawn:
// a cluster rising from the cards' top-right corner, brightest nearest it.
const SHADES = ["#08066B", "#0B09A0", "#110ED0", "#1612F8", "#3B38FF"];
const PIXELS = [
  [6,0,1],[7,0,2],[8,0,2],[11,0,3],[17,0,1],[4,1,1],[5,1,1],[7,1,2],[9,1,2],[11,1,2],[15,1,1],[16,1,2],[18,1,1],[19,1,0],
  [8,2,2],[12,2,3],[14,2,3],[15,2,3],[16,2,2],[17,2,2],[20,2,1],[6,3,2],[7,3,3],[8,3,2],[9,3,4],[10,3,3],[11,3,3],[13,3,3],
  [15,3,2],[4,4,2],[5,4,2],[6,4,3],[9,4,4],[10,4,4],[11,4,3],[13,4,4],[14,4,4],[15,4,3],[17,4,3],[20,4,1],[21,4,0],[7,5,3],
  [11,5,4],[12,5,4],[13,5,4],[14,5,4],[15,5,3],[12,6,4],[13,6,4],[16,6,2],[18,6,1],[13,7,3],[15,7,3],[18,7,2],[19,7,1],
  [12,8,4],[13,8,4],[14,8,2],[12,9,3],[13,9,3],[14,9,2],[15,9,2],[12,10,3],[13,10,2],[14,10,2],[12,11,2],[12,13,2],[13,13,1],
];

/// The heart: off the column's right edge on wide screens, where it bleeds
/// toward the page edge and the cards sit over what would fall behind them.
function PixelField({ viewBox, className }: { viewBox: string; className: string }) {
  return (
    <svg aria-hidden viewBox={viewBox} preserveAspectRatio="xMidYMid meet" className={className}>
      {PIXELS.map(([x, y, s]) => (
        <rect key={`${x}-${y}`} x={x * 20} y={y * 20} width="20" height="20" fill={SHADES[s]} />
      ))}
    </svg>
  );
}
