"use client";

import Link from "next/link";
import { useState, useTransition } from "react";

import { choosePlan } from "@/app/plan/actions";
import { PlanIcon } from "@/components/site/PlanIcon";
import { BODY_LARGE, ERROR, LINK, PRIMARY, SMALL } from "@/components/site/ui";
import { dollars, FREE_SUMMARY, machineLimit, PLANS, type PlanId } from "@/lib/plans";

/// Every plan as a radio row, then Continue with the one picked.
export function PlanPicker({ slug, initial }: { slug: string; initial: PlanId }) {
  const [picked, setPicked] = useState<PlanId>(initial);
  const [error, setError] = useState<string | null>(null);
  const [pending, start] = useTransition();
  const name = PLANS.find((p) => p.id === picked)?.name;

  return (
    <form
      className="flex flex-col gap-6"
      action={() =>
        start(async () => {
          setError(await choosePlan(slug, picked));
        })
      }
    >
      <fieldset className="flex flex-col gap-0.5">
        <legend className="sr-only">Plan</legend>
        {PLANS.map((plan) => {
          const on = plan.id === picked;
          const cell = `w-42 shrink-0 max-md:hidden ${SMALL} ${on ? "text-site-text" : "text-site-muted"}`;
          return (
            <label
              key={plan.id}
              className={`flex h-18 cursor-pointer items-center gap-4 px-6 transition-colors ${on ? "bg-site-raised" : "bg-site-surface hover:bg-site-raised/70"}`}
            >
              <input
                type="radio"
                name="plan"
                value={plan.id}
                checked={on}
                onChange={() => setPicked(plan.id)}
                className="peer sr-only"
              />
              <span
                aria-hidden
                className={`flex size-4.5 shrink-0 items-center justify-center rounded-full peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-site-text ${
                  on ? "bg-site-text" : "shadow-[inset_0_0_0_1.5px_var(--site-label)]"
                }`}
              >
                {on && <span className="size-2 rounded-full bg-site-page" />}
              </span>
              <PlanIcon plan={plan.id} />
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className={BODY_LARGE}>{plan.name}</span>
                <span className={`${SMALL} ${on ? "text-site-text/70" : "text-site-muted"}`}>
                  {plan.price ? `${dollars(plan.price)} a month` : "$0"}
                </span>
              </span>
              {plan.price === 0 ? (
                <span className={`w-134 ${cell}`}>{FREE_SUMMARY}</span>
              ) : (
                <>
                  <span className={cell}>{dollars(plan.cloud)} of Cloud</span>
                  <span className={cell}>Up to {machineLimit(plan)}</span>
                  <span className={cell}>{plan.unlimitedMembers ? "Unlimited members" : ""}</span>
                </>
              )}
            </label>
          );
        })}
      </fieldset>
      <div className="flex flex-wrap items-center justify-end gap-6">
        {error && <p className={`mr-auto ${ERROR}`}>{error}</p>}
        <Link href="/pricing" className={LINK}>
          Compare plans
        </Link>
        <button type="submit" disabled={pending} className={PRIMARY}>
          Continue with {name}
        </button>
      </div>
    </form>
  );
}
