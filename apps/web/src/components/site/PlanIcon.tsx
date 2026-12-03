"use client";

import { useId } from "react";

import type { PlanId } from "@/lib/plans";

// Set B, "Cloud", from Paper's plan icons, filled: a laptop for your own
// machines, then more weather as the plan grows. Each shape is filled and
// stroked at 2, so a filled mark is the size its outline was.
const CLOUD = "a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z";
const SHAPE = { fill: "currentColor", stroke: "currentColor", strokeWidth: 2, strokeLinejoin: "round", strokeLinecap: "round" } as const;

/// A plan's mark, filled. 24px unless told otherwise.
export function PlanIcon({ plan, size = 24, className = "" }: { plan: PlanId; size?: number; className?: string }) {
  // Masks need ids unique to the page; the same plan is drawn several times on one.
  const cut = `plan-cut-${useId()}`;
  return (
    <svg aria-hidden width={size} height={size} viewBox="0 0 24 24" className={`shrink-0 ${className}`}>
      {plan === "free" && (
        <>
          <rect x="4" y="5" width="16" height="9" rx="1.5" {...SHAPE} />
          <path d="M2.9 18.2 4 17h16l1.1 1.2a1 1 0 0 1-.74 1.8H3.64a1 1 0 0 1-.74-1.8Z" {...SHAPE} />
        </>
      )}
      {plan === "starter" && <path d={`M17.5 19H9${CLOUD}`} {...SHAPE} />}
      {plan === "plus" && (
        <>
          {/* A plus cut out of the cloud's middle. */}
          <mask id={cut} maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="24">
            <rect width="24" height="24" fill="white" />
            <path d="M12 10.5v5M9.5 13h5" stroke="black" strokeWidth="2" strokeLinecap="round" />
          </mask>
          <path d={`M17.5 19H9${CLOUD}`} mask={`url(#${cut})`} {...SHAPE} />
        </>
      )}
      {plan === "pro" && (
        <>
          {/* The bolt is cut out of the cloud with a clear edge round it, so it
              reads on any fill behind the icon. */}
          <mask id={cut} maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="24">
            <rect width="24" height="24" fill="white" />
            <path d="m13 12-3 5h4l-3 5" fill="none" stroke="black" strokeWidth="6" strokeLinecap="round" strokeLinejoin="round" />
          </mask>
          <path d={`M17.5 17H9${CLOUD}`} mask={`url(#${cut})`} {...SHAPE} />
          <path d="m13 12-3 5h4l-3 5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
        </>
      )}
      {plan === "max" && (
        <>
          <mask id={cut} maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="24">
            <rect width="24" height="24" fill="white" />
            <path d={`M17.5 21H9${CLOUD}`} fill="black" stroke="black" strokeWidth="6" strokeLinejoin="round" />
          </mask>
          <path d="M22 10a3 3 0 0 0-3-3h-2.21a5.5 5.5 0 0 0-10.7.5" mask={`url(#${cut})`} {...SHAPE} />
          <path d={`M17.5 21H9${CLOUD}`} {...SHAPE} />
        </>
      )}
    </svg>
  );
}
