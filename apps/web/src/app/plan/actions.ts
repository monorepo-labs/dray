"use server";

import { redirect } from "next/navigation";

import { checkoutUrl, creditsCheckoutUrl } from "@/lib/billing";
import { CREDIT_AMOUNTS, planById } from "@/lib/plans";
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

/// Add credits: to checkout for one of the amounts on offer.
export async function buyCredits(slug: string, dollars: number): Promise<string | null> {
  const { org, canManage } = await loadOrg(slug);
  if (!CREDIT_AMOUNTS.includes(dollars)) return "Pick an amount.";
  if (!canManage) return "Only owners and admins can add credits.";
  redirect(creditsCheckoutUrl(org, dollars));
}
