import { dodo } from "@/lib/billing/dodo";
import { applyWebhook } from "@/lib/billing/webhook";

/// Dodo's webhooks. The signature is checked over the raw body before anything
/// is read from it. A failure applying a good one is a 500, which Dodo
/// retries, and `applyWebhook` makes the retry safe.
export async function POST(req: Request) {
  if (!process.env.DODO_WEBHOOK_SECRET) return new Response(null, { status: 404 });
  const body = await req.text();
  const headers = {
    "webhook-id": req.headers.get("webhook-id") ?? "",
    "webhook-signature": req.headers.get("webhook-signature") ?? "",
    "webhook-timestamp": req.headers.get("webhook-timestamp") ?? "",
  };
  let event;
  try {
    event = dodo().webhooks.unwrap(body, { headers });
  } catch {
    return Response.json({ error: "bad_signature" }, { status: 401 });
  }
  try {
    const applied = await applyWebhook(headers["webhook-id"], event);
    return Response.json({ applied });
  } catch (e) {
    console.error("dodo webhook", event.type, headers["webhook-id"], e);
    return Response.json({ error: "failed" }, { status: 500 });
  }
}
