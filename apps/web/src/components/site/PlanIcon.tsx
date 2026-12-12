"use client";

import { useId } from "react";

import type { PlanId } from "@/lib/plans";

// Paper's filled plan marks: a laptop for your own machines, a cloud for
// Starter, two for Pro, the back one cut clear of the front.
const CLOUD = "M7 19a5 5 0 0 1-.6-9.96A6.5 6.5 0 0 1 19 9.5a4.75 4.75 0 0 1-.5 9.5z";
const FRONT = "translate(-1.02 6.56) scale(0.76)";

/// A plan's mark, filled. 24px unless told otherwise.
export function PlanIcon({ plan, size = 24, className = "" }: { plan: PlanId; size?: number; className?: string }) {
  // Masks need ids unique to the page; the same plan is drawn several times on one.
  const cut = `plan-cut-${useId()}`;
  return (
    <svg aria-hidden width={size} height={size} viewBox="0 0 24 24" fill="currentColor" className={`shrink-0 ${className}`}>
      {plan === "free" && (
        <>
          <rect x="4" y="4" width="16" height="11" rx="2" />
          <path d="M1.5 18h21l-1 2h-19z" />
        </>
      )}
      {plan === "starter" && <path d={CLOUD} />}
      {plan === "pro" && (
        <>
          <mask id={cut} maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="24">
            <rect width="24" height="24" fill="white" />
            <path transform={FRONT} d={CLOUD} fill="black" stroke="black" strokeWidth="3.6" strokeLinejoin="round" />
          </mask>
          <path transform="translate(7.225 0.9) scale(0.7)" d={CLOUD} mask={`url(#${cut})`} />
          <path transform={FRONT} d={CLOUD} />
        </>
      )}
    </svg>
  );
}
