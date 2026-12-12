import type { Metadata } from "next";
import { ArrowRight } from "lucide-react";
import Link from "next/link";

import { Closing } from "@/components/home/Closing";
import { SiteNav } from "@/components/home/SiteNav";
import { CheckList, Tick } from "@/components/site/CheckList";
import { PixelField } from "@/components/site/PixelField";
import { PlanIcon } from "@/components/site/PlanIcon";
import { BODY_LARGE, CARD_TITLE, LABEL, PAGE, PRIMARY, SECONDARY, SMALL, SURFACE, TITLE } from "@/components/site/ui";
import { allows, CONTACT, dollars, FEATURED, MACHINES, PAID_PLANS, type Plan, PLANS, planItems } from "@/lib/plans";

import { Compare } from "./Compare";

export const metadata: Metadata = {
  title: "Pricing - Dray",
  description: "Dray is free on your own machines. Dray Cloud plans add machine time for your tasks.",
};

/// The plans side by side, every plan compared row by row, then what each
/// machine costs an hour.
export default function PricingPage() {
  return (
    <div data-home className={PAGE}>
      <main className="relative px-5 pb-40 sm:px-8">
        <div className="relative mx-auto w-full max-w-[960px]">
          <PixelField className="absolute top-[60px] left-[720px] max-lg:hidden" />
          <SiteNav bare current="pricing" />

          <section className="relative flex flex-col gap-12 pt-20 lg:gap-20 lg:pt-30">
            {/* Broken by hand on wide screens so the line stops short of the
                pixel field in the top right. */}
            <h1 className={`text-balance lg:pl-[102px] ${TITLE}`}>
              Ship 10x more by running <br className="max-lg:hidden" />
              agents in the cloud
            </h1>
            <div className="flex flex-col gap-6">
              <div className="grid gap-0.5 sm:grid-cols-3">
                {PLANS.map((plan) => (
                  <PlanCard key={plan.id} plan={plan} />
                ))}
              </div>
              <a
                href={CONTACT.href}
                className="inline-flex items-center gap-1.5 self-start pl-6 text-sm leading-5 font-medium transition-opacity hover:opacity-80"
              >
                {CONTACT.title}
                <ArrowRight aria-hidden size={16} strokeWidth={2} />
              </a>
            </div>
          </section>

          <section className="pt-30 lg:pt-40">
            <Compare />
          </section>

          <section id="rates" className="flex scroll-mt-10 flex-col gap-12 pt-30 lg:gap-20 lg:pt-40">
            <h2 className={`lg:pl-[102px] ${TITLE}`}>Same rates on every plan.</h2>
            <Rates />
          </section>
        </div>
      </main>
      <Closing />
    </div>
  );
}

function PlanCard({ plan }: { plan: Plan }) {
  const blue = plan.id === FEATURED;
  const free = plan.price === 0;
  return (
    <div
      data-scheme={blue ? "dark" : undefined}
      className={`flex flex-col gap-8 p-6 ${blue ? "bg-site-blue text-white" : SURFACE}`}
    >
      <div className="flex flex-col gap-6">
        <PlanIcon plan={plan.id} />
        <div className="flex flex-col gap-2">
          <h3 className={CARD_TITLE}>{plan.name}</h3>
          <p className="flex items-baseline gap-1.5">
            <span className={TITLE}>{dollars(plan.price)}</span>
            {!free && <span className={`${SMALL} ${blue ? "text-white/70" : "text-site-muted"}`}>/ month</span>}
          </p>
        </div>
      </div>
      {free ? (
        <a href="/download" className={`${SECONDARY} w-full`}>
          Start for free
        </a>
      ) : (
        <Link href={`/plan?plan=${plan.id}`} className={`${PRIMARY} w-full`}>
          Get {plan.name}
        </Link>
      )}
      <CheckList items={planItems(plan)} onBlue={blue} />
    </div>
  );
}

const COLS = "flex items-center gap-4 px-6";

/// Every machine size, its price an hour, and which paid plans may start it.
/// A size is named by its spec, so it needs no vCPU or memory columns.
/// Scrolls sideways on a phone rather than squeezing the plan columns.
function Rates() {
  return (
    <div className="-mx-5 overflow-x-auto px-5 sm:mx-0 sm:px-0">
      <div role="table" className="flex min-w-[480px] flex-col gap-0.5">
        <div role="row" className={`${COLS} h-10 ${LABEL}`}>
          <span role="columnheader" className="flex-1">Machine</span>
          <span role="columnheader" className="w-24 text-right">Per hour</span>
          {PAID_PLANS.map((p) => (
            <span role="columnheader" key={p.id} className="w-18 text-center">
              {p.name}
            </span>
          ))}
        </div>
        {MACHINES.map((m) => (
          <div role="row" key={m.id} className={`${COLS} h-14 ${SURFACE} ${SMALL}`}>
            <span role="cell" className="flex flex-1 items-center gap-2">
              <span className={BODY_LARGE}>{m.name}</span>
              {m.isDefault && <span className={LABEL}>Default</span>}
            </span>
            <span role="cell" className="w-24 text-right">{dollars(m.perHour)}</span>
            {PAID_PLANS.map((p) => (
              <span role="cell" key={p.id} className="flex w-18 justify-center">
                {allows(p, m) ? <Tick /> : <span className="text-site-text/30">—</span>}
              </span>
            ))}
          </div>
        ))}
      </div>
    </div>
  );
}
