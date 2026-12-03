import { randomUUID } from "node:crypto";

import type { Subscription } from "dodopayments/resources/subscriptions";
import type { PoolClient } from "pg";

import { pool } from "../db.ts";
import { MACHINES, planById, type PlanId } from "../plans.ts";
import { dodo, productPlan } from "./dodo.ts";

/// An org's billing rows: its plan, its periods and its credit ledger. Every
/// write runs under `withOrg`, so a webhook, a checkout and a page read never
/// interleave for one org. Plain Node, so tests load it without Next.

export type Db = Pick<PoolClient, "query">;

/// What a free trial's card check grants, once per org and once per user.
export const TRIAL_CENTS = 500;

/// A credit row's kind, as the database's check constraint holds it.
export type CreditKind = "topup" | "trial" | "usage" | "refund" | "grant" | "adjustment";

const DEFAULT_MICROS = Math.round((MACHINES.find((m) => m.isDefault) ?? MACHINES[0]).perHour * 1_000_000);

/// The UTC month holding `now`: a Free org's period, having no billing date.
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

export type PlanRow = {
  plan: string;
  status: string;
  includedCents: number;
  periodStart: Date;
  periodEnd: Date;
  dodoCustomerId: string | null;
  dodoSubscriptionId: string | null;
  cancelAtPeriodEnd: boolean | null;
  nextPlan: string | null;
};

export async function planRow(db: Db, orgId: string): Promise<PlanRow | null> {
  const { rows } = await db.query<PlanRow>(
    `select plan, status, "includedCents", "periodStart", "periodEnd", "dodoCustomerId", "dodoSubscriptionId", "cancelAtPeriodEnd", "nextPlan"
       from cloud_plan where "organizationId" = $1`,
    [orgId],
  );
  return rows[0] ?? null;
}

/// What the org's machines cost between two times, each run clipped to them,
/// at the rate it started on.
async function usedCents(db: Db, orgId: string, from: Date, to: Date): Promise<number> {
  const { rows } = await db.query<{ cents: string | null }>(
    `select sum(extract(epoch from (least(coalesce("endedAt", now()), $3) - greatest("startedAt", $2))) / 3600 * "perHourCents") as cents
       from machine_run where "organizationId" = $1 and "startedAt" < $3 and coalesce("endedAt", now()) > $2`,
    [orgId, from, to],
  );
  return Math.round(Number(rows[0]?.cents ?? 0));
}

/// Opens the org's period from `from`, unless one already starts there.
async function openPeriod(db: Db, orgId: string, from: Date, to: Date, plan: string, includedCents: number) {
  await db.query(
    `insert into cloud_period (id, "organizationId", "periodStart", "periodEnd", plan, "includedCents")
     values ($1, $2, $3, $4, $5, $6) on conflict ("organizationId", "periodStart") do nothing`,
    [randomUUID(), orgId, from, to, plan, includedCents],
  );
}

/// Closes the period the plan row holds, ending it at `end`: records what it
/// used and debits what went past what it included. The period row carries
/// the close, so a retry finds it closed and debits nothing twice.
async function closePeriod(db: Db, orgId: string, row: PlanRow, end: Date) {
  await openPeriod(db, orgId, row.periodStart, row.periodEnd, row.plan, Number(row.includedCents));
  const used = await usedCents(db, orgId, row.periodStart, end);
  const { rows } = await db.query<{ id: string }>(
    `update cloud_period set "periodEnd" = $3, "usedCents" = $4, "closedAt" = now()
      where "organizationId" = $1 and "periodStart" = $2 and "closedAt" is null returning id`,
    [orgId, row.periodStart, end, used],
  );
  const over = used - Number(row.includedCents);
  if (rows[0] && over > 0) {
    await db.query(
      `insert into cloud_credit (id, "organizationId", "amountCents", kind, "periodId") values ($1, $2, $3, 'usage', $4)`,
      [randomUUID(), orgId, -over, rows[0].id],
    );
  }
}

/// Moves a Free org's month on once it has ended, closing the old one. Paid
/// periods move with Dodo's renewals in `syncSubscription`; nothing renews a
/// Free one, so whoever reads it next does.
export async function rollFree(db: Db, orgId: string, now = new Date()) {
  const row = await planRow(db, orgId);
  if (!row || row.dodoSubscriptionId || row.periodEnd > now) return;
  const { from, to } = month(now);
  await closePeriod(db, orgId, row, from);
  await db.query(`update cloud_plan set "periodStart" = $2, "periodEnd" = $3, "updatedAt" = now() where "organizationId" = $1`, [orgId, from, to]);
  await openPeriod(db, orgId, from, to, row.plan, Number(row.includedCents));
}

/// Gives an org with no plan row a Free one holding its Dodo customer, or
/// fills the customer in on a row without one.
export async function ensureFree(db: Db, orgId: string, customerId: string | null) {
  const { from, to } = month();
  const { rowCount } = await db.query(
    `insert into cloud_plan (id, "organizationId", plan, "priceCents", "includedCents", "microsPerHour", "periodStart", "periodEnd", status, "dodoCustomerId", "cancelAtPeriodEnd")
     values ($1, $2, 'free', 0, 0, $3, $4, $5, 'active', $6, false)
     on conflict ("organizationId") do nothing`,
    [randomUUID(), orgId, DEFAULT_MICROS, from, to, customerId],
  );
  if (rowCount) await openPeriod(db, orgId, from, to, "free", 0);
  else if (customerId) {
    await db.query(`update cloud_plan set "dodoCustomerId" = $2 where "organizationId" = $1 and "dodoCustomerId" is null`, [orgId, customerId]);
  }
}

