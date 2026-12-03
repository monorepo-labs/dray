import { SUPPORT_EMAIL } from "./links";

/// Dray Cloud's plans and machine rates: every name, price and included amount
/// the site shows, in one place. The numbers are placeholders and will move;
/// a change here moves the pricing page, the plan pick and the web app together.

export type PlanId = "free" | "starter" | "plus" | "pro" | "max";

export type Plan = {
  id: PlanId;
  name: string;
  /// Dollars a month; 0 is the free plan.
  price: number;
  /// Dollars of Cloud machine time included each month.
  cloud: number;
  /// How many Cloud tasks may have a machine awake at once.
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

export const PLANS: Plan[] = [
  { id: "free", name: "Free", price: 0, cloud: 0, tasksAwake: 0, maxVcpu: 0, maxMemoryGb: 0, unlimitedMembers: false },
  paid("starter", "Starter", 20, 20, 10, 4, 16),
  paid("plus", "Plus", 50, 55, 25, 8, 32),
  paid("pro", "Pro", 100, 120, 50, 8, 32),
  paid("max", "Max", 200, 260, 100, 8, 32),
];

/// What the free plan is, since it includes no Cloud to count.
export const FREE_ITEMS = ["Dray on your computer", "Servers and sandboxes", "Your own subscriptions and keys"];

/// The plan the pricing page draws in blue.
export const FEATURED: PlanId = "pro";

/// After the largest plan: a card that writes to us instead.
export const CONTACT = {
  name: "More",
  title: "Contact us",
  items: ["More Cloud each month", "More tasks awake", "Invoices"],
  href: `mailto:${SUPPORT_EMAIL}?subject=${encodeURIComponent("Dray Cloud")}`,
};

/// What Add credits offers, in dollars. Credit is spent after a plan's
/// included Cloud runs out, at the same rates.
export const CREDIT_AMOUNTS = [10, 25, 50, 100];

export type Machine = { name: string; vcpu: number; memoryGb: number; perHour: number; isDefault?: boolean };

export const MACHINES: Machine[] = [
  { name: "Small", vcpu: 2, memoryGb: 4, perHour: 0.05 },
  { name: "Standard", vcpu: 4, memoryGb: 8, perHour: 0.1, isDefault: true },
  { name: "Large", vcpu: 4, memoryGb: 16, perHour: 0.15 },
  { name: "XL", vcpu: 8, memoryGb: 32, perHour: 0.3 },
];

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
    `${plan.tasksAwake} tasks awake at once`,
  ];
  if (plan.maxVcpu !== below.maxVcpu || plan.maxMemoryGb !== below.maxMemoryGb)
    items.push(`Machines up to ${machineLimit(plan)}`);
  if (plan.unlimitedMembers && !below.unlimitedMembers) items.push("Unlimited members");
  return items;
}
