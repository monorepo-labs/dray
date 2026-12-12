import type { Subscription } from "dodopayments/resources/subscriptions";

import { pool } from "./db.ts";
import { cardCheckProduct, creditsProduct, dodo, dodoConfigured, planProduct } from "./billing/dodo.ts";
import { ensureFree, month, planOf, type PlanRow, planRow, rollFree, syncSubscription, TRIAL_CENTS, trialOpen, withOrg } from "./billing/ledger.ts";
import type { Purpose } from "./billing/webhook.ts";
import { CREDIT_AMOUNTS, planById, type PlanId } from "./plans.ts";

/// Dray Cloud billing through Dodo Payments: what the site's pages read and
/// the payments they start. Plans are per org and bought here; the app only
/// links out. Checkout's result reaches us by webhook (`billing/webhook.ts`);
/// a change made without checkout is written back at once as well, so the page
/// it returns to already shows it. Callers check the reader may manage the org.

export type MachineRun = {
  id: string;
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
  /// Dollars of Cloud used this period, included and past it alike.
  used: number;
  /// Dollars of Cloud this period's plan includes, as `cloud_plan` holds it;
  /// the meter bills past it against credit.
  included: number;
  /// Dollars of credit on top of the plan.
  credits: number;
  period: { from: Date; to: Date };
  runs: MachineRun[];
  /// `active` or `past_due`; Free is always `active`.
  status: "active" | "past_due";
  /// The plan ends at `period.to` instead of renewing.
  endsAt: Date | null;
  /// A downgrade taking over at `period.to`.
  nextPlan: PlanId | null;
  /// Whether the card check would still grant the free trial.
  trialOpen: boolean;
  /// Whether Dodo holds a customer for the org, so its portal has something to show.
  hasBilling: boolean;
};

/// Who is paying and where Dodo should send them back to.
export type Buyer = { userId: string; email: string; name: string; origin: string };
type Org = { id: string; slug: string };

/// Dollars a top-up may be; `CREDIT_AMOUNTS` in `plans.ts` is what the page offers.
export const CREDIT_MIN = 5;
export const CREDIT_MAX = 1000;
export const TRIAL_DOLLARS = TRIAL_CENTS / 100;

export { dodoConfigured as paymentsOn, CREDIT_AMOUNTS };

/// Each org's plan, keyed by org id.
export async function orgPlans(orgIds: string[]): Promise<Record<string, PlanId>> {
  const { rows } = await pool.query<{ organizationId: string; plan: string; status: string }>(
    `select "organizationId", plan, status from cloud_plan where "organizationId" = any($1)`,
    [orgIds],
  );
  return Object.fromEntries(orgIds.map((id) => [id, planOf(rows.find((r) => r.organizationId === id))]));
}

/// The org's plan, this period's usage and its credit. `userId` is the reader,
/// whose own past trial closes the trial to them.
export async function cloudUsage(orgId: string, userId: string | null = null): Promise<CloudUsage> {
  // A Free month that has ended is moved on, and closed, by whoever reads it.
  const row = await withOrg(orgId, async (db) => {
    await rollFree(db, orgId);
    return planRow(db, orgId);
  });
  const plan = planOf(row);
  const paid = plan !== "free" && !!row;
  const period = row ? { from: row.periodStart, to: row.periodEnd } : month();
  const [credits, runs, trial] = await Promise.all([
    pool.query<{ cents: string | null }>(`select sum("amountCents") as cents from cloud_credit where "organizationId" = $1`, [orgId]),
    pool.query<{ id: string; name: string | null; image: string | null; size: string; task: string | null; startedAt: Date; endedAt: Date | null; perHourCents: number }>(
      `select r.id, u.name, u.image, r.size, r.task, r."startedAt", r."endedAt", r."perHourCents"
         from machine_run r left join "user" u on u.id = r."userId"
        where r."organizationId" = $1 and r."startedAt" < $3 and (r."endedAt" is null or r."endedAt" > $2)
        order by r."startedAt" desc`,
      [orgId, period.from, period.to],
    ),
    trialOpen(pool, orgId, userId),
  ]);
  const now = Date.now();
  const machineRuns = runs.rows.map((r) => {
    // Only the part of a run inside this period counts towards it.
    const from = Math.max(r.startedAt.getTime(), period.from.getTime());
    const to = Math.min(r.endedAt?.getTime() ?? now, period.to.getTime());
    const hours = Math.max(0, to - from) / 3_600_000;
    return {
      id: r.id,
      startedBy: { name: r.name ?? "Removed member", image: r.image },
      machine: r.size,
      task: r.task ?? "",
      startedAt: r.startedAt,
      hours,
      cost: (hours * Number(r.perHourCents)) / 100,
      running: r.endedAt === null,
    };
  });
  return {
    plan,
    renewsAt: paid && !row.cancelAtPeriodEnd ? row.periodEnd : null,
    used: machineRuns.reduce((sum, r) => sum + r.cost, 0),
    included: paid ? Number(row.includedCents) / 100 : 0,
    credits: Number(credits.rows[0]?.cents ?? 0) / 100,
    period,
    runs: machineRuns,
    status: paid && row.status === "past_due" ? "past_due" : "active",
    endsAt: paid && row.cancelAtPeriodEnd ? row.periodEnd : null,
    nextPlan: paid ? (planById(row.nextPlan)?.id ?? null) : null,
    trialOpen: trial,
    hasBilling: !!row?.dodoCustomerId,
  };
}

