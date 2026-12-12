import { SUPPORT_EMAIL } from "./links.ts";

/// Dray Cloud's plans and machine rates: every name, price and included amount
/// the site shows, in one place. The numbers are placeholders and will move;
/// a change here moves the pricing page, the plan pick and the web app together.

export type PlanId = "free" | "starter" | "pro" | "bots";

export type Plan = {
  id: PlanId;
  name: string;
  /// Dollars a month; 0 is the free plan.
  price: number;
  /// Dollars of Cloud machine time included each month.
  cloud: number;
  /// Max concurrent cloud tasks: how many may have a machine awake at once.
  /// Credit bought in the last 30 days adds one per $2 (`TRIAL_TASKS` for a
  /// Free org on the trial).
  tasksAwake: number;
  /// The largest machine the plan may start, as `MACHINES` sizes it.
  maxVcpu: number;
  maxMemoryGb: number;
  unlimitedMembers: boolean;
};

const paid = (id: PlanId, name: string, price: number, cloud: number, tasksAwake: number, maxVcpu: number, maxMemoryGb: number): Plan => ({
  id,
  name,
  price,
  cloud,
  tasksAwake,
  maxVcpu,
  maxMemoryGb,
  unlimitedMembers: true,
});

/// Per org, no seats. Free runs Cloud on credit alone, the trial's or bought;
/// Starter takes sizes up to 8 vCPU · 16 GB, Pro every one.
export const PLANS: Plan[] = [
  { id: "free", name: "Free", price: 0, cloud: 0, tasksAwake: 0, maxVcpu: 0, maxMemoryGb: 0, unlimitedMembers: false },
  paid("starter", "Starter", 20, 20, 25, 8, 16),
  paid("pro", "Pro", 100, 120, 100, 16, 32),
  // Cloud for bots: one 2 vCPU · 4 GB machine a user's bots share, sold in
  // the app alone. $10 included is 200 hours at that size's rate.
  { ...paid("bots", "Bots", 12, 10, 1, 2, 4), unlimitedMembers: false },
];

/// The plans the site sells on its own pages; Bots is bought from the app.
export const SITE_PLANS = PLANS.filter((p) => p.id !== "bots");

/// Max concurrent cloud tasks on the trial's credit alone.
export const TRIAL_TASKS = 3;

/// What the free plan is, since it includes no Cloud to count.
export const FREE_ITEMS = ["Dray on your computer", "Servers and sandboxes", "Your own subscriptions and keys"];

/// The plan the pricing page draws in blue.
export const FEATURED: PlanId = "starter";

/// A link under the plans, for more than Pro holds.
export const CONTACT = {
  title: "Contact us",
  href: `mailto:${SUPPORT_EMAIL}?subject=${encodeURIComponent("Dray Cloud")}`,
};

/// What Add credits offers, in dollars. Credit is spent after a plan's
/// included Cloud runs out, at the same rates.
export const CREDIT_AMOUNTS = [10, 25, 50, 100];

/// A machine size's id, read off its spec (`4cpu-8gb`), as `machine_run.size`
/// and `cloud_machine.size` store it and `dray session new --size` takes it.
export type MachineId = `${number}cpu-${number}gb`;

/// `name` is the spec too, "4 vCPU · 8 GB": a size is named by what it is, so
/// one added between two others needs no new word.
export type Machine = { id: MachineId; name: string; vcpu: number; memoryGb: number; perHour: number; isDefault?: boolean };

const size = (vcpu: number, memoryGb: number, perHour: number, isDefault?: true): Machine => ({
  id: `${vcpu}cpu-${memoryGb}gb`,
  name: `${vcpu} vCPU · ${memoryGb} GB`,
  vcpu,
  memoryGb,
  perHour,
  ...(isDefault && { isDefault }),
});

/// Instabox's own sizes, which keep memory at twice the vCPUs: a size it does
/// not offer is refused at create. Rates are Dray's; Instabox charges $0.004
/// a vCPU-hour and $0.00225 a GiB-hour, so these cost it $0.017, $0.034,
/// $0.068 and $0.136 an hour.
export const MACHINES: Machine[] = [size(2, 4, 0.05), size(4, 8, 0.1, true), size(8, 16, 0.2), size(16, 32, 0.4)];

/// The size a start naming none gets.
export const DEFAULT_MACHINE = MACHINES.find((m) => m.isDefault)!;

export function machineById(id: string | null | undefined): Machine | undefined {
  return MACHINES.find((m) => m.id === id);
}

export const PAID_PLANS = PLANS.filter((p) => p.price > 0);

export function planById(id: string | null | undefined): Plan | undefined {
  return PLANS.find((p) => p.id === id);
}

/// Whether a plan may start a machine of that size.
export function allows(plan: Plan, machine: Machine): boolean {
  return machine.vcpu <= plan.maxVcpu && machine.memoryGb <= plan.maxMemoryGb;
}

/// `$20`, or `$0.05` where there are cents.
export function dollars(n: number): string {
  return Number.isInteger(n) ? `$${n}` : `$${n.toFixed(2)}`;
}

export const machineLimit = (p: Plan) => `${p.maxVcpu} vCPU · ${p.maxMemoryGb} GB`;

/// A plan's card: what it adds over the plan below. A line repeating the
/// plan below's (the same machines, members) is left out.
export function planItems(plan: Plan): string[] {
  if (plan.price === 0) return FREE_ITEMS;
  const below = PLANS[PLANS.indexOf(plan) - 1];
  const items = [
    `Everything in ${below.name}`,
    `${dollars(plan.cloud)} of Cloud each month`,
    `Max concurrent cloud tasks: ${plan.tasksAwake}`,
  ];
  if (plan.maxVcpu !== below.maxVcpu || plan.maxMemoryGb !== below.maxMemoryGb)
    items.push(`Machines up to ${machineLimit(plan)}`);
  if (plan.unlimitedMembers && !below.unlimitedMembers) items.push("Unlimited members");
  return items;
}
