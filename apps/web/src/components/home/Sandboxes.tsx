import type { ReactNode } from "react";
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

/// Where tasks run: the four built-in sandboxes, the marketplace under them,
/// and beside them a chat where Dray builds the plugin for one it lacks.
export function Sandboxes() {
  return (
    <Section id="sandboxes" className="py-20">
      <Title lead="Run tasks on any sandbox.">Built in, from the marketplace or build one yourself.</Title>
      <div className={`lg:grid-cols-2 ${GRID}`}>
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
        <div className={`flex min-h-[380px] flex-col ${CARD}`}>
          <div className="mx-auto flex w-full max-w-[500px] flex-1 flex-col justify-center gap-4 px-6 py-10 lg:py-0">
            <div className="flex justify-end">
              <p className={SENT}>Run this on Daytona</p>
            </div>
            <p className={`w-fit ${BOT_BUBBLE}`}>Daytona wasn't installed, so I built a plugin for it.</p>
            <div className="mt-2 flex items-center gap-3 rounded-[12px] bg-[#2E2E2E] px-3.5 py-3 text-[15px] leading-5 light:bg-white">
              <BotFace still seed={TASK} className="block size-5 shrink-0" />
              <span className="flex-1 text-[#EDEDED] light:text-[#18181B]">{TASK}</span>
              <span className="flex shrink-0 items-center gap-1.5 text-[14px] text-[#7C7C7C] light:text-[#71717A]">
                <span className="max-sm:hidden">Running on</span>
                <DaytonaMark className="size-4 text-[#EDEDED] light:text-[#18181B]" />
                <span className="text-[#EDEDED] light:text-[#18181B]">Daytona</span>
              </span>
            </div>
          </div>
          <h3 className={`px-6 pb-6 ${CARD_TEXT}`}>Ask Dray to build missing sandbox plugin.</h3>
        </div>
      </div>
    </Section>
  );
}
