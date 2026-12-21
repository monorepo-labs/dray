import { useEffect, useRef, useState, type CSSProperties, type ReactNode, type RefObject } from "react";
import { Plus } from "lucide-react";
import { AntigravityGlyph } from "@/components/AntigravityGlyph";
import { ClaudeGlyph } from "@/components/ClaudeGlyph";
import { FxGlyph } from "@/components/FxGlyph";
import { GrokGlyph } from "@/components/GrokGlyph";
import { OpenAIGlyph } from "@/components/OpenAIGlyph";
import { OpenCodeGlyph } from "@/components/OpenCodeGlyph";
import { PiGlyph } from "@/components/PiGlyph";
import { Section, Title } from "@/components/home/Section";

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


// The homepage's card classes, copied from home/Section.
const CARD = "bg-[#FFFFFF1A] light:bg-[#EFEFF1]";
const CARD_TEXT = "text-[17px] leading-6 tracking-[-0.01em] text-white light:text-[#0A0A0A]";
const GRID = "mt-12 grid gap-[2px] lg:mt-20";


const AGENTS: [string, ReactNode][] = [
  ["Claude Code", <ClaudeGlyph key="claude" className="size-10" />],
  ["Codex", <OpenAIGlyph key="codex" className="size-10 opacity-80" />],
  ["pi", <PiGlyph key="pi" className="size-10" />],
  ["omp", <OmpMark key="omp" className="h-9 w-10" />],
  ["OpenCode", <OpenCodeGlyph key="opencode" className="size-10 opacity-80" />],
  ["Grok", <GrokGlyph key="grok" className="size-10 opacity-80" />],
  ["fx", <FxGlyph key="fx" className="size-10 opacity-80" />],
  ["Antigravity", <AntigravityGlyph key="antigravity" className="size-10" />],
];

// Every agent in the ACP registry that isn't one of the eight above (or a
// legacy id of one), by its registry id. Their marks are the registry's own
// single-colour SVGs, drawn as a mask over the text colour the way the app's
// Add agent menu draws them.
const ACP = [
  "amp-acp", "auggie", "autohand", "bob", "cline", "codebuddy-code", "cortex-code", "corust-agent", "crow-cli", "cursor",
  "deepagents", "devin", "dimcode", "dirac", "factory-droid", "fast-agent", "gemini", "github-copilot-cli", "gitlab-duo",
  "glm-acp-agent", "goose", "harn", "junie", "kilo", "kimchi", "kimi-code", "kiro", "minimax-code", "minion-code",
  "mistral-vibe", "muse-code", "nova", "poolside", "qoder", "qwen-code", "sigit", "stakpak", "vtcode",
];
// The homepage's own copies: the registry CDN sends no CORS header, which a
// cross-origin mask image needs in Firefox.
const REGISTRY = "/acp";

function AcpMark({ id }: { id: string }) {
  const mask = `url("${REGISTRY}/${id}.svg") center / contain no-repeat`;
  return <span title={id} className="block size-7 bg-current" style={{ mask, WebkitMask: mask }} />;
}

// [column, row, shade] on a 20px grid: home/Subscriptions' pixel heart, as drawn there.
const SHADES = ["#08066B", "#0B09A0", "#110ED0", "#1612F8", "#3B38FF"];
const PIXELS = [
  [6,0,1],[7,0,2],[8,0,2],[11,0,3],[17,0,1],[4,1,1],[5,1,1],[7,1,2],[9,1,2],[11,1,2],[15,1,1],[16,1,2],[18,1,1],[19,1,0],
  [8,2,2],[12,2,3],[14,2,3],[15,2,3],[16,2,2],[17,2,2],[20,2,1],[6,3,2],[7,3,3],[8,3,2],[9,3,4],[10,3,3],[11,3,3],[13,3,3],
  [15,3,2],[4,4,2],[5,4,2],[6,4,3],[9,4,4],[10,4,4],[11,4,3],[13,4,4],[14,4,4],[15,4,3],[17,4,3],[20,4,1],[21,4,0],[7,5,3],
  [11,5,4],[12,5,4],[13,5,4],[14,5,4],[15,5,3],[12,6,4],[13,6,4],[16,6,2],[18,6,1],[13,7,3],[15,7,3],[18,7,2],[19,7,1],
  [12,8,4],[13,8,4],[14,8,2],[12,9,3],[13,9,3],[14,9,2],[15,9,2],[12,10,3],[13,10,2],[14,10,2],[12,11,2],[12,13,2],[13,13,1],
];


const LABEL_TEXT = "Any ACP agent, even your own";

