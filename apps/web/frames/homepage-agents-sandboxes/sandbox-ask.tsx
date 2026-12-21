import type { ReactNode } from "react";

import { Check, Laptop, Plus, Sparkles, Store } from "lucide-react";
import { Section, Title } from "@/components/home/Section";

// The homepage's label type, copied from home/Section.
const LABEL = "font-mono text-[11px] leading-[14px] tracking-[0.06em] uppercase";

/// Agent37's mark is black and white, so it has a light twin.
function Logo({ name, className }: { name: string; className?: string }) {
  if (name === "agent37")
    return (
      <>
        <img alt="" src="/everywhere/logo-agent37.svg" className={`shrink-0 light:hidden ${className}`} />
        <img alt="" src="/everywhere/logo-agent37-light.svg" className={`hidden shrink-0 light:block ${className}`} />
      </>
    );
  return <img alt="" src={`/everywhere/logo-${name}.svg`} className={`shrink-0 ${className}`} />;
}

// Cubicle's icon from its plugin repo (the marketplace listing's `icon`), drawn inline.
const CUBICLE_QUARTER = "M24 20H118a4 4 0 0 1 4 4V122a4 4 0 0 1-4 4H25a3 3 0 0 1-3-3V118a3 3 0 0 1 3-3H78V75A16 16 0 0 0 62 59H24a4 4 0 0 1-4-4V24a4 4 0 0 1 4-4Z";
function CubicleMark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 256 256" fill="#b05930" className={`shrink-0 ${className}`}>
      <path d={CUBICLE_QUARTER} />
      <path d={CUBICLE_QUARTER} transform="matrix(-1 0 0 1 256 0)" />
      <path d={CUBICLE_QUARTER} transform="matrix(1 0 0 -1 0 256)" />
      <path d={CUBICLE_QUARTER} transform="matrix(-1 0 0 -1 256 256)" />
    </svg>
  );
}


const SANDBOXES: [string, (c: string) => ReactNode][] = [
  ["Boat", (c) => <Logo name="boat" className={c} />],
  ["E2B", (c) => <Logo name="e2b" className={c} />],
  ["Instabox", (c) => <Logo name="instabox" className={c} />],
  ["Agent37", (c) => <Logo name="agent37" className={c} />],
  ["Cubicle", (c) => <CubicleMark className={c} />],
];

function Page({ children }: { children: ReactNode }) {
  return (
    <div data-home className="min-h-screen bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <Section id="sandboxes" className="py-20">
        <Title lead="Run tasks on any sandbox.">Install one, or ask Dray to build it.</Title>
        {children}
      </Section>
    </div>
  );
}

/// The reader's own message, as the Bots section draws it.
function Sent({ children, className = "" }: { children: ReactNode; className?: string }) {
  return <p className={`rounded-[18px] bg-[#1612F8] px-4 py-2.5 text-[17px] leading-6 text-white ${className}`}>{children}</p>;
}

export const frame = { id: "WhLN7", title: "Any sandbox · Ask Dray", width: 1440 };

/// Ask Dray: the marketplace's sandboxes as one quiet row of marks, then the
/// one that isn't there yet, asked for in a message and answered with a
/// running sandbox. Reads as: these, or anything.
export default function SandboxAsk() {
  return (
    <Page>
      <div className="mx-auto mt-20 flex w-[640px] flex-col gap-10">
        <div className="flex items-center justify-between">
          {SANDBOXES.map(([name, mark]) => (
            <span key={name} className="flex items-center gap-2.5 text-[15px] text-[#9A9A9A] light:text-[#52525B]">
              {mark("size-7")}
              {name}
            </span>
          ))}
        </div>
        <div className="flex flex-col gap-4 rounded-[28px] bg-[#111] p-8 light:bg-[#F4F4F6]">
          <Sent className="self-end">Run this on Daytona</Sent>
          <p className="max-w-[440px] text-[17px] leading-6 text-[#CFCFCF] light:text-[#3F3F46]">Daytona wasn't installed, so I built its sandbox plugin. Your task is running there.</p>
          <span className="flex w-fit items-center gap-3 rounded-[14px] bg-[#1C1C1C] px-4 py-3 text-[15px] light:bg-white">
            <span className="flex size-7 items-center justify-center rounded-[8px] bg-[#2A2A2A] font-mono text-[13px] light:bg-[#EFEFF1]">D</span>
            Daytona
            <span className="ml-4 flex items-center gap-1.5 text-[13px] text-[#4ADE80]">
              <span className="size-1.5 rounded-full bg-[#4ADE80]" /> Running
            </span>
          </span>
        </div>
      </div>
    </Page>
  );
}
