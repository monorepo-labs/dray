import type { ComponentType } from "react";

import BotFace from "@/components/BotFace";
import type { BotAvatar } from "@/types/events";

const BOTS: [string, BotAvatar, boolean][] = [
  ["Developer", { shape: "round", hue: 250, colour: "blue" }, true],
  ["Designer", { shape: "cloud", hue: 340, colour: "pink" }, false],
  ["CTO", { shape: "brain", hue: 50, colour: "orange" }, false],
];

/// The bot faces highlight's picture: three faces straight on white,
/// Developer working. Laid out in container units from a 552px card (24px is
/// 4.35cqw), so it is one picture at a card's width and at the 2560×1440
/// capture. Live it breathes, blinks and follows the pointer; `still` is the
/// website's image, captured from this.
export default function BotFacesArt({ still = false, label }: { still?: boolean; label?: string }) {
  return (
    <div role={label ? "img" : undefined} aria-label={label} className="@container aspect-video w-full bg-white">
      {/* 24px at the sides as every picture has. Three faces as wide as fits
          stand short of the height, so the row sits midway between the
          card's title and its foot: the card's own 24px above the picture
          counts toward the top. */}
      <div className="flex justify-between px-[4.35cqw] pt-[11.45cqw]">
        {BOTS.map(([name, avatar, working]) => (
          <BotFace
            key={name}
            seed={name}
            avatar={avatar}
            state={working ? "working" : still ? "idle" : "alive"}
            motion={still && !working ? undefined : "full"}
            className="size-[29cqw]"
          />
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
  // A cache-busting query or a hash would otherwise hide the extension.
  const name = url.split(/[?#]/)[0].split("/").pop()?.replace(/(-white)?\.\w+$/, "");
  return (name && LIVE[name]) || null;
}
