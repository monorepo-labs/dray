// Sets up a Dodo account for Dray Cloud: a monthly product per paid plan in
// `lib/plans.ts`, the credits product, the trial's $1 card check, and with
// `--webhook <url>` an endpoint posting to `/api/billing/dodo`. Writes the ids
// and the webhook's secret into `.env.local` (`--env <file>` to pick another)
// and prints only the ids. Anything already named there is kept, so a rerun
// adds what is missing.
//
//   node --env-file=.env.local scripts/dodo-products.mts --webhook https://…/api/billing/dodo

import { appendFileSync, readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { parseArgs } from "node:util";

import DodoPayments from "dodopayments";

// The site's modules import each other without extensions, as Next resolves
// them; plain Node needs the `.ts` added.
registerHooks({
  resolve(specifier, context, next) {
    try {
      return next(specifier, context);
    } catch (e) {
      if (specifier.startsWith(".") && !specifier.endsWith(".ts")) return next(`${specifier}.ts`, context);
      throw e;
    }
  },
});
const { PAID_PLANS } = await import("../src/lib/plans.ts");

const { values } = parseArgs({ options: { webhook: { type: "string" }, env: { type: "string", default: ".env.local" } } });
const envFile = values.env!;
const have = new Set(
  readFileSync(envFile, "utf8")
    .split("\n")
    .map((l) => l.split("=")[0]),
);
const environment = process.env.DODO_PAYMENTS_ENVIRONMENT === "live_mode" ? "live_mode" : "test_mode";
const client = new DodoPayments({ bearerToken: process.env.DODO_PAYMENTS_API_KEY, environment });

function save(name: string, value: string, show = true) {
  appendFileSync(envFile, `${name}=${value}\n`);
  console.log(show ? `${name}=${value}` : `${name} written to ${envFile}`);
}

if (!have.has("DODO_PAYMENTS_ENVIRONMENT")) save("DODO_PAYMENTS_ENVIRONMENT", environment);

for (const plan of PAID_PLANS) {
  const name = `DODO_PRODUCT_${plan.id.toUpperCase()}`;
  if (have.has(name)) continue;
  const product = await client.products.create({
    name: `Dray Cloud ${plan.name}`,
    description: plan.id === "bots" ? "Your bots on the cloud, always available." : `$${plan.cloud} of Cloud each month`,
    tax_category: "saas",
    price: {
      type: "recurring_price",
      currency: "USD",
      price: plan.price * 100,
      discount: 0,
      purchasing_power_parity: false,
      // Plans are priced before tax: the buyer's own tax is added at checkout.
      tax_inclusive: false,
      payment_frequency_count: 1,
      payment_frequency_interval: "Month",
      subscription_period_count: 10,
      subscription_period_interval: "Year",
    },
  });
  save(name, product.product_id);
}

if (!have.has("DODO_PRODUCT_CREDITS")) {
  const product = await client.products.create({
    name: "Dray Cloud credits",
    tax_category: "saas",
    // The checkout names the amount; this is the least it may be.
    price: { type: "one_time_price", currency: "USD", price: 500, discount: 0, purchasing_power_parity: false, pay_what_you_want: true, tax_inclusive: false },
  });
  save("DODO_PRODUCT_CREDITS", product.product_id);
}

if (!have.has("DODO_PRODUCT_CARD_CHECK")) {
  const product = await client.products.create({
    name: "Dray Cloud card check",
    description: "Refunded right away",
    tax_category: "saas",
    price: { type: "one_time_price", currency: "USD", price: 100, discount: 0, purchasing_power_parity: false, tax_inclusive: true },
  });
  save("DODO_PRODUCT_CARD_CHECK", product.product_id);
}

if (values.webhook && !have.has("DODO_WEBHOOK_SECRET")) {
  const hook = await client.webhooks.create({ url: values.webhook, description: "Dray Cloud billing" });
  save("DODO_WEBHOOK_ID", hook.id);
  save("DODO_WEBHOOK_SECRET", (await client.webhooks.retrieveSecret(hook.id)).secret, false);
}
