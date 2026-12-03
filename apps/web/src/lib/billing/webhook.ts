import { randomUUID } from "node:crypto";

import type { Payment } from "dodopayments/resources/payments";
import type { Refund } from "dodopayments/resources/refunds";
import type { Subscription } from "dodopayments/resources/subscriptions";
import type { UnwrapWebhookEvent } from "dodopayments/resources/webhooks";
import type { PoolClient } from "pg";

import { pool } from "../db.ts";
import { MACHINES, planById } from "../plans.ts";
import { dodo, productPlan } from "./dodo.ts";

/// Keeps `cloud_plan` and `cloud_credit` in step with Dodo. Each webhook is
/// applied once, in one transaction with its `billing_event` row, under a
/// lock on the org, so a redelivery or two events racing for one org change
/// nothing twice. Plain Node, so tests load it without Next.

type Db = Pick<PoolClient, "query">;

/// What a free trial's card check grants, once per org.
export const TRIAL_CENTS = 500;

/// `kind` on every checkout's metadata says what the payment was for.
export type Kind = "plan" | "credits" | "card_check";

const DEFAULT_RATE = Math.round((MACHINES.find((m) => m.isDefault) ?? MACHINES[0]).perHour * 100);

/// The current UTC month: a Free org's period, having no billing date.
export function month(now = new Date()) {
  return {
    from: new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), 1)),
    to: new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth() + 1, 1)),
  };
}

/// Runs `fn` in a transaction holding the org's billing lock.
export async function withOrg<T>(orgId: string, fn: (db: Db) => Promise<T>): Promise<T> {
  const client = await pool.connect();
  try {
    await client.query("begin");
    await client.query(`select pg_advisory_xact_lock(hashtext($1))`, [`billing:${orgId}`]);
    const out = await fn(client);
    await client.query("commit");
    return out;
  } catch (e) {
    await client.query("rollback").catch(() => {});
    throw e;
  } finally {
    client.release();
  }
}

type PlanRow = { id: string; plan: string; dodoCustomerId: string | null; dodoSubscriptionId: string | null };

const planRow = async (db: Db, orgId: string) =>
  (await db.query<PlanRow>(`select id, plan, "dodoCustomerId", "dodoSubscriptionId" from cloud_plan where "organizationId" = $1`, [orgId]))
    .rows[0] ?? null;

/// Gives an org with no plan row a Free one, so Cloud turns on for credit it
/// paid for, and keeps the Dodo customer it paid as.
async function ensureFree(db: Db, orgId: string, customerId: string | null) {
  const { from, to } = month();
  await db.query(
    `insert into cloud_plan (id, "organizationId", plan, "priceCents", "includedCents", "centsPerHour", "periodStart", "periodEnd", status, "dodoCustomerId", "cancelAtPeriodEnd")
     values ($1, $2, 'free', 0, 0, $3, $4, $5, 'active', $6, false)
     on conflict ("organizationId") do update set "dodoCustomerId" = coalesce(cloud_plan."dodoCustomerId", excluded."dodoCustomerId")`,
    [randomUUID(), orgId, DEFAULT_RATE, from, to, customerId],
  );
}

const LIVE: Record<string, "active" | "past_due"> = { active: "active", on_hold: "past_due", past_due: "past_due" };
const ENDED = new Set(["cancelled", "expired", "failed"]);

