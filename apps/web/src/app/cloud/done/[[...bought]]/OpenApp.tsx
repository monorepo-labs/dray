"use client";

import { useEffect, useState } from "react";

import { OPEN_APP } from "@/lib/links";

/// How long the page shows before handing over to the app, so the thanks is
/// seen first, and how long "Opening the app…" stays after.
const HANDOFF_MS = 800;
const SAYS_OPENING_MS = 4000;

/// Open Dray, and the app opened once on its own: the checkout started there,
/// so the buyer is sent back without a click. The button stays for a browser
/// that asks first or a link that went nowhere.
export function OpenApp() {
  const [opening, setOpening] = useState(true);

  useEffect(() => {
    const open = setTimeout(() => {
      window.location.href = OPEN_APP;
    }, HANDOFF_MS);
    const settle = setTimeout(() => setOpening(false), HANDOFF_MS + SAYS_OPENING_MS);
    return () => {
      clearTimeout(open);
      clearTimeout(settle);
    };
  }, []);

  return (
    <div className="flex flex-wrap items-center gap-6">
      <a
        href={OPEN_APP}
        className="inline-flex h-12 items-center rounded-[6px] bg-white px-5 text-[16px] leading-6 font-medium text-[#0B0B0F] shadow-[inset_0_-1px_0_#4D4C4C,0_1px_2px_#00000040,0_10px_28px_-10px_#00000099] transition-opacity hover:opacity-90 light:bg-[#0A0A0A] light:text-white light:shadow-[inset_0_-1px_0_#000,0_1px_2px_#00000040]"
      >
        Open Dray
      </a>
      <p
        aria-live="polite"
        className={`text-[14px] leading-5 font-medium text-white/70 transition-opacity duration-500 light:text-[#0A0A0A] ${opening ? "" : "opacity-0"}`}
      >
        Opening the app…
      </p>
    </div>
  );
}
