import type { Metadata } from "next";

import { HeroBackdrop } from "@/components/home/HeroBackdrop";
import { SiteNav } from "@/components/home/SiteNav";
import { dollars, machineById, machineLimit, type Plan, planById } from "@/lib/plans";

import { OpenApp } from "./OpenApp";

export const metadata: Metadata = {
  title: "Thank you - Dray",
  robots: { index: false },
};

type Ticket = { name: string; price: string; rows: [string, string][] };

/// The one machine a plan starts at its largest size, the Bots plan's only one.
const machineOf = (plan: Plan) => machineById(`${plan.maxVcpu}cpu-${plan.maxMemoryGb}gb`);

/// What the path says was bought: `plan/<id>` or `credits/<dollars>`, as the
/// app's checkouts name it. Anything else, the billing portal included, was
/// no purchase.
function ticketFor(bought: string[] | undefined): Ticket | null {
  const [kind, what] = bought ?? [];
  if (kind === "plan") {
    const plan = planById(what);
    if (!plan || plan.price === 0) return null;
    const machine = machineOf(plan);
    const rows: [string, string][] =
      plan.id === "bots" && machine
        ? [
            ["Machine", machine.name],
            ["Hours a month", String(Math.round(plan.cloud / machine.perHour))],
            ["Status", "Always on"],
          ]
        : [
            ["Cloud a month", dollars(plan.cloud)],
            ["Tasks at once", String(plan.tasksAwake)],
            ["Machines up to", machineLimit(plan)],
          ];
    return { name: plan.name, price: `${dollars(plan.price)} a month`, rows };
  }
  const amount = Number(what);
  const bots = planById("bots");
  const machine = bots && machineOf(bots);
  if (kind === "credits" && Number.isInteger(amount) && amount > 0 && machine) {
    return {
      name: dollars(amount),
      price: "Credit, paid once",
      rows: [
        ["Hours", String(Math.round(amount / machine.perHour))],
        ["Machine", machine.name],
      ],
    };
  }
  return null;
}

/// Where every checkout the app opens comes back to: a thank-you for what was
/// bought, then the app opened on its own. The app reads the result itself.
/// Dodo adds `status` to the return URL, a failed payment landing here too.
export default async function CloudDone({
  params,
  searchParams,
}: {
  params: Promise<{ bought?: string[] }>;
  searchParams: Promise<{ status?: string }>;
}) {
  const [{ bought }, { status }] = await Promise.all([params, searchParams]);
  const failed = status === "failed" || status === "cancelled";
  const ticket = failed ? null : ticketFor(bought);
  const title = failed ? "Your payment didn’t go through." : ticket ? "Thank you. Your payment is complete." : "You’re all set.";

  return (
    <div data-home className="min-h-screen overflow-x-clip bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <header className="relative min-h-[900px] overflow-clip px-5 pb-20 sm:px-8 lg:pb-0">
        <HeroBackdrop id="done" full />
        <div className="relative mx-auto w-full max-w-[960px]">
          <SiteNav />
          <div className="flex flex-col gap-16 pt-20 lg:block lg:h-[860px] lg:pt-0">
            <div className="flex w-full max-w-[520px] flex-col gap-10 lg:absolute lg:top-[312px]">
              <h1 className="text-[30px] leading-[34px] font-normal tracking-[-0.04em] sm:text-[46px] sm:leading-[54px]">{title}</h1>
              <OpenApp />
            </div>
            {ticket && <PaidTicket ticket={ticket} />}
          </div>
        </div>
      </header>
    </div>
  );
}

/// The receipt, tilted, with its stamp: drawn where Paper's "Cloud done — C"
/// puts them, the stamp placed off the ticket's top left before either turns.
function PaidTicket({ ticket }: { ticket: Ticket }) {
  return (
    <div className="relative mx-auto h-[400px] w-[332px] max-sm:scale-90 max-sm:origin-top lg:absolute lg:top-[213px] lg:left-[640px] lg:mx-0">
      <div className="w-[320px] origin-top-left rotate-[5deg] font-inter text-[#0B0B0F] drop-shadow-[12px_12px_0_#0C0C9E]">
        <div className="flex flex-col gap-1 rounded-t-[12px] bg-white px-8 pt-8 pb-6">
          <p className="text-[14px] leading-5 font-medium text-[#1612F8]">Dray Cloud</p>
          <p className="text-[64px] leading-[64px] tracking-[-0.04em]">{ticket.name}</p>
          <p className="mt-1 text-[16px] leading-6 text-[#0B0B0F]/65">{ticket.price}</p>
        </div>
        <svg width="320" height="2" viewBox="0 0 320 2" className="block bg-white" aria-hidden>
          <path d="M32 1H288" stroke="#0B0B0F33" strokeWidth="2" strokeDasharray="6 6" />
        </svg>
        <dl className="flex flex-col gap-3 bg-white px-8 pt-6 pb-8 text-[14px] leading-5">
          {ticket.rows.map(([k, v]) => (
            <div key={k} className="flex justify-between">
              <dt className="text-[#0B0B0F]/60">{k}</dt>
              <dd className="font-medium">{v}</dd>
            </div>
          ))}
        </dl>
        <svg width="320" height="12" viewBox="0 0 320 12" className="block" aria-hidden>
          <path d={ZIGZAG} fill="#FFFFFF" />
        </svg>
      </div>
      <p className="absolute top-[332px] left-[180px] flex h-16 w-[152px] origin-top-left -rotate-[14deg] items-center justify-center rounded-[8px] bg-[#FFD43B] text-[28px] leading-8 font-semibold tracking-[0.02em] text-[#0B0B0F] shadow-[inset_0_0_0_3px_#0B0B0F,6px_6px_0_#0B0B0F]">
        Paid ♥
      </p>
    </div>
  );
}

/// The ticket's torn foot, 16px teeth 12px deep.
const ZIGZAG = `M0 0${Array.from({ length: 20 }, (_, i) => ` L${(i + 1) * 16} ${i % 2 ? 0 : 12}`).join("")} Z`;