/// Writes a subscription's current state onto its org's plan row. Takes the
/// subscription as Dodo has it now, never as an event carried it, so events
/// arriving out of order still leave the newest state.
export async function syncSubscription(db: Db, sub: Subscription, orgId: string) {
  const row = await planRow(db, orgId);
  const ours = row?.dodoSubscriptionId === sub.subscription_id;
  const status = LIVE[sub.status];

  if (ENDED.has(sub.status)) {
    // An old subscription ending after a new one started changes nothing.
    if (!ours) return;
    const { from, to } = month();
    await db.query(
      `update cloud_plan set plan = 'free', "priceCents" = 0, "includedCents" = 0, "periodStart" = $2, "periodEnd" = $3,
         status = 'active', "dodoSubscriptionId" = null, "cancelAtPeriodEnd" = false, "nextPlan" = null, "updatedAt" = now()
       where "organizationId" = $1`,
      [orgId, from, to],
    );
    return;
  }
  // `pending` hasn't been paid; a subscription that isn't the org's only
  // takes over by becoming active.
  if (!status || (!ours && row?.dodoSubscriptionId && sub.status !== "active")) return;

  const plan = planById(productPlan(sub.product_id));
  if (!plan) throw new Error(`Subscription ${sub.subscription_id} sells ${sub.product_id}, which is no plan`);
  const next = sub.scheduled_change ? productPlan(sub.scheduled_change.product_id) : null;
  await db.query(
    `insert into cloud_plan (id, "organizationId", plan, "priceCents", "includedCents", "centsPerHour", "periodStart", "periodEnd", status,
       "dodoCustomerId", "dodoSubscriptionId", "cancelAtPeriodEnd", "nextPlan")
     values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
     on conflict ("organizationId") do update set plan = excluded.plan, "priceCents" = excluded."priceCents",
       "includedCents" = excluded."includedCents", "periodStart" = excluded."periodStart", "periodEnd" = excluded."periodEnd",
       status = excluded.status, "dodoCustomerId" = coalesce(cloud_plan."dodoCustomerId", excluded."dodoCustomerId"),
       "dodoSubscriptionId" = excluded."dodoSubscriptionId", "cancelAtPeriodEnd" = excluded."cancelAtPeriodEnd",
       "nextPlan" = excluded."nextPlan", "updatedAt" = now()`,
    [
      randomUUID(),
      orgId,
      plan.id,
      // The plan's own dollars: Dodo's amount is in whatever currency it billed.
      plan.price * 100,
      plan.cloud * 100,
      DEFAULT_RATE,
      new Date(sub.previous_billing_date),
      new Date(sub.next_billing_date),
      status,
      sub.customer.customer_id,
      sub.subscription_id,
      sub.cancel_at_next_billing_date,
      next,
    ],
  );
}

/// Adds a ledger row unless that payment or refund already made one.
async function credit(db: Db, orgId: string, cents: number, reason: string, paymentId: string) {
  await db.query(
    `insert into cloud_credit (id, "organizationId", "amountCents", reason, "paymentId") values ($1, $2, $3, $4, $5)
     on conflict ("paymentId") do nothing`,
    [randomUUID(), orgId, cents, reason, paymentId],
  );
}

/// Whether the org may still take the free trial: on Free, and never granted one.
export async function trialOpen(db: Db, orgId: string): Promise<boolean> {
  const row = await planRow(db, orgId);
  if (row && row.plan !== "free") return false;
  const { rowCount } = await db.query(`select 1 from cloud_credit where "organizationId" = $1 and reason = 'trial'`, [orgId]);
  return !rowCount;
}

async function applyPayment(db: Db, p: Payment, orgId: string) {
  const kind = p.metadata.kind as Kind | undefined;
  if (kind === "credits") {
    // What we priced the checkout at, before any tax Dodo added on top.
    const cents = Number(p.metadata.cents);
    if (!Number.isInteger(cents) || cents <= 0) throw new Error(`Payment ${p.payment_id} carries no credit amount`);
    await ensureFree(db, orgId, p.customer.customer_id);
    await credit(db, orgId, cents, "credits", p.payment_id);
  } else if (kind === "card_check") {
    if (!(await trialOpen(db, orgId))) return;
    await ensureFree(db, orgId, p.customer.customer_id);
    await credit(db, orgId, TRIAL_CENTS, "trial", p.payment_id);
  }
}

