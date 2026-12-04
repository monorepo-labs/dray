import type { Metadata } from "next";
import { redirect } from "next/navigation";

import { PlanHeading, PlanPicker } from "@/components/account/PlanPicker";
import { AccountBar } from "@/components/site/AccountBar";
import { PixelField } from "@/components/site/PixelField";
import { PAGE } from "@/components/site/ui";
import { orgPlans } from "@/lib/billing";
import { pool } from "@/lib/db";
import { planById } from "@/lib/plans";
import { loadOrg, managesServers, requireSession } from "@/lib/session";

export const metadata: Metadata = { title: "Pick a plan - Dray" };

/// Picks the org's plan: where a new account lands after sign-up, and where
/// Change plan goes. `org` is the org's slug, else the one opened last;
/// `plan` preselects a card, as the pricing page's buttons do. The heading
/// switches between every org the reader may pick a plan for.
export default async function PlanPage({
  searchParams,
}: {
  searchParams: Promise<{ org?: string; plan?: string }>;
}) {
  const params = await searchParams;
  const from = `/plan${params.org || params.plan ? `?${new URLSearchParams(params as Record<string, string>)}` : ""}`;
  const { user, session } = await requireSession(from);

  const { rows } = await pool.query<{ id: string; slug: string; role: string }>(
    `select o.id, o.slug, m.role from member m join organization o on o.id = m."organizationId"
      where m."userId" = $1 order by o."createdAt"`,
    [user.id],
  );
  const managed = rows.filter((r) => managesServers(r.role));

  // With no org named, the default is one the reader can buy for: the one
  // opened last if they manage it, else the first they do.
  let slug = typeof params.org === "string" ? params.org : null;
  if (!slug) {
    const org = managed.find((o) => o.id === session.activeOrganizationId) ?? managed[0];
    if (!org) redirect("/app");
    slug = org.slug;
  }
  const { org, canManage } = await loadOrg(slug);
  if (!canManage) redirect(`/app/${org.slug}/cloud`);

  const plans = await orgPlans(managed.map((o) => o.id));
  const orgs = managed.map((o) => ({ id: o.id, slug: o.slug, plan: plans[o.id] ?? "free" }));
  const current = plans[org.id] ?? "free";
  const picked = planById(params.plan)?.id ?? (current === "free" ? "starter" : current);

  return (
    <div data-home className={PAGE}>
      <main className="relative px-5 pb-40 sm:px-8">
        <div className="relative mx-auto w-full max-w-[960px]">
          <PixelField className="absolute top-[60px] left-[720px] max-lg:hidden" />
          <AccountBar user={user} />
          <div className="relative flex flex-col gap-12 pt-20 lg:gap-20 lg:pt-30">
            <PlanHeading org={{ id: org.id, slug: org.slug, plan: current }} orgs={orgs} />
            {/* Keyed so switching org starts again from that org's own pick. */}
            <PlanPicker key={org.id} slug={org.slug} initial={picked} current={current} />
          </div>
        </div>
      </main>
    </div>
  );
}
