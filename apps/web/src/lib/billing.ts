import type { PlanId } from "./plans";

/// Dray Cloud billing, stubbed. Payments (Dodo) and the Cloud tables are not
/// built yet, so every org reads as Free with nothing used, and checkout goes
/// straight to the done page. Each function here is the one seam the real
/// thing replaces, reading the desktop Cloud task's schema: `orgPlans` and
/// the plan card from `cloud_plan`, credits from the `cloud_credit` ledger,
/// used this period from `cloud_usage_day`.

export type MachineRun = {
  startedBy: { name: string; image?: string | null };
  machine: string;
  task: string;
  startedAt: Date;
  hours: number;
  cost: number;
  running: boolean;
};

export type CloudUsage = {
  plan: PlanId;
  renewsAt: Date | null;
  /// Dollars of included Cloud used this period.
  used: number;
  /// Dollars of credit on top of the plan.
  credits: number;
  period: { from: Date; to: Date };
  runs: MachineRun[];
};

/// Each org's plan, keyed by org id.
export async function orgPlans(orgIds: string[]): Promise<Record<string, PlanId>> {
  return Object.fromEntries(orgIds.map((id) => [id, "free" as const]));
}

export async function cloudUsage(_orgId: string): Promise<CloudUsage> {
  const now = new Date();
  const from = new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), 1));
  const to = new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth() + 1, 1));
  return { plan: "free", renewsAt: null, used: 0, credits: 0, period: { from, to }, runs: [] };
}

/// Where Continue sends an owner who picked a paid plan. The real one is a
/// Dodo checkout that returns to `/plan/done` once paid.
export function checkoutUrl(org: { slug: string }, plan: PlanId): string {
  return `/plan/done?${new URLSearchParams({ org: org.slug, plan })}`;
}

/// "Open Dray" on the done page. The desktop app registers no URL scheme yet,
/// so this is the address it will answer to once it does.
export const OPEN_APP_URL = "dray://";
