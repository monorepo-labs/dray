"use server";

import { headers } from "next/headers";
import { redirect } from "next/navigation";

import { type Buyer, cancelPlan, creditsUrl, portalUrl, trialUrl } from "@/lib/billing";
import { origin } from "@/lib/origin";
import { loadOrg } from "@/lib/session";

/// The Cloud page's payments. Each one that leaves the site redirects; each
/// refusal comes back as the sentence to show. Only an owner or admin may
/// spend the org's money.

async function manager(slug: string): Promise<{ org: { id: string; slug: string }; buyer: Buyer } | string> {
  const { org, session, canManage } = await loadOrg(slug);
  if (!canManage) return "Only owners and admins can manage billing.";
  const h = await headers();
  const here = origin(new Request("http://localhost", { headers: h }));
  return { org, buyer: { email: session.user.email, name: session.user.name, origin: here } };
}

export async function addCredits(slug: string, dollars: number): Promise<string | null> {
  const m = await manager(slug);
  if (typeof m === "string") return m;
  redirect(await creditsUrl(m.org, dollars, m.buyer));
}

export async function startTrial(slug: string): Promise<string | null> {
  const m = await manager(slug);
  if (typeof m === "string") return m;
  const url = await trialUrl(m.org, m.buyer);
  if (!url) return "This organization has had its trial.";
  redirect(url);
}

export async function openBilling(slug: string): Promise<string | null> {
  const m = await manager(slug);
  if (typeof m === "string") return m;
  const url = await portalUrl(m.org, m.buyer);
  if (!url) return "Nothing billed yet.";
  redirect(url);
}

export async function cancelCloudPlan(slug: string): Promise<string | null> {
  const m = await manager(slug);
  if (typeof m === "string") return m;
  redirect(await cancelPlan(m.org, m.buyer));
}