/// A refund of bought credit takes it back out, never more than was bought.
/// The card check's own refund leaves the trial alone.
async function applyRefund(db: Db, r: Refund, orgId: string) {
  const { rows } = await db.query<{ amountCents: number }>(
    `select "amountCents" from cloud_credit where "paymentId" = $1 and reason = 'credits'`,
    [r.payment_id],
  );
  if (!rows[0]) return;
  const cents = Math.min(Number(rows[0].amountCents), r.amount ?? Number(rows[0].amountCents));
  await credit(db, orgId, -cents, "refund", r.refund_id);
}

/// The org an event is about: the id our checkout put on it, else the plan
/// row holding its subscription, credit or customer.
async function orgOf(event: UnwrapWebhookEvent): Promise<string | null> {
  const data = event.data as { metadata?: Record<string, string>; subscription_id?: string; payment_id?: string; customer?: { customer_id: string } };
  if (data.metadata?.org) {
    // An org deleted since it paid would fail every retry on its foreign key.
    const { rowCount } = await pool.query(`select 1 from organization where id = $1`, [data.metadata.org]);
    return rowCount ? data.metadata.org : null;
  }
  const lookups: [string, string | undefined][] = [
    [`select "organizationId" from cloud_plan where "dodoSubscriptionId" = $1`, data.subscription_id],
    [`select "organizationId" from cloud_credit where "paymentId" = $1`, event.type.startsWith("refund.") ? data.payment_id : undefined],
    [`select "organizationId" from cloud_plan where "dodoCustomerId" = $1`, data.customer?.customer_id],
  ];
  for (const [sql, value] of lookups) {
    if (!value) continue;
    const { rows } = await pool.query<{ organizationId: string }>(sql, [value]);
    if (rows[0]) return rows[0].organizationId;
  }
  return null;
}

/// Refunds the card check's $1 unless that payment was refunded already.
async function refundCardCheck(p: Payment) {
  const fresh = await dodo().payments.retrieve(p.payment_id);
  if (fresh.refunds.length > 0) return;
  await dodo().refunds.create({ payment_id: p.payment_id, reason: "Card check for the Dray Cloud trial" });
}

export type Applied = "applied" | "duplicate" | "ignored";

/// Applies one verified webhook. `id` is its `webhook-id` header, which a
/// redelivery repeats.
export async function applyWebhook(id: string, event: UnwrapWebhookEvent): Promise<Applied> {
  const seen = await pool.query(`select 1 from billing_event where id = $1`, [id]);
  if (seen.rowCount) return "duplicate";

  const orgId = await orgOf(event);
  let sub: Subscription | null = null;
  if (event.type.startsWith("subscription.")) {
    sub = await dodo().subscriptions.retrieve((event.data as Subscription).subscription_id);
  }
  const apply = async (db: Db) => {
    const fresh = await db.query(`insert into billing_event (id, type) values ($1, $2) on conflict (id) do nothing`, [id, event.type]);
    if (!fresh.rowCount) return "duplicate" as const;
    if (!orgId) return "ignored" as const;
    if (sub) await syncSubscription(db, sub, orgId);
    else if (event.type === "payment.succeeded") await applyPayment(db, event.data, orgId);
    else if (event.type === "refund.succeeded") await applyRefund(db, event.data, orgId);
    else return "ignored" as const;
    return "applied" as const;
  };
  // An event for no org of ours is still recorded, so it is not looked up again.
  const applied = await (orgId ? withOrg(orgId, apply) : withOrg(`event:${id}`, apply));

  // The trial is granted on the charge, and the refund follows it. Dodo
  // refunds from its balance, which a fresh payment may not have reached yet
  // (409, "Insufficient funds in wallet"), so a failed refund forgets the
  // event: Dodo's retry refunds again, and the grant, keyed on the payment,
  // stays one.
  if (applied === "applied" && event.type === "payment.succeeded" && event.data.metadata.kind === "card_check") {
    try {
      await refundCardCheck(event.data);
    } catch (e) {
      await pool.query(`delete from billing_event where id = $1`, [id]);
      throw e;
    }
  }
  return applied;
}
