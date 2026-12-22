"use server";

import { redirect } from "next/navigation";

import { type Buyer, cancelPlan, creditsUrl, portalUrl, trialUrl } from "@/lib/billing";
import { buyer } from "@/lib/billing/buyer";
import { loadOrg } from "@/lib/session";

/// The Cloud page's payments. Each redirects to where it goes next, or answers
/// the sentence saying why it can't. Only an owner or admin may spend the
/// org's money.

type Org = { id: string; slug: string };

async function pay(slug: string, make: (org: Org, buyer: Buyer) => Promise<string | null>, none: string): Promise<string | null> {
  const { org, session, canManage } = await loadOrg(slug);
  if (!canManage) return "Only owners and admins can manage billing.";
  let url: string | null;
  try {
    url = await make(org, await buyer(session.user));
  } catch (e) {
    console.error("billing", e);
    return "Payments are unavailable right now.";
  }
  if (!url) return none;
  // Outside the try: a redirect is thrown, and catching it would stop it.
  redirect(url);
}

export async function addCredits(slug: string, dollars: number) {
  return pay(slug, (org, b) => creditsUrl(org, dollars, b), "");
}

export async function startTrial(slug: string) {
  return pay(slug, trialUrl, "This organization has had its trial.");
}

export async function openBilling(slug: string) {
  return pay(slug, portalUrl, "Nothing billed yet.");
}

export async function cancelCloudPlan(slug: string) {
  return pay(slug, cancelPlan, "");
}
