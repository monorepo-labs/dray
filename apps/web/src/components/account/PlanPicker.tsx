"use client";

import { Check, ChevronDown, Plus } from "lucide-react";
import Link from "next/link";
import { useState, useTransition } from "react";

import { choosePlan } from "@/app/plan/actions";
import { CheckList } from "@/components/site/CheckList";
import { Dropdown, MENU_ITEM, MENU_RULE } from "@/components/site/Dropdown";
import { PlanIcon } from "@/components/site/PlanIcon";
import { CARD_TITLE, ERROR, LABEL, LINK, PRIMARY, SECONDARY, SMALL, TITLE } from "@/components/site/ui";
import { CONTACT, dollars, PLANS, type PlanId, planItems } from "@/lib/plans";

import { OrgLine } from "./OrgLine";

type Org = { id: string; slug: string; plan: PlanId };

/// The heading, "Pick a plan for <org>.", where the org is a switcher over
/// every org the reader may pick a plan for.
export function PlanHeading({ org, orgs }: { org: Org; orgs: Org[] }) {
  return (
    <h1 className={`flex flex-wrap items-baseline gap-x-[0.25em] lg:pl-[102px] ${TITLE}`}>
      Pick a plan for
      {orgs.length > 1 ? (
        <Dropdown
          label="Switch organization"
          panelClassName="w-68 text-base leading-normal font-normal tracking-normal"
          className="flex items-center gap-1 underline decoration-current/30 decoration-1 underline-offset-[6px] transition hover:decoration-current"
          trigger={
            <>
              {org.slug}
              <ChevronDown aria-hidden size={24} strokeWidth={1.5} className="mt-1 text-site-muted" />
            </>
          }
        >
          {orgs.map((o) => (
            <Link
              key={o.id}
              href={`/plan?org=${o.slug}`}
              aria-current={o.id === org.id ? "page" : undefined}
              className="flex h-13 shrink-0 items-center gap-2.5 rounded-md px-2.5 transition-colors hover:bg-site-surface aria-[current=page]:bg-site-surface"
            >
              <OrgLine org={o} />
              {o.id === org.id && <Check aria-hidden size={16} className="shrink-0 text-site-text" />}
            </Link>
          ))}
          <div className={MENU_RULE} />
          <Link href="/app/new" className={MENU_ITEM}>
            <Plus aria-hidden size={16} className="text-site-muted" />
            New organization
          </Link>
        </Dropdown>
      ) : (
        <span>{org.slug}.</span>
      )}
    </h1>
  );
}

/// What Continue will do to a paid plan the org already has, said before it
/// does it: an upgrade charges the card at once and a move down or to Free
/// waits for renewal. Null where Dodo's own checkout is the next step, or
/// nothing changes.
function changeOf(current: PlanId, picked: PlanId): string | null {
  const from = PLANS.find((p) => p.id === current)!;
  const to = PLANS.find((p) => p.id === picked)!;
  if (from.price === 0 || from.id === to.id) return null;
  if (to.price === 0) return `Cancel ${from.name} at renewal`;
  if (to.price > from.price) return `Upgrade to ${to.name} now, charged the difference today`;
  return `Move to ${to.name} at renewal`;
}

/// Every plan as a card in a grid, the picked one blue and the org's own
/// marked, then Continue with it. A change to a paid plan asks once more.
export function PlanPicker({ slug, initial, current }: { slug: string; initial: PlanId; current: PlanId }) {
  const [picked, setPicked] = useState<PlanId>(initial);
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [pending, start] = useTransition();
  const name = PLANS.find((p) => p.id === picked)?.name;
  const change = changeOf(current, picked);
  const pick = (id: PlanId) => {
    setPicked(id);
    setConfirming(false);
  };

  return (
    <form
      className="flex flex-col gap-6"
      action={() => {
        if (change && !confirming) return setConfirming(true);
        start(async () => {
          setError(await choosePlan(slug, picked));
        });
      }}
    >
      <fieldset className="grid gap-0.5 sm:grid-cols-3">
        <legend className="sr-only">Plan</legend>
        {PLANS.map((plan) => {
          const on = plan.id === picked;
          return (
            <label
              key={plan.id}
              data-scheme={on ? "dark" : undefined}
              className={`flex cursor-pointer flex-col gap-8 p-6 transition-colors has-focus-visible:outline-2 has-focus-visible:-outline-offset-2 has-focus-visible:outline-site-text ${
                on ? "bg-site-blue text-white" : "bg-site-surface hover:bg-site-raised"
              }`}
            >
              <input
                type="radio"
                name="plan"
                value={plan.id}
                checked={on}
                onChange={() => pick(plan.id)}
                className="sr-only"
              />
              <div className="flex flex-col gap-6">
                <PlanIcon plan={plan.id} />
                <div className="flex flex-col gap-2">
                  <span className="flex items-baseline gap-2">
                    <span className={CARD_TITLE}>{plan.name}</span>
                    {plan.id === current && <span className={LABEL}>Current</span>}
                  </span>
                  <span className="flex items-baseline gap-1.5">
                    <span className={TITLE}>{dollars(plan.price)}</span>
                    {plan.price > 0 && <span className={`${SMALL} ${on ? "text-white/70" : "text-site-muted"}`}>/ month</span>}
                  </span>
                </div>
              </div>
              <CheckList items={planItems(plan)} onBlue={on} />
            </label>
          );
        })}
      </fieldset>
      <div className="flex flex-wrap items-center justify-end gap-6">
        {error && <p className={`mr-auto ${ERROR}`}>{error}</p>}
        <a href={CONTACT.href} className={LINK}>
          {CONTACT.title}
        </a>
        <Link href="/pricing" className={LINK}>
          Compare plans
        </Link>
        {confirming && change ? (
          <>
            <span className={SMALL}>{change}</span>
            <button type="button" onClick={() => setConfirming(false)} className={SECONDARY}>
              Cancel
            </button>
            <button type="submit" disabled={pending} className={PRIMARY}>
              Confirm
            </button>
          </>
        ) : (
          <button type="submit" disabled={pending} className={PRIMARY}>
            {picked === current && current !== "free" ? `Keep ${name}` : `Continue with ${name}`}
          </button>
        )}
      </div>
    </form>
  );
}
