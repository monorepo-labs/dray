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

export const frame = { id: "3cz6v", title: "Any sandbox · Run on menu", width: 1440 };

const MENU = "w-[320px] rounded-[18px] bg-[#161616] p-2 shadow-[0_30px_80px_-20px_#000,inset_0_1px_0_#FFFFFF14] light:bg-white light:shadow-[0_24px_60px_-16px_#00000040,0_0_0_1px_#0000000F]";
const ROW = "flex h-11 items-center gap-3 rounded-[10px] px-3 text-[15px]";
const HEAD = "px-3 pt-3 pb-1.5 font-mono text-[11px] tracking-[0.06em] uppercase text-[#7C7C7C]";

/// Run on menu: the composer's machine picker, opened large. Your Mac and
/// every installed sandbox, then the two ways to get another: the
/// marketplace, or asking Dray to build one.
export default function SandboxPicker() {
  return (
    <Page>
      <div className="mx-auto mt-16 flex w-[620px] flex-col items-end">
        <div className={MENU}>
          <p className={HEAD}>Run on</p>
          <div className={ROW}>
            <Laptop className="size-5 text-[#9A9A9A]" strokeWidth={1.5} />
            <span className="flex-1">This Mac</span>
          </div>
          {SANDBOXES.map(([name, mark], i) => (
            <div key={name} className={`${ROW} ${i === 1 ? "bg-[#FFFFFF12] light:bg-[#F2F2F4]" : ""}`}>
              {mark("size-5")}
              <span className="flex-1">{name}</span>
              {i === 1 && <Check className="size-4 text-[#9A9A9A]" />}
            </div>
          ))}
          <div className="mx-3 my-1.5 border-t border-[#FFFFFF14] light:border-[#0000000F]" />
          <div className={`${ROW} text-[#CFCFCF] light:text-[#3F3F46]`}>
            <Store className="size-5" strokeWidth={1.5} />
            Install from the marketplace
          </div>
          <div className={`${ROW} text-[#CFCFCF] light:text-[#3F3F46]`}>
            <Sparkles className="size-5" strokeWidth={1.5} />
            Ask Dray to build one
          </div>
        </div>
        <div className="mt-3 w-full rounded-[22px] bg-[#161616] p-4 light:bg-[#F4F4F6]">
          <p className="h-16 text-[17px] text-[#7C7C7C]">Run the full test suite</p>
          <div className="flex items-center gap-2">
            <span className="ml-auto flex h-9 items-center gap-2 rounded-full bg-[#FFFFFF14] px-3 text-[14px] light:bg-white">
              <Logo name="e2b" className="size-4" />
              E2B
            </span>
            <span className="size-9 rounded-full bg-[#1612F8]" />
          </div>
        </div>
      </div>
    </Page>
  );
}
