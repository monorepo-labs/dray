"use client";

import Link from "next/link";
import { posthog } from "@/lib/posthog";

const CARD = "bg-[#FFFFFF1A] light:bg-[#EFEFF1]";
const QUESTION = "text-[17px] leading-6 tracking-[-0.01em] text-white light:text-[#0A0A0A]";

/// A comparison page's questions as native disclosures, drawn as Paper has
/// them: the first open, an open one keeping the closed card's fill.
export function Faq({ items, page }: { items: { q: string; a: string }[]; page: string }) {
  return (
    <div className="flex min-w-0 flex-col gap-[2px] lg:w-[576px] lg:shrink-0">
      {items.map(({ q, a }, i) => (
        <details
          key={q}
          name="faq"
          open={i === 0}
          className={`group px-4 py-5 open:pb-6 lg:px-6 not-open:hover:bg-[#FFFFFF24] light:not-open:hover:bg-[#E7E7E9] [interpolate-size:allow-keywords] details-content:h-0 details-content:overflow-clip open:details-content:h-auto motion-safe:details-content:transition-[height,content-visibility] motion-safe:details-content:transition-discrete motion-safe:details-content:duration-300 motion-safe:details-content:ease-out ${CARD}`}
        >
          <summary
            onClick={(e) => posthog.capture("faq_toggle", { question: q, page, open: !e.currentTarget.parentElement?.hasAttribute("open") })}
            className="flex cursor-pointer list-none items-center justify-between gap-6 [&::-webkit-details-marker]:hidden"
          >
            <span className={QUESTION}>{q}</span>
            {/* A plus whose upright bar lies flat when open, leaving a minus. */}
            <span aria-hidden className="relative size-3.5 shrink-0 text-white/60 light:text-black/50">
              <span className="absolute inset-x-[2px] top-1/2 h-[1.3px] -translate-y-1/2 rounded-full bg-current" />
              <span className="absolute inset-x-[2px] top-1/2 h-[1.3px] -translate-y-1/2 rotate-90 rounded-full bg-current group-open:rotate-0 motion-safe:transition-transform motion-safe:duration-300" />
            </span>
          </summary>
          <p className="pt-4 text-[15px] leading-[22px] text-pretty text-white/60 lg:pt-3 lg:pr-[38px] light:text-black/60">{a}</p>
        </details>
      ))}
      <Link
        href="/faq"
        className={`flex items-center justify-between gap-6 bg-[#FFFFFF0D] px-4 py-5 transition-colors hover:bg-[#FFFFFF1A] lg:px-6 light:bg-[#FAFAFA] light:hover:bg-[#F4F4F5] ${QUESTION}`}
      >
        Got more questions?
        <svg viewBox="0 0 14 14" aria-hidden className="size-3.5 shrink-0">
          <path d="M2 7h10M8 3l4 4-4 4" fill="none" strokeWidth="1.3" strokeLinecap="round" strokeLinejoin="round" className="stroke-white/60 light:stroke-black/50" />
        </svg>
      </Link>
    </div>
  );
}
