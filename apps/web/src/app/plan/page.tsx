import type { Metadata } from "next";
import { redirect } from "next/navigation";

import { PlanPicker } from "@/components/account/PlanPicker";
import { AccountBar } from "@/components/site/AccountBar";
import { PixelField } from "@/components/site/PixelField";
import { PAGE, TITLE } from "@/components/site/ui";
import { orgPlans } from "@/lib/billing";
import { planById } from "@/lib/plans";
import { listOrgs, loadOrg, requireSession } from "@/lib/session";

export const metadata: Metadata = { title: "Pick a plan - Dray" };

/// Picks the org's plan: where a new account lands after sign-up, and where
/// Change plan goes. `org` is the org's slug, else the one opened last;
/// `plan` preselects a row, as the pricing page's buttons do.
export default async function PlanPage({
  searchParams,
}: {
  searchParams: Promise<{ org?: string; plan?: string }>;
}) {
  const params = await searchParams;
  const from = `/plan${params.org || params.plan ? `?${new URLSearchParams(params as Record<string, string>)}` : ""}`;
  const { user, session } = await requireSession(from);

  let slug = typeof params.org === "string" ? params.org : null;
  if (!slug) {
    const orgs = await listOrgs();
    const org = orgs.find((o) => o.id === session.activeOrganizationId) ?? orgs[0];
    if (!org) redirect("/app");
    slug = org.slug;
  }
  const { org, canManage } = await loadOrg(slug);
  if (!canManage) redirect(`/app/${org.slug}/cloud`);

  const current = (await orgPlans([org.id]))[org.id];
  const picked = planById(params.plan)?.id ?? (current === "free" ? "starter" : current);

  return (
    <div data-home className={PAGE}>
      <main className="relative px-5 pb-40 sm:px-8">
        <div className="relative mx-auto w-full max-w-[960px]">
          <PixelField className="absolute top-[60px] left-[720px] max-lg:hidden" />
          <AccountBar user={user} />
          <div className="relative flex flex-col gap-12 pt-20">
            <h1 className={`lg:pl-[102px] ${TITLE}`}>Pick a plan for {org.slug}.</h1>
            <PlanPicker slug={org.slug} initial={picked} />
          </div>
        </div>
      </main>
    </div>
  );
}
