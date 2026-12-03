/// Dray Cloud's plans and machine rates: every name, price and included amount
/// the site shows, in one place. The numbers are placeholders and will move; a
/// change here moves the pricing page, the plan pick and the web app together.

export type PlanId = "free" | "starter" | "plus" | "pro" | "max";

export type Plan = {
  id: PlanId;
  name: string;
  /// Dollars a month; 0 is the free plan.
  price: number;
  /// Dollars of Cloud machine time included each month.
  cloud: number;
  /// Cloud tasks that may be awake at once.
  tasksAwake: number;
  /// The largest machine the plan may start, as `MACHINES` sizes it.
  maxVcpu: number;
  maxMemoryGb: number;
  unlimitedMembers: boolean;
};

export const PLANS: Plan[] = [
  { id: "free", name: "Free", price: 0, cloud: 0, tasksAwake: 0, maxVcpu: 0, maxMemoryGb: 0, unlimitedMembers: false },
  { id: "starter", name: "Starter", price: 20, cloud: 20, tasksAwake: 10, maxVcpu: 4, maxMemoryGb: 16, unlimitedMembers: true },
  { id: "plus", name: "Plus", price: 50, cloud: 55, tasksAwake: 25, maxVcpu: 8, maxMemoryGb: 32, unlimitedMembers: true },
  { id: "pro", name: "Pro", price: 100, cloud: 120, tasksAwake: 50, maxVcpu: 8, maxMemoryGb: 32, unlimitedMembers: true },
  { id: "max", name: "Max", price: 200, cloud: 260, tasksAwake: 100, maxVcpu: 8, maxMemoryGb: 32, unlimitedMembers: true },
];

/// What the free plan is, since it includes no Cloud to count.
export const FREE_ITEMS = ["Dray on your computer", "Servers and sandboxes", "Your own subscriptions and keys"];
export const FREE_SUMMARY = "Your own machines, subscriptions and keys";

/// The plan the pricing page draws in blue.
export const FEATURED: PlanId = "plus";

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

/// A paid plan's card on the pricing page: what it adds over the plan below.
/// A line repeating the plan below's (Max's machines, its members) is left out.
export function planItems(plan: Plan): string[] {
  if (plan.price === 0) return FREE_ITEMS;
  const below = PLANS[PLANS.indexOf(plan) - 1];
  const items = [`Everything in ${below.name}`, `${dollars(plan.cloud)} of Cloud each month`, `${plan.tasksAwake} tasks awake at once`];
  if (plan.maxVcpu !== below.maxVcpu || plan.maxMemoryGb !== below.maxMemoryGb)
    items.push(`Machines up to ${machineLimit(plan)}`);
  if (plan.unlimitedMembers && !below.unlimitedMembers) items.push("Unlimited members");
  return items;
}
