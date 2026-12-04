import { createServer } from "node:http";

/// A stand-in for the Dodo Payments calls the webhook makes
/// (https://docs.dodopayments.com/api-reference): reading or updating a
/// subscription, reading a payment, and refunding one, which refuses a second
/// full refund as Dodo does. `updates` lists every subscription update.
///
/// State the test sets: `subscriptions` (id → Subscription), `payments`
/// (id → Payment), `refundFailures` (how many refunds to refuse first, as
/// Dodo does while its balance is short). `refunds` lists every refund created.

export async function fakeDodo() {
  const subscriptions = new Map();
  const payments = new Map();
  const refunds = [];
  const updates = [];
  const state = { refundFailures: 0 };

  const server = createServer(async (req, res) => {
    let body = "";
    for await (const chunk of req) body += chunk;
    const send = (status, json) => {
      res.writeHead(status, { "Content-Type": "application/json" });
      res.end(JSON.stringify(json));
    };
    const path = new URL(req.url, "http://x").pathname;
    let m;
    if (req.method === "GET" && (m = path.match(/^\/subscriptions\/([^/]+)$/))) {
      const sub = subscriptions.get(m[1]);
      return sub ? send(200, sub) : send(404, { code: "NOT_FOUND" });
    }
    if (req.method === "PATCH" && (m = path.match(/^\/subscriptions\/([^/]+)$/))) {
      const sub = subscriptions.get(m[1]);
      if (!sub) return send(404, { code: "NOT_FOUND" });
      const change = JSON.parse(body);
      updates.push({ id: m[1], ...change });
      Object.assign(sub, change);
      return send(200, sub);
    }
    if (req.method === "GET" && (m = path.match(/^\/payments\/([^/]+)$/))) {
      const p = payments.get(m[1]);
      return p ? send(200, p) : send(404, { code: "NOT_FOUND" });
    }
    if (req.method === "POST" && path === "/refunds") {
      const { payment_id } = JSON.parse(body);
      const p = payments.get(payment_id);
      if (!p) return send(404, { code: "NOT_FOUND" });
      if (p.refunds.length) return send(400, { code: "REFUND_EXCEEDS" });
      if (state.refundFailures > 0) {
        state.refundFailures--;
        return send(409, { code: "CONFLICT", message: "Insufficient funds in wallet" });
      }
      const refund = { refund_id: `ref_${refunds.length + 1}`, payment_id, amount: p.total_amount, status: "succeeded" };
      p.refunds.push(refund);
      refunds.push(refund);
      return send(200, refund);
    }
    send(404, { code: "NOT_FOUND" });
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  return {
    url: `http://127.0.0.1:${server.address().port}`,
    subscriptions,
    payments,
    refunds,
    updates,
    state,
    close: () => new Promise((r) => server.close(r)),
  };
}
