"use client";

import { useEffect, useRef, useState, type CSSProperties } from "react";
import { BotFace } from "@/components/app/Bot";
import { CARD, CARD_TEXT, GRID, Section, Title } from "@/components/home/Section";

/// Agent37's mark is black and white, so it has a light twin.
function Logo({ name, className }: { name: string; className: string }) {
  if (name === "agent37")
    return (
      <>
        <img alt="" src="/everywhere/logo-agent37.svg" className={`shrink-0 light:hidden ${className}`} />
        <img alt="" src="/everywhere/logo-agent37-light.svg" className={`hidden shrink-0 light:block ${className}`} />
      </>
    );
  return <img alt="" src={`/everywhere/logo-${name}.svg`} className={`shrink-0 ${className}`} />;
}

const BUILT_IN: [string, string][] = [
  ["Boat", "boat"],
  ["E2B", "e2b"],
  ["Instabox", "instabox"],
  ["Agent37", "agent37"],
];

// Cubicle's icon from its plugin repo (the marketplace listing's `icon`), one quarter mirrored three ways.
const CUBICLE_QUARTER = "M24 20H118a4 4 0 0 1 4 4V122a4 4 0 0 1-4 4H25a3 3 0 0 1-3-3V118a3 3 0 0 1 3-3H78V75A16 16 0 0 0 62 59H24a4 4 0 0 1-4-4V24a4 4 0 0 1 4-4Z";
function CubicleMark({ className }: { className: string }) {
  return (
    <svg aria-hidden viewBox="0 0 256 256" fill="#b05930" className={`shrink-0 ${className}`}>
      <path d={CUBICLE_QUARTER} />
      <path d={CUBICLE_QUARTER} transform="matrix(-1 0 0 1 256 0)" />
      <path d={CUBICLE_QUARTER} transform="matrix(1 0 0 -1 0 256)" />
      <path d={CUBICLE_QUARTER} transform="matrix(-1 0 0 -1 256 256)" />
    </svg>
  );
}

// Daytona's mark, cut from the logotype in daytonaio/daytona's assets and drawn
// as a mask, so it takes the text colour the way Daytona shows it.
const DAYTONA = `url("/everywhere/mask-daytona.png") center / contain no-repeat`;
function DaytonaMark({ className }: { className: string }) {
  return <span aria-hidden className={`block shrink-0 bg-current ${className}`} style={{ mask: DAYTONA, WebkitMask: DAYTONA }} />;
}

// The chat's bubbles from home/Bots, set larger.
const SENT = "rounded-[18px] bg-[#1612F8] px-4 py-2.5 text-[17px] leading-6 text-white";
const BOT_BUBBLE = "max-w-[440px] rounded-[18px] bg-[#262626] px-4 py-2.5 text-[17px] leading-6 text-[#EDEDED] light:bg-white light:text-[#27272A]";
const TASK = "Fix the flaky upload test";

// The chat's script, in ms from the section coming into view: the ask, the
// cell glowing once it lands, the reply, then the task running on it.
const AT = { ask: 0, glow: 300, reply: 800, task: 3300 };
// The site's blue (the sent bubble's), lit from the cell's bottom edge and
// faded out by mid-cell over the grid's own fill.
const BLUE = (a: number) => `rgb(22 18 248 / ${a})`;
// Stops follow a smoothstep and add grain, so the fade on a dark cell shows no rings.
const fade = (rgb: string, peak: number) =>
  [0, 12, 25, 38, 50, 62, 75, 88, 100]
    .map((at) => {
      const x = 1 - at / 100;
      return `rgb(${rgb} / ${(peak * x * x * (3 - 2 * x)).toFixed(3)}) ${at}%`;
    })
    .join(", ");
const GLOW = `radial-gradient(ellipse 50% 72% at 50% 100% in oklab, ${fade("22 18 248", 0.8)})`;
const GRAIN = "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='160' height='160'%3E%3Cfilter id='n'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='.9' numOctaves='2' stitchTiles='stitch'/%3E%3C/filter%3E%3Crect width='100%25' height='100%25' filter='url(%23n)'/%3E%3C/svg%3E\")";
const CORE = `radial-gradient(ellipse 50% 100% at 50% 100% in oklab, ${fade("96 92 255", 0.7)})`;
const RIM = [
  `radial-gradient(circle 120px at 0% 100%, rgb(140 138 255 / .45), ${BLUE(0.12)} 50%, transparent 80%)`,
  `radial-gradient(circle 120px at 100% 100%, rgb(140 138 255 / .45), ${BLUE(0.12)} 50%, transparent 80%)`,
  `linear-gradient(to top, rgb(150 148 255 / .6), ${BLUE(0.15)} 2px, transparent 8px)`,
].join(", ");

/// Keeps the element moving through `frames` for as long as `run` holds.
function useLoop(run: boolean, frames: Keyframe[], ms: number, phase = 0) {
  const ref = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!run || !ref.current) return;
    const a = ref.current.animate(frames, { duration: ms, iterations: Infinity, direction: "alternate", easing: "ease-in-out", delay: -phase });
    return () => a.cancel();
  }, [run]);
  return ref;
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

