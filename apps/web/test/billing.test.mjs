import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHmac, randomBytes } from "node:crypto";
import { after, before, describe, test } from "node:test";
import pg from "pg";
import { fakeDodo } from "./fake-dodo.mjs";
import { nextDev } from "./next-dev.mjs";

/// Dodo's webhooks under a real `next dev` against a fake Dodo: signatures,
/// credits, the trial's card check, a subscription's life and its periods,
/// refunds and disputes, and a redelivery changing nothing. Needs a scratch Postgres it may migrate and
/// write to: `TEST_DATABASE_URL=postgres://… pnpm test`.

const DB = process.env.TEST_DATABASE_URL;
const AUTH_SECRET = "auth-secret-auth-secret-auth-secret";
const KEY = randomBytes(24);
const SECRET = `whsec_${KEY.toString("base64")}`;
const PRODUCTS = { starter: "pdt_starter", pro: "pdt_pro" };

describe("billing webhooks", { skip: !DB && "set TEST_DATABASE_URL to a scratch Postgres" }, () => {
  const tag = randomBytes(4).toString("hex");
  const ORG = `org-${tag}`;
  const TRIAL_ORG = `org2-${tag}`;
  const SHORT_ORG = `org3-${tag}`;
  const PERIOD_ORG = `org4-${tag}`;
  const SECOND_ORG = `org5-${tag}`;
  const ORGS = [ORG, TRIAL_ORG, SHORT_ORG, PERIOD_ORG, SECOND_ORG];
  const USER = `user-${tag}`;
  let app, db, dodo;
  let n = 0;

  async function post(event, { id = `msg_${tag}_${++n}`, secret = KEY, failing = false } = {}) {
    const body = JSON.stringify({ business_id: "bus_1", timestamp: new Date().toISOString(), ...event });
    const ts = Math.floor(Date.now() / 1000);
    const sig = createHmac("sha256", secret).update(`${id}.${ts}.${body}`).digest("base64");
    const res = await fetch(`${app.base}/api/billing/dodo`, {
      method: "POST",
      headers: { "webhook-id": id, "webhook-timestamp": String(ts), "webhook-signature": `v1,${sig}`, "Content-Type": "application/json" },
      body,
    });
    if (res.status >= 500 && !failing) assert.fail(`${res.status}\n${app.log().slice(-3000)}`);
    return { status: res.status, json: await res.json().catch(() => null), id };
  }

  const payment = (id, org, metadata, total = 0, tax = 0, currency = "USD") => {
    const p = { payment_id: id, total_amount: total, tax, currency, metadata: { org, ...metadata }, customer: { customer_id: `cus_${org}`, email: "a@b.c", name: "A" }, refunds: [], subscription_ids: [] };
    dodo.payments.set(id, p);
    return p;
  };

  const subscription = (id, org, fields) => {
    const sub = {
      subscription_id: id,
      status: "active",
      product_id: PRODUCTS.pro,
      recurring_pre_tax_amount: 10000,
      previous_billing_date: "2026-12-03T00:00:00Z",
      next_billing_date: "2027-01-03T00:00:00Z",
      cancel_at_next_billing_date: false,
      scheduled_change: null,
      customer: { customer_id: `cus_${org}`, email: "a@b.c", name: "A" },
      metadata: { org, kind: "plan" },
      ...fields,
    };
    dodo.subscriptions.set(id, sub);
    return sub;
  };

  const balance = async (org) => Number((await db.query(`select coalesce(sum("amountCents"), 0) as c from cloud_credit where "organizationId" = $1`, [org])).rows[0].c);
  const plan = async (org) => (await db.query(`select * from cloud_plan where "organizationId" = $1`, [org])).rows[0];

  before(async () => {
    const migrate = spawnSync("node_modules/.bin/auth", ["migrate", "--config", "src/lib/auth.ts", "-y"], {
      cwd: new URL("..", import.meta.url),
      env: { ...process.env, DATABASE_URL: DB, BETTER_AUTH_SECRET: AUTH_SECRET },
      encoding: "utf8",
    });
    assert.equal(migrate.status, 0, migrate.stdout + migrate.stderr);
    db = new pg.Client({ connectionString: DB });
    await db.connect();
    for (const id of ORGS) {
      await db.query(`insert into organization (id, name, slug, "createdAt") values ($1, $1, $1, now())`, [id]);
    }
    await db.query(`insert into "user" (id, name, email, "emailVerified", "createdAt", "updatedAt") values ($1, 'T', $2, true, now(), now())`, [USER, `${USER}@example.com`]);
    dodo = await fakeDodo();
    app = await nextDev("/api/billing/dodo", {
      DATABASE_URL: DB,
      BETTER_AUTH_SECRET: AUTH_SECRET,
      DODO_PAYMENTS_API_KEY: "test-key",
      DODO_PAYMENTS_BASE_URL: dodo.url,
      DODO_WEBHOOK_SECRET: SECRET,
      DODO_PRODUCT_STARTER: PRODUCTS.starter,
      DODO_PRODUCT_PRO: PRODUCTS.pro,
      DODO_PRODUCT_CREDITS: "pdt_credits",
      DODO_PRODUCT_CARD_CHECK: "pdt_check",
    });
  });

  after(async () => {
    await app?.stop();
    await dodo?.close();
    // Money rows restrict an org's delete, so they go first.
    for (const table of ["cloud_credit", "cloud_period", "cloud_plan", "machine_run", "cloud_machine"]) {
      await db?.query(`delete from ${table} where "organizationId" = any($1)`, [ORGS]);
    }
    await db?.query(`delete from billing_event where id like $1`, [`msg_${tag}_%`]);
    await db?.query(`delete from organization where id = any($1)`, [ORGS]);
    await db?.query(`delete from "user" where id = $1`, [USER]);
    await db?.end();
  });

  test("a bad signature is refused and changes nothing", async () => {
    payment(`pay_bad_${tag}`, ORG, { kind: "credits", cents: "2500" });
    const res = await post({ type: "payment.succeeded", data: dodo.payments.get(`pay_bad_${tag}`) }, { secret: randomBytes(24) });
    assert.equal(res.status, 401);
    assert.equal(await balance(ORG), 0);
  });

  test("bought credit lands once, however often it is delivered", async () => {
    const p = payment(`pay_c_${tag}`, ORG, { kind: "credits", cents: "2500" }, 3000, 500);
    const first = await post({ type: "payment.succeeded", data: p });
    assert.equal(first.json.applied, "applied");
    assert.equal((await post({ type: "payment.succeeded", data: p }, { id: first.id })).json.applied, "duplicate");
    // Another delivery of the same payment under a new id still credits once.
    await post({ type: "payment.succeeded", data: p });
    assert.equal(await balance(ORG), 2500, "the amount priced, not the total with tax");
    assert.equal((await db.query(`select kind from cloud_credit where "paymentId" = $1`, [p.payment_id])).rows[0].kind, "topup");
    const row = await plan(ORG);
    assert.equal(row.plan, "free", "credit turns Cloud on for a Free org");
    assert.equal(row.dodoCustomerId, `cus_${ORG}`);
  });

  test("refunds take back their share of a top-up, never more in all than it bought", async () => {
    const refund = (n, amount) => ({ refund_id: `ref_${n}_${tag}`, payment_id: `pay_c_${tag}`, amount, metadata: {}, customer: { customer_id: `cus_${ORG}` } });
    // $30 paid with tax for $25 of credit: $18 back is 60% of it, $15.
    assert.equal((await post({ type: "refund.succeeded", data: refund(1, 1800) })).json.applied, "applied");
    assert.equal(await balance(ORG), 1000);
    // Another 60% would be $15 again; only $10 is left to take.
    await post({ type: "refund.succeeded", data: refund(2, 1800) });
    assert.equal(await balance(ORG), 0);
    await post({ type: "refund.succeeded", data: refund(3, 3000) });
    assert.equal(await balance(ORG), 0);
  });

  test("a top-up credits what was paid, and nothing paid in another currency", async () => {
    // Priced at $1000, but Dodo charged $6 with $1 of tax.
    await post({ type: "payment.succeeded", data: payment(`pay_low_${tag}`, ORG, { kind: "credits", cents: "100000" }, 600, 100) });
    assert.equal(await balance(ORG), 500);
    await post({ type: "payment.succeeded", data: payment(`pay_eur_${tag}`, ORG, { kind: "credits", cents: "500" }, 600, 100, "EUR") });
    assert.equal(await balance(ORG), 500);
  });

  test("a lost dispute takes back what the top-up has left", async () => {
    const dispute = { dispute_id: `dsp_${tag}`, payment_id: `pay_low_${tag}`, amount: "600", currency: "USD", dispute_status: "dispute_lost", metadata: {} };
    assert.equal((await post({ type: "dispute.lost", data: dispute })).json.applied, "applied");
    assert.equal(await balance(ORG), 0);
  });

  test("the card check is refunded and grants the trial once per org", async () => {
    const p = payment(`pay_t1_${tag}`, TRIAL_ORG, { kind: "card_check" }, 100);
    assert.equal((await post({ type: "payment.succeeded", data: p })).json.applied, "applied");
    assert.equal(await balance(TRIAL_ORG), 500);
    assert.deepEqual(dodo.refunds.map((r) => r.payment_id), [p.payment_id]);
    // Its refund's own webhook leaves the trial alone.
    await post({ type: "refund.succeeded", data: { ...dodo.refunds[0], metadata: {}, customer: p.customer } });
    assert.equal(await balance(TRIAL_ORG), 500);

    const again = payment(`pay_t2_${tag}`, TRIAL_ORG, { kind: "card_check" }, 100);
    await post({ type: "payment.succeeded", data: again });
    assert.equal(await balance(TRIAL_ORG), 500, "no second trial");
    assert.equal(dodo.refunds.length, 2, "the second dollar is refunded too");
  });

  test("a trial is once per user too, whatever org they take it in", async () => {
    const p = payment(`pay_u1_${tag}`, SHORT_ORG, { kind: "card_check", user: USER }, 100);
    await post({ type: "payment.succeeded", data: p });
    assert.equal(await balance(SHORT_ORG), 500);
    const elsewhere = payment(`pay_u2_${tag}`, SECOND_ORG, { kind: "card_check", user: USER }, 100);
    await post({ type: "payment.succeeded", data: elsewhere });
    assert.equal(await balance(SECOND_ORG), 0);
    assert.ok(dodo.refunds.some((r) => r.payment_id === elsewhere.payment_id), "its dollar is refunded all the same");
  });

  test("a refund Dodo refuses is finished by the redelivery, the trial granted once", async () => {
    const p = payment(`pay_s_${tag}`, SECOND_ORG, { kind: "card_check" }, 100);
    // The SDK retries a 409 twice itself; the third refusal reaches us.
    dodo.state.refundFailures = 3;
    const first = await post({ type: "payment.succeeded", data: p }, { failing: true });
    assert.equal(first.status, 500, "so Dodo retries");
    assert.equal(await balance(SECOND_ORG), 500, "the trial does not wait on the refund");
    // The grant committed; the redelivery is a duplicate and still refunds.
    assert.equal((await post({ type: "payment.succeeded", data: p }, { id: first.id })).json.applied, "duplicate");
    assert.equal(await balance(SECOND_ORG), 500);
    assert.equal(dodo.refunds.filter((r) => r.payment_id === p.payment_id).length, 1);
  });

  test("a subscription's life moves the plan row", async () => {
    const sub = subscription(`sub_${tag}`, ORG, {});
    // The event's copy is stale; the webhook reads the subscription as it is now.
    assert.equal((await post({ type: "subscription.active", data: { ...sub, status: "pending" } })).json.applied, "applied");
    let row = await plan(ORG);
    assert.equal(row.plan, "pro");
    assert.equal(row.includedCents, 12000);
    assert.equal(row.dodoSubscriptionId, sub.subscription_id);
    assert.equal(row.periodEnd.toISOString(), "2027-01-03T00:00:00.000Z");

    subscription(sub.subscription_id, ORG, { cancel_at_next_billing_date: true, scheduled_change: { id: "sc", product_id: PRODUCTS.starter, effective_at: "2027-01-03T00:00:00Z", addons: [], created_at: "", quantity: 1 } });
    await post({ type: "subscription.updated", data: sub });
    row = await plan(ORG);
    assert.equal(row.cancelAtPeriodEnd, true);
    assert.equal(row.nextPlan, "starter");

    subscription(sub.subscription_id, ORG, { status: "on_hold" });
    await post({ type: "subscription.on_hold", data: sub });
    assert.equal((await plan(ORG)).status, "past_due");

    subscription(sub.subscription_id, ORG, { status: "cancelled" });
    await post({ type: "subscription.cancelled", data: sub });
    row = await plan(ORG);
    assert.equal(row.plan, "free");
    assert.equal(row.dodoSubscriptionId, null);
    assert.equal(row.dodoCustomerId, `cus_${ORG}`, "the customer stays for the portal");
  });

  test("an old subscription ending leaves a newer one alone", async () => {
    subscription(`sub_new_${tag}`, ORG, { product_id: PRODUCTS.pro, recurring_pre_tax_amount: 10000 });
    await post({ type: "subscription.active", data: dodo.subscriptions.get(`sub_new_${tag}`) });
    subscription(`sub_${tag}`, ORG, { status: "expired" });
    await post({ type: "subscription.expired", data: dodo.subscriptions.get(`sub_${tag}`) });
    const row = await plan(ORG);
    assert.equal(row.plan, "pro");
    assert.equal(row.dodoSubscriptionId, `sub_new_${tag}`);
  });

  test("a second subscription taking over cancels the first", async () => {
    subscription(`sub_a_${tag}`, PERIOD_ORG, {});
    await post({ type: "subscription.active", data: dodo.subscriptions.get(`sub_a_${tag}`) });
    subscription(`sub_b_${tag}`, PERIOD_ORG, { customer: { customer_id: `cus_b_${tag}` } });
    await post({ type: "subscription.active", data: dodo.subscriptions.get(`sub_b_${tag}`) });
    const row = await plan(PERIOD_ORG);
    assert.equal(row.dodoSubscriptionId, `sub_b_${tag}`);
    assert.equal(row.dodoCustomerId, `cus_b_${tag}`, "the portal opens on what bills");
    assert.deepEqual(dodo.updates.filter((u) => u.id === `sub_a_${tag}`).map((u) => u.status), ["cancelled"]);
  });

  test("a renewal closes the period once and debits what went past the plan", async () => {
    const sub = `sub_b_${tag}`;
    // Fifteen hours at $10 an hour in the period ending at the renewal: $150 used of $120 included.
    // A run names its machine (`machine_run.machineId` = `cloud_machine.id`).
    await db.query(
      `insert into cloud_machine (id, "organizationId", kind, slug, size, state, "createdAt", "updatedAt")
       values ($1, $2, 'task', 'acme/app', '4cpu-8gb', 'deleted', now(), now())`,
      [`machine-${tag}`, PERIOD_ORG],
    );
    await db.query(
      `insert into machine_run (id, "organizationId", "machineId", size, "startedAt", "endedAt", "perHourCents")
       values ($1, $2, $3, 'standard', '2026-12-10T00:00:00Z', '2026-12-10T15:00:00Z', 1000)`,
      [`run-${tag}`, PERIOD_ORG, `machine-${tag}`],
    );
    subscription(sub, PERIOD_ORG, { customer: { customer_id: `cus_b_${tag}` }, previous_billing_date: "2027-01-03T00:00:00Z", next_billing_date: "2027-02-03T00:00:00Z" });
    await post({ type: "subscription.renewed", data: dodo.subscriptions.get(sub) });
    await post({ type: "subscription.renewed", data: dodo.subscriptions.get(sub) });
    const { rows } = await db.query(`select "periodStart", "usedCents", "closedAt" from cloud_period where "organizationId" = $1 order by "periodStart"`, [PERIOD_ORG]);
    assert.equal(rows.length, 2);
    assert.equal(rows[0].usedCents, 15000);
    assert.ok(rows[0].closedAt);
    assert.equal(rows[1].closedAt, null, "the new period is open");
    const debits = await db.query(`select "amountCents" from cloud_credit where "organizationId" = $1 and kind = 'usage'`, [PERIOD_ORG]);
    assert.deepEqual(debits.rows.map((r) => r.amountCents), [-3000]);
    assert.equal((await plan(PERIOD_ORG)).periodStart.toISOString(), "2027-01-03T00:00:00.000Z");
  });

  test("an event for no org of ours is recorded and ignored", async () => {
    const p = payment(`pay_x_${tag}`, "no-such-org", { kind: "credits", cents: "500" });
    assert.equal((await post({ type: "payment.succeeded", data: p })).json.applied, "ignored");
  });
});