const LIVE: Record<string, "active" | "past_due"> = { active: "active", on_hold: "past_due", past_due: "past_due" };
const ENDED = new Set(["cancelled", "expired", "failed"]);

/// Reads the subscription from Dodo and writes it onto its org's plan row,
/// inside the org's lock, so two events for one org can't each write what
/// they read before the other. Never the event's own copy: events arrive out
/// of order. A renewal or a plan change that restarts the cycle closes the
/// period it ends.
export async function syncSubscription(db: Db, subscriptionId: string, orgId: string) {
  const sub = await dodo().subscriptions.retrieve(subscriptionId);
  const row = await planRow(db, orgId);
  const ours = row?.dodoSubscriptionId === sub.subscription_id;
  const status = LIVE[sub.status];
  const now = new Date();

  if (ENDED.has(sub.status)) {
    // An old subscription ending after a new one started changes nothing.
    if (!ours || !row) return;
    const end = now < row.periodEnd ? now : row.periodEnd;
    await closePeriod(db, orgId, row, end);
    const { to } = month(now);
    await db.query(
      `update cloud_plan set plan = 'free', "priceCents" = 0, "includedCents" = 0, "periodStart" = $2, "periodEnd" = $3,
         status = 'active', "dodoSubscriptionId" = null, "cancelAtPeriodEnd" = false, "nextPlan" = null, "updatedAt" = now()
       where "organizationId" = $1`,
      [orgId, end, to],
    );
    await openPeriod(db, orgId, end, to, "free", 0);
    return;
  }
  // `pending` hasn't been paid; a subscription that isn't the org's takes
  // over only by becoming active.
  if (!status || (!ours && row?.dodoSubscriptionId && sub.status !== "active")) return;
  if (!ours && row?.dodoSubscriptionId) {
    // A second subscription took over, from a second checkout or the portal:
    // the first would keep billing for a plan the org no longer reads.
    await dodo().subscriptions.update(row.dodoSubscriptionId, { status: "cancelled" });
  }

  const plan = planById(productPlan(sub.product_id));
  if (!plan) throw new Error(`Subscription ${sub.subscription_id} sells ${sub.product_id}, which is no plan`);
  const start = new Date(sub.previous_billing_date);
  const end = new Date(sub.next_billing_date);
  if (row && row.periodStart.getTime() !== start.getTime()) await closePeriod(db, orgId, row, start < row.periodEnd ? start : row.periodEnd);
  const next = sub.scheduled_change ? productPlan(sub.scheduled_change.product_id) : null;
  await db.query(
    `insert into cloud_plan (id, "organizationId", plan, "priceCents", "includedCents", "microsPerHour", "periodStart", "periodEnd", status,
       "dodoCustomerId", "dodoSubscriptionId", "cancelAtPeriodEnd", "nextPlan")
     values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
     on conflict ("organizationId") do update set plan = excluded.plan, "priceCents" = excluded."priceCents",
       "includedCents" = excluded."includedCents", "periodStart" = excluded."periodStart", "periodEnd" = excluded."periodEnd",
       status = excluded.status, "dodoCustomerId" = excluded."dodoCustomerId",
       "dodoSubscriptionId" = excluded."dodoSubscriptionId", "cancelAtPeriodEnd" = excluded."cancelAtPeriodEnd",
       "nextPlan" = excluded."nextPlan", "updatedAt" = now()`,
    [
      randomUUID(),
      orgId,
      plan.id,
      // The plan's own dollars: Dodo's amount is in whatever currency it billed.
      plan.price * 100,
      plan.cloud * 100,
      DEFAULT_MICROS,
      start,
      end,
      status,
      // The live subscription's customer, so the portal opens on what bills.
      sub.customer.customer_id,
      sub.subscription_id,
      sub.cancel_at_next_billing_date,
      next,
    ],
  );
  await openPeriod(db, orgId, start, end, plan.id, plan.cloud * 100);
}

/// Adds a ledger row unless its Dodo object already made one.
export async function credit(
  db: Db,
  orgId: string,
  cents: number,
  kind: CreditKind,
  paymentId: string,
  extra: { refundOf?: string; userId?: string | null; note?: string } = {},
): Promise<boolean> {
  const { rowCount } = await db.query(
    `insert into cloud_credit (id, "organizationId", "amountCents", kind, "paymentId", "refundOf", "userId", note)
     values ($1, $2, $3, $4, $5, $6, $7, $8) on conflict do nothing`,
    [randomUUID(), orgId, cents, kind, paymentId, extra.refundOf ?? null, extra.userId ?? null, extra.note ?? null],
  );
  return !!rowCount;
}

/// Whether the trial is still open: the org on Free and never trialled, and
/// the user never trialled in any org, since orgs are free to make.
export async function trialOpen(db: Db, orgId: string, userId: string | null): Promise<boolean> {
  const row = await planRow(db, orgId);
  if (row && row.plan !== "free") return false;
  const { rowCount } = await db.query(
    `select 1 from cloud_credit where kind = 'trial' and ("organizationId" = $1 or "userId" = $2)`,
    [orgId, userId],
  );
  return !rowCount;
}

/// The plan an org reads as: none, canceled or unknown read as Free.
export const planOf = (row: { plan: string; status: string } | null | undefined): PlanId =>
  (row && row.status !== "canceled" && planById(row.plan)?.id) || "free";