function Heart() {
  return (
    <svg aria-hidden viewBox="0 0 480 300" className="pointer-events-none absolute top-0 left-[720px] h-[300px] w-[480px]">
      {SHADES.map((fill, s) => (
        <path
          key={fill}
          fill={fill}
          d={PIXELS.filter((p) => p[2] === s)
            .map(([x, y]) => `M${x * 20} ${y * 20}h20v20h-20z`)
            .join("")}
        />
      ))}
    </svg>
  );
}

/// Plays once: off until the section is a third on screen, then on for good.
/// Reduced motion lands on the final state with no transition.
function useOnceInView() {
  const ref = useRef<HTMLDivElement>(null);
  const [on, setOn] = useState(false);
  const [still, setStill] = useState(false);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
      setStill(true);
      setOn(true);
      return;
    }
    const io = new IntersectionObserver(
      ([entry]) => {
        if (!entry.isIntersecting) return;
        setOn(true);
        io.disconnect();
      },
      { threshold: 0.35 },
    );
    io.observe(el);
    return () => io.disconnect();
  }, []);
  return { ref, on, still };
}

// The wave: 1.5s left to right, each mark taking 0.5s to light, so its
// start is spread over the first second by how far right it sits.
const LIGHT_MS = 500;
const SPREAD_MS = 1000;
function lightUp(on: boolean, still: boolean, x: number, off: CSSProperties, lit: CSSProperties): CSSProperties {
  return {
    ...(on ? lit : off),
    transition: still ? "none" : `filter ${LIGHT_MS}ms ease-out, opacity ${LIGHT_MS}ms ease-out`,
    transitionDelay: still ? "0ms" : `${Math.round(x * SPREAD_MS)}ms`,
  };
}
const GLYPH_OFF: CSSProperties = { filter: "grayscale(1)", opacity: 0.35 };
const GLYPH_ON: CSSProperties = { filter: "grayscale(0)", opacity: 1 };
const MARK_OFF: CSSProperties = { opacity: 0.22 };
const MARK_ON: CSSProperties = { opacity: 1 };

function Builtins({ on, still }: { on: boolean; still: boolean }) {
  return AGENTS.map(([name, glyph], i) => (
    <div key={name} className={`flex h-[180px] flex-col justify-between p-6 ${CARD}`}>
      <span className="w-fit" style={lightUp(on, still, (i % 4) / 3, GLYPH_OFF, GLYPH_ON)}>
        {glyph}
      </span>
      <span className={CARD_TEXT}>{name}</span>
    </div>
  ));
}

export const frame = { id: "7uPdv", title: "Agents · ACP wall · lights up", width: 1440, of: "frame:homepage-agents-sandboxes/agent-subscriptions" };

const FADE = "linear-gradient(90deg, transparent 0, #000 18%, #000 82%, transparent 100%)";

/// CZPnv, animated once on entering view: every agent's mark starts grey and
/// lights to full colour in a wave from left to right, built-in tiles and
/// the ACP wall together.
export default function AcpWallLit() {
  const { ref, on, still } = useOnceInView();
  const rows = [ACP.slice(0, 13), ACP.slice(13, 26), ACP.slice(26)];
  return (
    <div data-home className="min-h-screen bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <Section id="subscriptions" className="py-20">
        <Heart />
        <Title lead="Bring your own agent subscription." />
        <div ref={ref} className={`relative grid-cols-4 ${GRID}`}>
          <Builtins on={on} still={still} />
          <div className={`col-span-4 flex h-[300px] flex-col justify-between overflow-hidden py-6 ${CARD}`}>
            <div className="flex flex-col gap-6 text-[#CFCFCF] light:text-[#52525B]" style={{ maskImage: FADE, WebkitMaskImage: FADE }}>
              {rows.map((row, i) => (
                <div key={i} className="flex justify-center gap-14" style={{ marginLeft: i === 1 ? 92 : 0 }}>
                  {row.map((id, j) => (
                    <span
                      key={id}
                      className="block size-10 shrink-0 bg-current"
                      style={{
                        mask: `url("${REGISTRY}/${id}.svg") center / contain no-repeat`,
                        WebkitMask: `url("${REGISTRY}/${id}.svg") center / contain no-repeat`,
                        ...lightUp(on, still, j / (row.length - 1), MARK_OFF, MARK_ON),
                      }}
                    />
                  ))}
                </div>
              ))}
            </div>
            <span className={`px-6 ${CARD_TEXT}`}>{LABEL_TEXT}</span>
          </div>
        </div>
      </Section>
    </div>
  );
}
