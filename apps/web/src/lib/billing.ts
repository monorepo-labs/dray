import type { PlanId } from "./plans";

/// Dray Cloud billing, stubbed. Payments (Dodo) and the Cloud tables are not
/// built yet, so every org reads as Free with nothing used and no GitHub
/// account, and checkout goes straight to the done page. Each function here
/// is the one seam the real thing replaces, reading the desktop Cloud task's
/// schema: `orgPlans` and the plan card from `cloud_plan`, credits from the
/// `cloud_credit` ledger, used this period from `cloud_usage_day`, the
/// Machines list from `machine_run`, and `orgGithub` from `org_github_account`.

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

/// The GitHub account an org's Cloud machines clone and push as.
export type OrgGithub = { login: string; installationId: number };

export async function orgGithub(_orgId: string): Promise<OrgGithub | null> {
  return null;
}

/// Where Connect sends an owner to install the GitHub App for the org, or
/// null while there is nowhere to come back to: the install's return writes
/// `org_github_account`, which lands with the Cloud tables.
export function githubConnectUrl(_org: { id: string }): string | null {
  return null;
}

/// Where Manage goes for a connected account: the installation's own page.
export const githubManageUrl = (gh: OrgGithub) => `https://github.com/settings/installations/${gh.installationId}`;

/// Where Continue sends an owner who picked a paid plan. The real one is a
/// Dodo checkout that returns to `/plan/done` once paid.
export function checkoutUrl(org: { slug: string }, plan: PlanId): string {
  return `/plan/done?${new URLSearchParams({ org: org.slug, plan })}`;
}

/// Where Add credits sends an owner, `dollars` picked. The real one is a Dodo
/// checkout for a one-off payment, returning to `/plan/done`.
export function creditsCheckoutUrl(org: { slug: string }, dollars: number): string {
  return `/plan/done?${new URLSearchParams({ org: org.slug, credits: String(dollars) })}`;
}

/// "Open Dray" on the done page. The desktop app registers no URL scheme yet,
/// so this is the address it will answer to once it does.
export const OPEN_APP_URL = "dray://";
