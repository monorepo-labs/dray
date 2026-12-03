import type { Metadata } from "next";
import Link from "next/link";
import { redirect } from "next/navigation";

import { AccountBar } from "@/components/site/AccountBar";
import { PixelField } from "@/components/site/PixelField";
import { CARD_TITLE, PAGE, PRIMARY, SECONDARY, SURFACE, TITLE } from "@/components/site/ui";
import { OPEN_APP_URL } from "@/lib/billing";
import { CREDIT_AMOUNTS, dollars, planById } from "@/lib/plans";
import { loadOrg } from "@/lib/session";

export const metadata: Metadata = { title: "Cloud - Dray" };

/// Where checkout returns once paid, for a plan or for credits: back to Dray,
/// or on to the org's billing. Checkout is a stub for now (`lib/billing.ts`),
/// so this page takes what was bought from the address rather than from a payment.
export default async function PlanDonePage({
  searchParams,
}: {
  searchParams: Promise<{ org?: string; plan?: string; credits?: string }>;
}) {
  const params = await searchParams;
  const plan = planById(params.plan);
  const credits = Number(params.credits);
  const bought =
    plan && plan.price > 0 ? `is on ${plan.name}` : CREDIT_AMOUNTS.includes(credits) ? `has ${dollars(credits)} more credit` : null;
  if (typeof params.org !== "string" || !bought) redirect("/plan");
  const { org, session } = await loadOrg(params.org);

  return (
    <div data-home className={PAGE}>
      <main className="relative px-5 pb-40 sm:px-8">
        <div className="relative mx-auto w-full max-w-[960px]">
          <PixelField className="absolute top-[60px] left-[720px] max-lg:hidden" />
          <AccountBar user={session.user} />
          <div className="relative flex flex-col gap-12 pt-20 lg:gap-20 lg:pt-30">
            <h1 className={`lg:pl-[102px] ${TITLE}`}>
              Thank you, payment received.
              <br />
              {org.slug} {bought}.
            </h1>
            <div className="grid gap-0.5 sm:grid-cols-2">
              <div data-scheme="dark" className="flex h-60 flex-col justify-between bg-site-blue p-6 text-white">
                <div className="flex items-start justify-between">
                  <h2 className={CARD_TITLE}>Open Dray.</h2>
                  <svg aria-hidden viewBox="0 0 76 96" className="h-[30px] w-6 fill-white">
                    <path d="M48.279 0C49.999 0 51.393 1.405 51.393 3.137V8.784C51.393 17.448 58.366 24.471 66.967 24.471H72.885C74.606 24.471 76 25.875 76 27.608V68.392C76 70.125 74.606 71.529 72.885 71.529H66.967C58.366 71.529 51.393 78.552 51.393 87.216V92.863C51.393 94.595 49.999 96 48.279 96H0.156C0.07 96 0 95.93 0 95.843V64.784C0 64.698 0.07 64.627 0.156 64.627H29.279C37.88 64.627 44.852 57.605 44.852 48.941V47.059C44.852 38.395 37.88 31.373 29.279 31.373H0.156C0.07 31.373 0 31.302 0 31.216V0.157C0 0.07 0 0 0.156 0H48.279Z" />
                  </svg>
                </div>
                <div>
                  <a href={OPEN_APP_URL} className={PRIMARY}>
                    Open Dray
                  </a>
                </div>
              </div>
              <div className={`flex h-60 flex-col justify-between p-6 ${SURFACE}`}>
                <h2 className={CARD_TITLE}>Billing and usage.</h2>
                <div>
                  <Link href={`/app/${org.slug}/cloud`} className={SECONDARY}>
                    View
                  </Link>
                </div>
              </div>
            </div>
          </div>
        </div>
      </main>
    </div>
  );
}
