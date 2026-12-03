/// Dray Cloud's plans: placeholders until pricing is settled (Yogesh, #1810).
/// Change them here alone: `cloud_plan.plan` names a tier by `id`, and the
/// account read fills its name, price and allowance from this table. Past
/// Max is "contact us", which no row names.

export type Tier = {
  id: string;
  name: string;
  priceCents: number;
  /// Cloud spend the plan includes each month.
  includedCents: number;
  /// Tasks whose machines may be awake at once.
  tasksAwake: number;
  /// The largest machine a task may take.
  vcpu: number;
  memoryGb: number;
};

export const TIERS: readonly Tier[] = [
  { id: "starter", name: "Starter", priceCents: 2000, includedCents: 2000, tasksAwake: 10, vcpu: 4, memoryGb: 16 },
  { id: "plus", name: "Plus", priceCents: 5000, includedCents: 5500, tasksAwake: 25, vcpu: 8, memoryGb: 32 },
  { id: "pro", name: "Pro", priceCents: 10000, includedCents: 12000, tasksAwake: 50, vcpu: 8, memoryGb: 32 },
  { id: "max", name: "Max", priceCents: 20000, includedCents: 26000, tasksAwake: 100, vcpu: 8, memoryGb: 32 },
];

export const tierOf = (id: string): Tier | undefined => TIERS.find((t) => t.id === id.toLowerCase());
