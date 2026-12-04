import DodoPayments from "dodopayments";

import { PAID_PLANS, type PlanId } from "../plans.ts";

/// Dodo Payments, set up from the environment. `DODO_PAYMENTS_ENVIRONMENT` is
/// `test_mode` or `live_mode` (live when unset, as the SDK has it), and
/// `DODO_PAYMENTS_BASE_URL` points it at a fake in tests. Products are made
/// once per Dodo account by `scripts/dodo-products.mts`, which prints the
/// `DODO_PRODUCT_*` lines this reads.

let held: DodoPayments | null = null;

export function dodo(): DodoPayments {
  if (held) return held;
  const environment = process.env.DODO_PAYMENTS_ENVIRONMENT === "test_mode" ? "test_mode" : "live_mode";
  const baseURL = process.env.DODO_PAYMENTS_BASE_URL;
  held = new DodoPayments({
    bearerToken: process.env.DODO_PAYMENTS_API_KEY ?? "",
    webhookKey: process.env.DODO_WEBHOOK_SECRET ?? null,
    // The SDK refuses both at once.
    ...(baseURL ? { baseURL } : { environment, baseURL: null }),
  });
  return held;
}

/// Whether payments can run at all: a page shows its buttons only then.
export function dodoConfigured(): boolean {
  return !!process.env.DODO_PAYMENTS_API_KEY && PAID_PLANS.every((p) => planProduct(p.id));
}

const envName = (what: string) => `DODO_PRODUCT_${what.toUpperCase()}`;

/// A paid plan's subscription product.
export function planProduct(plan: PlanId): string | null {
  return process.env[envName(plan)] || null;
}

/// The plan a subscription product sells, which is how a plan change made in
/// Dodo's portal reaches us.
export function productPlan(productId: string): PlanId | null {
  return PAID_PLANS.find((p) => planProduct(p.id) === productId)?.id ?? null;
}

/// The pay-what-you-want product credits are bought through, priced per checkout.
export const creditsProduct = () => process.env[envName("credits")] || null;

/// The $1 product the free trial's card check charges and refunds.
export const cardCheckProduct = () => process.env[envName("card_check")] || null;
