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

export const frame = { id: "dErss", title: "Any sandbox · Shelf", width: 1440 };

const ICON = "flex size-[104px] items-center justify-center rounded-[26px] bg-[#1A1A1A] shadow-[inset_0_1px_0_#FFFFFF14] light:bg-[#F2F2F4] light:shadow-none";
const PILL = "flex h-8 items-center justify-center gap-1.5 rounded-full px-4 text-[13px] font-medium";

/// Shelf: a store's row of sandboxes, each with its Install button, and at the
/// end of the shelf a message asking Dray for one that isn't there. Both
/// halves of the point in one line: install it, or have it built.
export default function SandboxShelf() {
  return (
    <Page>
      <div className="mt-24 flex items-start justify-center gap-10">
        {SANDBOXES.map(([name, mark], i) => (
          <div key={name} className="flex flex-col items-center gap-3">
            <span className={ICON}>{mark("size-12")}</span>
            <span className="text-[15px]">{name}</span>
            {i === 0 ? (
              <span className={`${PILL} text-[#7C7C7C]`}>
                <Check className="size-3.5" /> Installed
              </span>
            ) : (
              <span className={`${PILL} bg-[#FFFFFF1A] text-white light:bg-[#EFEFF1] light:text-[#0A0A0A]`}>Install</span>
            )}
          </div>
        ))}
        <div className="ml-4 flex h-[104px] items-center border-l border-[#262626] pl-12 light:border-[#E4E4E7]">
          <Sent className="whitespace-nowrap">Build me a sandbox on Daytona</Sent>
        </div>
      </div>
    </Page>
  );
}
