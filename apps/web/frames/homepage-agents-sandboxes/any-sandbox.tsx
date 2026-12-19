import type { ReactNode } from "react";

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


type Sandbox = { name: string; mark: ReactNode; plugin?: boolean };
const SANDBOXES: Sandbox[] = [
  { name: "Boat", mark: <Logo name="boat" className="size-10" /> },
  { name: "E2B", mark: <Logo name="e2b" className="size-10" /> },
  { name: "Instabox", mark: <Logo name="instabox" className="size-10" /> },
  { name: "Agent37", mark: <Logo name="agent37" className="size-10" /> },
  { name: "Cubicle", mark: <CubicleMark className="size-10" />, plugin: true },
];

export const frame = { id: "LKzhC", title: "Any sandbox · Power strip", width: 1440 };

const STRIP = "flex items-end gap-3.5 rounded-[32px] bg-[#151515] p-3.5 shadow-[inset_0_1px_0_#FFFFFF14,0_30px_60px_-30px_#000] light:bg-[#EDEDF0] light:shadow-[inset_0_1px_0_#FFFFFF,0_20px_40px_-24px_#0000004D]";
const SOCKET = "relative size-[112px] shrink-0 rounded-[22px] bg-[#070707] shadow-[inset_0_2px_6px_#000] light:bg-[#D9D9DE] light:shadow-[inset_0_2px_5px_#0000002E]";
const PLUG = "absolute inset-1.5 flex items-center justify-center rounded-[18px] bg-[#262626] shadow-[inset_0_1px_0_#FFFFFF1A,0_2px_4px_#00000080] light:bg-white light:shadow-[0_1px_3px_#00000033]";
const CAPTION = "w-[112px] text-center font-mono text-[11px] tracking-[0.04em] text-[#7C7C7C]";

/// Power strip: one object, read at a glance. The built-in sandboxes sit
/// plugged in, Cubicle is being pushed in as a plugin, and the last socket is
/// empty for yours. Rounded and physical, where the agents above are a grid.
export default function AnySandbox() {
  return (
    <div data-home className="min-h-screen bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <Section id="sandboxes" className="py-20">
        <Title lead="Run tasks on any sandbox.">Or plug in your own.</Title>
        <div className="mt-28 flex flex-col items-center gap-4">
          <div className={STRIP}>
            {SANDBOXES.map(({ name, mark, plugin }) => (
              <span key={name} title={name} className={SOCKET}>
                <span
                  className={`${PLUG} ${plugin ? "-translate-y-9" : ""}`}
                  style={plugin ? { boxShadow: "0 0 0 2px #1612F8, 0 20px 44px -4px #1612F8B3" } : undefined}
                >
                  {mark}
                </span>
              </span>
            ))}
            <span className={`${SOCKET} flex items-center justify-center gap-3`}>
              <span className="h-6 w-2 rounded-full bg-[#2A2A2A] light:bg-[#BDBDC4]" />
              <span className="h-6 w-2 rounded-full bg-[#2A2A2A] light:bg-[#BDBDC4]" />
            </span>
          </div>
          <div className="flex gap-3.5 px-3.5">
            {SANDBOXES.map(({ name, plugin }) => (
              <span key={name} className={`${CAPTION} ${plugin ? "!text-white light:!text-[#0A0A0A]" : ""}`}>
                {name}
              </span>
            ))}
            <span className={CAPTION}>Yours</span>
          </div>
        </div>
      </Section>
    </div>
  );
}