/// The org's Dodo customer, made the first time the org pays for anything.
/// Made here under the org's lock, never by checkout: two first checkouts
/// would each make one, and the portal would open on whichever the row kept.
/// One per org, since Dodo otherwise finds a customer by email and would put
/// one person's orgs on one customer, each seeing the others' invoices.
async function customerOf(org: Org, buyer: Buyer): Promise<string> {
  return withOrg(org.id, async (db) => {
    const row = await planRow(db, org.id);
    if (row?.dodoCustomerId) return row.dodoCustomerId;
    const customer = await dodo().customers.create({ email: buyer.email, name: buyer.name, metadata: { org: org.id } });
    await ensureFree(db, org.id, customer.customer_id);
    return customer.customer_id;
  });
}

/// A hosted checkout for one product, tagged with the org, the buyer and what
/// it buys.
async function checkout(org: Org, buyer: Buyer, productId: string, returnTo: string, metadata: Record<string, string> & { kind: Purpose }, amount?: number) {
  const session = await dodo().checkoutSessions.create({
    product_cart: [{ product_id: productId, quantity: 1, ...(amount !== undefined && { amount }) }],
    customer: { customer_id: await customerOf(org, buyer) },
    metadata: { org: org.id, user: buyer.userId, ...metadata },
    // Plans and credits are priced in dollars; left to Dodo, the buyer's
    // country picks the currency and the amounts stop meaning what they say.
    billing_currency: "USD",
    return_url: new URL(returnTo, buyer.origin).toString(),
  });
  if (!session.checkout_url) throw new Error("Dodo answered no checkout URL");
  return session.checkout_url;
}

/// Writes the subscription back as Dodo now has it, ahead of the webhook.
/// Dodo applies a plan change a moment after answering it, so `until` waits
/// up to 8s for the change to show, outside the lock; the write reads it
/// again under it. The webhook settles it either way.
async function resync(orgId: string, subscriptionId: string, until: (sub: Subscription) => boolean = () => true) {
  for (let i = 0; i < 8 && !until(await dodo().subscriptions.retrieve(subscriptionId)); i++) {
    await new Promise((r) => setTimeout(r, 1000));
  }
  await withOrg(orgId, (db) => syncSubscription(db, subscriptionId, orgId));
}

async function liveSubscription(row: PlanRow | null): Promise<Subscription | null> {
  if (!row?.dodoSubscriptionId) return null;
  const sub = await dodo().subscriptions.retrieve(row.dodoSubscriptionId);
  return ["active", "on_hold", "past_due"].includes(sub.status) ? sub : null;
}