/// Milliseconds since `on` turned true, stepped at each beat of the script.
function useBeats(on: boolean, still: boolean) {
  const [t, setT] = useState(-1);
  useEffect(() => {
    if (!on) return;
    if (still) return setT(Infinity);
    const timers = Object.values(AT).map((ms) => setTimeout(() => setT((now) => Math.max(now, ms)), ms));
    return () => timers.forEach(clearTimeout);
  }, [on, still]);
  return t;
}

function appear(shown: boolean, still: boolean): CSSProperties {
  return {
    opacity: shown ? 1 : 0,
    transform: shown ? "none" : "translateY(8px)",
    transition: still ? "none" : "opacity 300ms ease-out, transform 300ms ease-out",
  };
}

/// Where tasks run: the four built-in sandboxes, the marketplace under them,
/// and beside them a chat that plays once on entering view: the ask, Dray
/// saying it is building a plugin, three blue lights drifting along the cell's
/// bottom while it builds, then the glow settling faint as the task comes in,
/// running on Daytona. It stays on that last state.
export function Sandboxes() {
  const { ref, on, still } = useOnceInView();
  const t = useBeats(on, still);
  const building = t >= AT.glow && t < AT.task;
  const left = useLoop(building, [
    { transform: "translateX(-10%) scale(.8, .7)", opacity: 0.6 },
    { transform: "translateX(35%) scale(1.15, 1.1)", opacity: 1 },
  ], 1700);
  const mid = useLoop(building, [
    { transform: "translateX(20%) scale(1.1, .9)", opacity: 1 },
    { transform: "translateX(-25%) scale(.75, 1.15)", opacity: 0.5 },
  ], 1300, 400);
  const right = useLoop(building, [
    { transform: "translateX(10%) scale(.85, 1.05)", opacity: 0.7 },
    { transform: "translateX(-40%) scale(1.2, .8)", opacity: 1 },
  ], 2100, 900);
  return (
    <Section id="sandboxes" className="py-20">
      <Title lead="Run tasks on any sandbox.">Built in, from the marketplace or build one yourself.</Title>
      <div ref={ref} className={`lg:grid-cols-2 ${GRID}`}>
        <div className="grid grid-cols-2 gap-[2px]">
          {BUILT_IN.map(([name, logo]) => (
            <div key={name} className={`flex h-[176px] flex-col items-center justify-center gap-4 ${CARD}`}>
              <Logo name={logo} className="size-12" />
              <span className={CARD_TEXT}>{name}</span>
            </div>
          ))}
          <div className={`col-span-2 flex h-[148px] flex-col justify-between p-6 ${CARD}`}>
            <div className="flex items-center gap-5">
              <CubicleMark className="size-10" />
              {[0, 1, 2, 3, 4].map((i) => (
                <span key={i} className="size-10 bg-[#FFFFFF14] light:bg-[#0000000D]" style={{ opacity: 1 - i * 0.18 }} />
              ))}
            </div>
            <span className={CARD_TEXT}>Install from the marketplace</span>
          </div>
        </div>
        <div className={`relative flex min-h-[380px] flex-col overflow-hidden ${CARD}`}>
          <div
            aria-hidden
            className="pointer-events-none absolute inset-0"
            style={{ opacity: building ? 1 : t >= AT.task ? 0.3 : 0, transition: still ? "none" : "opacity 700ms ease-out" }}
          >
            <span className="absolute inset-y-0 -inset-x-1/4 opacity-50" style={{ background: GLOW }} />
            <span ref={left} className="absolute bottom-0 left-[-10%] h-[70%] w-[70%] origin-bottom" style={{ background: GLOW }} />
            <span ref={mid} className="absolute bottom-0 left-[20%] h-1/2 w-[60%] origin-bottom" style={{ background: CORE }} />
            <span ref={right} className="absolute bottom-0 right-[-10%] h-[70%] w-[70%] origin-bottom" style={{ background: GLOW }} />
            <span className="absolute inset-0" style={{ background: RIM }} />
            <span className="absolute inset-0 opacity-[.07] mix-blend-overlay" style={{ backgroundImage: GRAIN }} />
          </div>
          <div className="relative mx-auto flex w-full max-w-[500px] flex-1 flex-col justify-center gap-4 px-6 py-10 lg:py-0">
            <div className="flex justify-end" style={appear(t >= AT.ask, still)}>
              <p className={SENT}>Run this on Daytona</p>
            </div>
            <p className={`w-fit ${BOT_BUBBLE}`} style={appear(t >= AT.reply, still)}>
              I'm building a plugin for it.
            </p>
            <div className="mt-2 flex items-center gap-3 rounded-[12px] bg-[#2E2E2E] px-3.5 py-3 text-[15px] leading-5 light:bg-white" style={appear(t >= AT.task, still)}>
              <BotFace still seed={TASK} className="block size-5 shrink-0" />
              <span className="flex-1 text-[#EDEDED] light:text-[#18181B]">{TASK}</span>
              <span className="flex shrink-0 items-center gap-1.5 text-[14px] text-[#7C7C7C] light:text-[#71717A]">
                <span className="max-sm:hidden">Running on</span>
                <DaytonaMark className="size-4 text-[#EDEDED] light:text-[#18181B]" />
                <span className="text-[#EDEDED] light:text-[#18181B]">Daytona</span>
              </span>
            </div>
          </div>
          <h3 className={`relative px-6 pb-6 ${CARD_TEXT}`}>Ask Dray to build missing sandbox plugin.</h3>
        </div>
      </div>
    </Section>
  );
}
