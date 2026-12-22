import { pool } from "../db.ts";
import { type Buyer, checkoutUrl, CREDIT_AMOUNTS, CREDIT_MAX, CREDIT_MIN, creditsUrl, paymentsOn, portalUrl } from "../billing.ts";
import { planById } from "../plans.ts";
import { botMachineOf, botOrg, BOT_SIZE } from "./machines.ts";
import { centsPerHour, paidPlan, periodOf, planOf, runsIn, spent } from "./meter.ts";
import { ProviderError } from "./provider.ts";

/// Cloud for bots as the app sees it (#1862): one machine a user's bots
/// share, on the Bots plan of the oldest org they own, bought and topped up
/// from the app. Hours are the plan's included dollars and the credit balance
/// at the bot machine's rate, which is what the meter spends them at.

/// Where every checkout the app opens comes back to.
const DONE = "/cloud/done";

const num = (v: unknown) => (v === null || v === undefined ? 0 : Number(v));
const refused = (status: number, code: string, message: string) => new ProviderError(status, code, message);

export async function botsAccount(userId: string) {
  const org = await botOrg(userId);
  const plan = await planOf(pool, org?.id ?? "");
  const rate = centsPerHour(BOT_SIZE);
  const bots = planById("bots")!;
  const base = {
    payments: paymentsOn(),
    priceCents: bots.price * 100,
    includedHours: Math.round((bots.cloud * 100) / rate),
    centsPerHour: rate,
    creditDollars: CREDIT_AMOUNTS,
  };
  if (!org) return { ...base, org: null, plan: null, hours: null, machine: null };
  const { from, to } = periodOf(plan);
  const now = Date.now();
  const used = spent(await runsIn(pool, org.id, from, to), from.getTime(), to.getTime(), now).cents;
  const balance = num((await pool.query(`select sum("amountCents") as c from cloud_credit where "organizationId" = $1`, [org.id])).rows[0].c);
  const paid = paidPlan(plan);
  const included = paid ? num(plan.includedCents) : 0;
  const machine = await botMachineOf(userId);
  const row = paid
    ? await pool.query<{ cancelAtPeriodEnd: boolean | null }>(`select "cancelAtPeriodEnd" from cloud_plan where "organizationId" = $1`, [org.id])
    : null;
  return {
    ...base,
    org: { id: org.id, name: org.name, slug: org.slug },
    plan: paid
      ? {
          name: planById(plan.plan)?.name ?? plan.plan,
          status: plan.status,
          periodEnd: plan.periodEnd.toISOString(),
          ends: !!row?.rows[0]?.cancelAtPeriodEnd,
        }
      : null,
    hours: {
      used: used / rate,
      included: included / rate,
      // Credit left once this period's use past the plan comes out of it.
      extra: Math.max(0, balance - Math.max(0, used - included)) / rate,
    },
    machine: machine ? { id: machine.id } : null,
  };
}

async function buyerOf(userId: string, origin: string): Promise<Buyer> {
  const { rows } = await pool.query<{ email: string; name: string }>(`select email, name from "user" where id = $1`, [userId]);
  if (!rows[0]) throw refused(401, "unauthorized", "Sign in again.");
  return { userId, email: rows[0].email, name: rows[0].name, origin };
}

async function ownOrg(userId: string) {
  if (!paymentsOn()) throw refused(503, "payments_off", "Payments are unavailable right now.");
  const org = await botOrg(userId);
  if (!org) throw refused(403, "no_org", "You own no organization to bill Cloud to.");
  return org;
}

/// The Bots plan's checkout, or where it already lands: a plan held already
/// covers bots, and Bots set to end is renewed instead.
export async function botsCheckout(userId: string, origin: string) {
  const org = await ownOrg(userId);
  const plan = await planOf(pool, org.id);
  if (paidPlan(plan) && plan.plan !== "bots") return { url: null };
  return { url: await checkoutUrl(org, "bots", await buyerOf(userId, origin), DONE) };
}

/// A checkout for more hours: credit, spent at the bot machine's rate once
/// the plan's hours are used.
export async function botsCredits(userId: string, origin: string, body: unknown) {
  const dollars = Number((body as { dollars?: unknown } | null)?.dollars);
  if (!Number.isInteger(dollars) || dollars < CREDIT_MIN || dollars > CREDIT_MAX) {
    throw refused(400, "invalid_amount", `Hours come in whole dollars from $${CREDIT_MIN} to $${CREDIT_MAX}.`);
  }
  const org = await ownOrg(userId);
  return { url: await creditsUrl(org, dollars, await buyerOf(userId, origin), `${DONE}/credits/${dollars}`) };
}

/// Dodo's portal, where the plan is canceled and cards changed.
export async function botsManage(userId: string, origin: string) {
  const org = await ownOrg(userId);
  return { url: await portalUrl(org, { origin }, DONE) };
}
