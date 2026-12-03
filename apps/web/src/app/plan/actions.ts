"use server";

import { redirect } from "next/navigation";

import { checkoutUrl } from "@/lib/billing";
import { planById } from "@/lib/plans";
import { loadOrg } from "@/lib/session";

/// Continue on the plan pick: Free goes on into the app, a paid plan to
/// checkout. Only an owner or admin may change what the org pays for.
export async function choosePlan(slug: string, planId: string): Promise<string | null> {
  const { org, canManage } = await loadOrg(slug);
  const plan = planById(planId);
  if (!plan) return "Pick a plan.";
  if (!canManage) return "Only owners and admins can change the plan.";
  redirect(plan.price === 0 ? `/app/${org.slug}/cloud` : checkoutUrl(org, plan.id));
}
