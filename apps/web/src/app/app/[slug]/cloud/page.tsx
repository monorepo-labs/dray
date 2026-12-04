import type { Metadata } from "next";
import Link from "next/link";

import { AddCredits } from "@/components/account/AddCredits";
import { BillingButton } from "@/components/account/BillingButton";
import { PageHeader, SectionTitle } from "@/components/account/PageHeader";
import { Avatar } from "@/components/site/Avatar";
import { PlanIcon } from "@/components/site/PlanIcon";
import { CARD_TITLE, ERROR, LABEL, SECONDARY, SMALL, SURFACE, TITLE } from "@/components/site/ui";
import { cloudUsage } from "@/lib/billing";
import { dollars, machineById, PLANS, planById } from "@/lib/plans";
import { loadOrg } from "@/lib/session";

export async function generateMetadata({ params }: { params: Promise<{ slug: string }> }): Promise<Metadata> {
  return { title: `Cloud - ${(await params).slug} - Dray` };
}

const cents = (n: number) => `$${n.toFixed(2)}`;
const short = (d: Date, time = false) =>
  d.toLocaleString("en-US", { month: "short", day: "numeric", ...(time && { hour: "2-digit", minute: "2-digit", hourCycle: "h23" }), timeZone: "UTC" });

/// The org's plan and what it has used, its credit, and every Cloud machine
/// started this period.
export default async function CloudPage({ params }: { params: Promise<{ slug: string }> }) {
  const { org, session, canManage } = await loadOrg((await params).slug);
  const usage = await cloudUsage(org.id, session.user.id);
  const plan = planById(usage.plan) ?? PLANS[0];
  const next = planById(usage.nextPlan);
  // The period's last day, not the next period's first.
  const lastDay = new Date(usage.period.to.getTime() - 86_400_000);
  const when = usage.endsAt
    ? `Ends ${short(usage.endsAt)}`
    : next
      ? `${next.name} from ${short(usage.period.to)}`
      : usage.renewsAt && `Renews ${short(usage.renewsAt)}`;

  return (
    <>
      <PageHeader title="Cloud">
        {canManage && usage.hasBilling && (
          <BillingButton slug={org.slug} action="billing">
            Billing
          </BillingButton>
        )}
        {canManage && (
          <Link href={`/plan?org=${org.slug}`} className={SECONDARY}>
            Change plan
          </Link>
        )}
      </PageHeader>

      <div className="flex gap-0.5 max-sm:flex-col">
        <div className={`flex flex-1 flex-col justify-between gap-8 p-6 ${SURFACE}`}>
          <div className="flex items-start gap-4">
            <PlanIcon plan={plan.id} />
            <div className="flex flex-1 flex-col gap-1">
              <p className={CARD_TITLE}>{plan.name}</p>
              <p className={`text-site-muted ${SMALL}`}>
                {plan.price ? `${dollars(plan.price)} a month` : "$0"}
                {when && ` · ${when}`}
                {usage.status === "past_due" && <span className={ERROR}> · Payment failed</span>}
              </p>
            </div>
            {canManage && plan.price === 0 && usage.trialOpen && (
              <BillingButton slug={org.slug} action="trial" primary>
                Start free trial
              </BillingButton>
            )}
          </div>
          {plan.cloud > 0 && (
            <div className="flex flex-col gap-2.5">
              <div className={`flex justify-between ${SMALL}`}>
                <span>{cents(usage.used)} used</span>
                <span className="text-site-muted">{cents(plan.cloud)}</span>
              </div>
              <div className="h-1 bg-site-surface">
                <div className="h-1 bg-site-text" style={{ width: `${Math.min(100, (usage.used / plan.cloud) * 100)}%` }} />
              </div>
            </div>
          )}
        </div>
        <div className={`flex flex-col justify-between gap-8 p-6 sm:w-80 ${SURFACE}`}>
          <p className={CARD_TITLE}>Credits</p>
          <div className="flex items-end justify-between">
            <p className={TITLE}>{cents(usage.credits)}</p>
            {canManage && <AddCredits slug={org.slug} />}
          </div>
        </div>
      </div>

      <section className="flex flex-col gap-4">
        <div className="flex items-center justify-between">
          <SectionTitle>Machines</SectionTitle>
          <p className={`text-site-muted ${SMALL}`}>
            {short(usage.period.from)} – {short(lastDay)}
          </p>
        </div>
        <Runs usage={usage} />
      </section>
    </>
  );
}

const COLS = "flex items-center gap-4 px-6";

function Runs({ usage }: { usage: Awaited<ReturnType<typeof cloudUsage>> }) {
  return (
    <div className="overflow-x-auto">
      <div role="table" className="flex min-w-[640px] flex-col gap-0.5">
        <div role="row" className={`${COLS} h-8 ${LABEL}`}>
          <span role="columnheader" className="w-34 shrink-0">Started by</span>
          <span role="columnheader" className="w-32 shrink-0">Machine</span>
          <span role="columnheader" className="flex-1">Task</span>
          <span role="columnheader" className="w-30 shrink-0">Started</span>
          <span role="columnheader" className="w-14 shrink-0 text-right">Hours</span>
          <span role="columnheader" className="w-16 shrink-0 text-right">Cost</span>
        </div>
        {usage.runs.length === 0 ? (
          <div className={`flex h-12 items-center px-6 ${SURFACE} ${LABEL}`}>No machines</div>
        ) : (
          usage.runs.map((r) => (
            <div role="row" key={`${r.machine}-${r.startedAt.getTime()}`} className={`${COLS} h-12 ${SURFACE} ${SMALL}`}>
              <span role="cell" className="flex w-34 shrink-0 items-center gap-2">
                <Avatar user={r.startedBy} size={20} />
                <span className="truncate">{r.startedBy.name}</span>
              </span>
              <span role="cell" className="w-32 shrink-0 text-site-muted">{machineById(r.machine)?.name ?? r.machine}</span>
              <span role="cell" className="flex-1 truncate">{r.task}</span>
              <span role="cell" className="w-30 shrink-0 text-site-muted">{short(r.startedAt, true)}</span>
              <span role="cell" className="flex w-14 shrink-0 items-center justify-end gap-2">
                {r.running && <span className="size-2 rounded-full bg-site-online" />}
                {r.hours.toFixed(1)}
              </span>
              <span role="cell" className="w-16 shrink-0 text-right">{cents(r.cost)}</span>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
