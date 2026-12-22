import type { Dispute } from "dodopayments/resources/disputes";
import type { Payment } from "dodopayments/resources/payments";
import type { Refund } from "dodopayments/resources/refunds";
import type { UnwrapWebhookEvent } from "dodopayments/resources/webhooks";

import { pool } from "../db.ts";
import { dodo } from "./dodo.ts";
import { credit, type Db, ensureFree, syncSubscription, TRIAL_CENTS, trialOpen, withOrg } from "./ledger.ts";

/// Applies Dodo's webhooks to an org's billing rows. Each is applied once, in
/// one transaction with its `billing_event` row, under the org's lock, so a
/// redelivery or two events racing for one org change nothing twice. Plain
/// Node, so tests load it without Next.

/// What a checkout sold, on its metadata as `kind`.
export type Purpose = "plan" | "credits" | "card_check";

/// Dodo's id for the object an event is about.
type Data = {
  metadata?: Record<string, string>;
  subscription_id?: string;
  payment_id?: string;
  refund_id?: string;
  dispute_id?: string;
  customer?: { customer_id: string };
};

const objectId = (d: Data) => d.subscription_id ?? d.dispute_id ?? d.refund_id ?? d.payment_id ?? null;

/// Credits a top-up by what was actually paid: what we priced it at, never
/// more than the pre-tax amount Dodo charged, in dollars only.
async function applyTopup(db: Db, p: Payment, orgId: string) {
  const priced = Number(p.metadata.cents);
  if (!Number.isInteger(priced) || priced <= 0) throw new Error(`Payment ${p.payment_id} carries no credit amount`);
  if (p.currency !== "USD") {
    // Checkouts pin USD; anything else was not one of ours to credit.
    console.error("billing: top-up not in USD", p.payment_id, p.currency);
    return;
  }
  // `tax` is on the wire though the SDK's type leaves it out.
  const paid = p.total_amount - ((p as Payment & { tax?: number | null }).tax ?? 0);
  await ensureFree(db, orgId, p.customer.customer_id);
  await credit(db, orgId, Math.min(priced, paid), "topup", p.payment_id);
}

async function applyPayment(db: Db, p: Payment, orgId: string) {
  const purpose = p.metadata.kind as Purpose | undefined;
  if (purpose === "credits") await applyTopup(db, p, orgId);
  else if (purpose === "card_check") {
    const userId = typeof p.metadata.user === "string" ? p.metadata.user : null;
    if (!(await trialOpen(db, orgId, userId))) return;
    await ensureFree(db, orgId, p.customer.customer_id);
    await credit(db, orgId, TRIAL_CENTS, "trial", p.payment_id, { userId });
  }
}

/// Takes back a refunded or lost share of a top-up: the share of the payment
/// it covers (Dodo's amounts include tax, the credit doesn't), never more
/// than the top-up has left after earlier refunds. The card check's own
/// refund leaves the trial alone, since only top-ups are found.
async function takeBack(db: Db, orgId: string, paymentId: string, total: number, amount: number, key: string, note: string) {
  const { rows } = await db.query<{ bought: string; back: string }>(
    `select coalesce(sum("amountCents") filter (where "paymentId" = $1 and kind = 'topup'), 0) as bought,
            coalesce(-sum("amountCents") filter (where "refundOf" = $1), 0) as back
       from cloud_credit where "paymentId" = $1 or "refundOf" = $1`,
    [paymentId],
  );
  const bought = Number(rows[0]?.bought ?? 0);
  if (!bought) return;
  const share = total > 0 ? Math.round((bought * amount) / total) : bought;
  const cents = Math.min(share, bought - Number(rows[0].back));
  if (cents > 0) await credit(db, orgId, -cents, "refund", key, { refundOf: paymentId, note });
}

/// The org an event is about: the id our checkout put on it, else the row
/// holding its subscription, top-up or customer.
async function orgOf(event: UnwrapWebhookEvent): Promise<string | null> {
  const data = event.data as Data;
  if (data.metadata?.org) {
    // An org deleted since it paid would fail every retry on its foreign key.
    const { rowCount } = await pool.query(`select 1 from organization where id = $1`, [data.metadata.org]);
    return rowCount ? data.metadata.org : null;
  }
  const lookups: [string, string | undefined][] = [
    [`select "organizationId" from cloud_plan where "dodoSubscriptionId" = $1`, data.subscription_id],
    [`select "organizationId" from cloud_credit where "paymentId" = $1`, data.payment_id],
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
async function refundCardCheck(paymentId: string) {
  const fresh = await dodo().payments.retrieve(paymentId);
  if (fresh.refunds.length > 0) return;
  await dodo().refunds.create({ payment_id: paymentId, reason: "Card check for the Dray Cloud trial" });
}

export type Applied = "applied" | "duplicate" | "ignored";

const LOST = new Set(["dispute.lost", "dispute.accepted"]);

/// Applies one verified webhook. `id` is its `webhook-id` header, which a
/// redelivery repeats.
export async function applyWebhook(id: string, event: UnwrapWebhookEvent): Promise<Applied> {
  const data = event.data as Data;
  const cardCheck = event.type === "payment.succeeded" && data.metadata?.kind === "card_check";
  const seen = await pool.query(`select 1 from billing_event where id = $1`, [id]);
  let applied: Applied = "duplicate";
  if (!seen.rowCount) {
    const orgId = await orgOf(event);
    // A refund's or dispute's share needs its payment's total, read before
    // the lock rather than under it.
    const takesBack = event.type === "refund.succeeded" || LOST.has(event.type);
    const total = takesBack && data.payment_id ? (await dodo().payments.retrieve(data.payment_id)).total_amount : 0;

    const apply = async (db: Db): Promise<Applied> => {
      const fresh = await db.query(
        `insert into billing_event (id, type, "organizationId", "objectId") values ($1, $2, $3, $4) on conflict (id) do nothing`,
        [id, event.type, orgId, objectId(data)],
      );
      if (!fresh.rowCount) return "duplicate";
      if (!orgId) return "ignored";
      if (event.type.startsWith("subscription.")) await syncSubscription(db, data.subscription_id!, orgId);
      else if (event.type === "payment.succeeded") await applyPayment(db, event.data as Payment, orgId);
      else if (event.type === "refund.succeeded") {
        const r = event.data as Refund;
        await takeBack(db, orgId, r.payment_id, total, r.amount ?? total, r.refund_id, "refund");
      } else if (LOST.has(event.type)) {
        const d = event.data as Dispute;
        await takeBack(db, orgId, d.payment_id, total, total, d.dispute_id, `dispute ${d.dispute_status}`);
      } else return "ignored";
      return "applied";
    };
    // An event for no org of ours is still recorded, so it is not looked up again.
    applied = await (orgId ? withOrg(orgId, apply) : withOrg(`event:${id}`, apply));
  }

  // The trial is granted on the charge and the refund follows, on every
  // delivery: Dodo refunds from its balance, which a fresh payment may not
  // have reached (409, "Insufficient funds in wallet"), and a crash between
  // the grant and the refund leaves only a redelivery to finish it. A failure
  // answers 500, so Dodo delivers again.
  if (cardCheck) await refundCardCheck(data.payment_id!);
  return applied;
}
