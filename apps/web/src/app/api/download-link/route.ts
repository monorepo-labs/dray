import { createHmac } from "node:crypto";

import { readEmail } from "@/lib/email";
import { sendMail } from "@/lib/mail";
import { callerOf, overLimit } from "@/lib/rate";

const LINK = "https://www.drayhq.com/download";

/// Emails a phone visitor the desktop download link, so they can install on
/// their computer later. The address is used for this one send and never
/// stored: the rate limit keys on a keyed hash of it, so a counter row can't
/// be turned back into an address without the site's secret.
export async function POST(req: Request) {
  const body = (await req.json().catch(() => null)) as { email?: unknown } | null;
  const email = readEmail(body?.email);
  if (!email) return Response.json({ error: "invalid_email" }, { status: 400 });

  const address = createHmac("sha256", process.env.BETTER_AUTH_SECRET ?? "").update(email.toLowerCase()).digest("hex");
  if (
    (await overLimit(`download-link-ip:${callerOf(req)}`, 10, 3600)) ||
    (await overLimit(`download-link-to:${address}`, 3, 86400)) ||
    // A ceiling on the whole form, so a botnet can't spend the sender's reputation.
    (await overLimit("download-link-all", 1000, 86400))
  )
    return Response.json({ error: "slow_down" }, { status: 429 });

  try {
    await sendMail({
      to: email,
      subject: "Dray for your computer",
      text: `Here's the link you requested to download Dray: ${LINK}\n\nIf you didn't ask for it, you can ignore this email.`,
    });
  } catch (e) {
    console.error("[download-link] send failed", e);
    return Response.json({ error: "send_failed" }, { status: 502 });
  }
  return Response.json({ ok: true });
}
