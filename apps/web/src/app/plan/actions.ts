"use server";

import { redirect } from "next/navigation";

import { checkoutUrl } from "@/lib/billing";
import { buyer } from "@/lib/billing/buyer";
import { planById } from "@/lib/plans";
import { loadOrg } from "@/lib/session";

/// Continue on the plan pick: to Dodo's checkout for a first paid plan, or
/// wherever `checkoutUrl` lands a change to the plan the org already has.
/// Only an owner or admin may change what the org pays for.
export async function choosePlan(slug: string, planId: string): Promise<string | null> {
  const { org, session, canManage } = await loadOrg(slug);
  const plan = planById(planId);
  if (!plan) return "Pick a plan.";
  if (!canManage) return "Only owners and admins can change the plan.";
  let url: string;
  try {
    url = await checkoutUrl(org, plan.id, await buyer(session.user));
  } catch (e) {
    console.error("billing", e);
    return "Payments are unavailable right now.";
  }
  // Outside the try: a redirect is thrown, and catching it would stop it.
  redirect(url);
}
