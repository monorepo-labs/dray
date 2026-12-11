import type { ComponentType } from "react";

import BotFace from "@/components/BotFace";
import type { BotAvatar } from "@/types/events";

const BOTS: [string, BotAvatar, boolean][] = [
  ["Developer", { shape: "round", hue: 250, colour: "blue" }, true],
  ["Designer", { shape: "cloud", hue: 340, colour: "pink" }, false],
  ["CTO", { shape: "brain", hue: 50, colour: "orange" }, false],
];

/// The bot faces highlight's picture: three bots on the real faces, straight
/// on white, Developer working. Laid out in container units from a 552px card
/// (24px is 4.35cqw), so it is one picture at a card's width and at the
/// 2560×1440 capture. Live it breathes, blinks and follows the pointer;
/// `still` is the website's image, captured from this.
export default function BotFacesArt({ still = false, label }: { still?: boolean; label?: string }) {
  return (
    <div role={label ? "img" : undefined} aria-label={label} className="@container aspect-video w-full bg-white">
      {/* No top padding: the card's own 24px above the picture is that side's. */}
      <div className="grid h-full grid-cols-3 gap-[1.45cqw] px-[4.35cqw] pb-[4.35cqw]">
        {BOTS.map(([name, avatar, working]) => (
          <div key={name} className="flex min-w-0 flex-col items-center justify-between">
            <BotFace
              seed={name}
              avatar={avatar}
              state={working ? "working" : still ? "idle" : "alive"}
              motion={still && !working ? undefined : "full"}
              className="size-[29cqw]"
            />
            <span className="text-[4.35cqw] leading-[1.33] font-light tracking-[-0.03em] text-[#0A0A0A]">{name}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

/// Highlights the app draws live in place of the still the website shows,
/// keyed by the still's file name, so the feed needs no field of its own:
/// `changelog/bot-faces.png` on the site, `bot-faces-white.png` in a demo.
const LIVE: Record<string, ComponentType<{ label?: string }>> = { "bot-faces": BotFacesArt };

/// The live drawing for a highlight's picture, or null to show the picture.
export function liveArt(url: string): ComponentType<{ label?: string }> | null {
  const name = url.split("/").pop()?.replace(/(-white)?\.\w+$/, "");
  return (name && LIVE[name]) || null;
}
