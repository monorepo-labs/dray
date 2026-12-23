import { createHmac, timingSafeEqual } from "node:crypto";

/// Slack's own bound on how old a signed request may be.
const FRESH_SECS = 5 * 60;

export function sign(secret: string, timestamp: string, body: string): string {
  return `v0=${createHmac("sha256", secret).update(`v0:${timestamp}:${body}`).digest("hex")}`;
}

/// Whether Slack sent this body, and lately.
/// https://docs.slack.dev/authentication/verifying-requests-from-slack
export function signedBySlack(secret: string, headers: Headers, body: string, now = Date.now()): boolean {
  const timestamp = headers.get("x-slack-request-timestamp") ?? "";
  const given = Buffer.from(headers.get("x-slack-signature") ?? "");
  if (!/^\d+$/.test(timestamp) || Math.abs(now / 1000 - Number(timestamp)) > FRESH_SECS) return false;
  const wanted = Buffer.from(sign(secret, timestamp, body));
  return given.length === wanted.length && timingSafeEqual(given, wanted);
}