/// Where Continue on the plan pick goes, having done what it can without the
/// buyer: a first paid plan is a Dodo checkout returning to `/plan/done`; an
/// upgrade is charged the prorated difference now and lands on `/plan/done`;
/// a downgrade waits for the renewal date and Free cancels at it, both back
/// to the org's Cloud page. Picking the plan the org is on undoes either.
/// `back` sends every outcome there instead, the app's checkouts: a payment
/// to `<back>/plan/<id>`, which thanks the buyer for it, anything else to
/// `back` itself. A path, not a query, since Dodo appends its own.
export async function checkoutUrl(org: Org, planId: PlanId, buyer: Buyer, back?: string): Promise<string> {
  const plan = planById(planId);
  if (!plan) throw new Error(`No plan ${planId}`);
  const cloudPage = back ?? `/app/${org.slug}/cloud`;
  const done = back ? `${back}/plan/${plan.id}` : `/plan/done?${new URLSearchParams({ org: org.slug, plan: plan.id })}`;
  const row = await planRow(pool, org.id);
  const sub = await liveSubscription(row);
  const current = planOf(row);

  if (!sub) {
    if (plan.price === 0) return cloudPage;
    const product = planProduct(plan.id);
    if (!product) throw new Error(`No Dodo product for ${plan.id}`);
    return checkout(org, buyer, product, done, { kind: "plan", plan: plan.id });
  }

  const subs = dodo().subscriptions;
  // Any pick replaces a downgrade still waiting.
  if (sub.scheduled_change) await subs.cancelChangePlan(sub.subscription_id);
  if (plan.price === 0) {
    await subs.update(sub.subscription_id, { cancel_at_next_billing_date: true });
  } else if (plan.id === current) {
    if (sub.cancel_at_next_billing_date) await subs.update(sub.subscription_id, { cancel_at_next_billing_date: false });
  } else {
    const product = planProduct(plan.id);
    if (!product) throw new Error(`No Dodo product for ${plan.id}`);
    if (sub.cancel_at_next_billing_date) await subs.update(sub.subscription_id, { cancel_at_next_billing_date: false });
    const upgrade = plan.price > (planById(current)?.price ?? 0);
    await subs.changePlan(sub.subscription_id, {
      product_id: product,
      quantity: 1,
      ...(upgrade
        ? { proration_billing_mode: "prorated_immediately", effective_at: "immediately", on_payment_failure: "prevent_change" }
        : // Dodo takes only this mode for a change at renewal, billing the new price from then.
          { proration_billing_mode: "full_immediately", effective_at: "next_billing_date" }),
    });
    await resync(org.id, sub.subscription_id, (s) => (upgrade ? s.product_id === product : !!s.scheduled_change));
    return upgrade ? done : cloudPage;
  }
  await resync(org.id, sub.subscription_id);
  return cloudPage;
}

/// Cancels the org's plan at its renewal date.
export async function cancelPlan(org: Org, buyer: Buyer): Promise<string> {
  return checkoutUrl(org, "free", buyer);
}

/// A checkout adding `dollars` of credit, back to the org's Cloud page or `back`.
export async function creditsUrl(org: Org, dollars: number, buyer: Buyer, back?: string): Promise<string> {
  if (!Number.isInteger(dollars) || dollars < CREDIT_MIN || dollars > CREDIT_MAX) {
    throw new Error(`Credits come in whole dollars from ${CREDIT_MIN} to ${CREDIT_MAX}`);
  }
  const product = creditsProduct();
  if (!product) throw new Error("No Dodo product for credits");
  const cents = dollars * 100;
  return checkout(org, buyer, product, back ?? `/app/${org.slug}/cloud`, { kind: "credits", cents: String(cents) }, cents);
}

/// The free trial's card check: $1 charged, refunded once the webhook lands,
/// and the trial credited then. Null where the org or the buyer can't take it.
export async function trialUrl(org: Org, buyer: Buyer): Promise<string | null> {
  const product = cardCheckProduct();
  if (!product || !(await trialOpen(pool, org.id, buyer.userId))) return null;
  return checkout(org, buyer, product, `/app/${org.slug}/cloud`, { kind: "card_check" });
}

/// Dodo's customer portal for the org's cards and invoices. Null before the
/// org has paid for anything.
export async function portalUrl(org: Org, buyer: Pick<Buyer, "origin">, back?: string): Promise<string | null> {
  const row = await planRow(pool, org.id);
  if (!row?.dodoCustomerId) return null;
  const session = await dodo().customers.customerPortal.create(row.dodoCustomerId, {
    return_url: new URL(back ?? `/app/${org.slug}/cloud`, buyer.origin).toString(),
  });
  return session.link;
}

