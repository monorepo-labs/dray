import { deliverFcm, fcmTokenGone } from "./fcm";
import { apnsPayload, deliver, phoneId, pushReady, readAlert, tokenGone, unseal } from "./push";

/// Whether a send to the phone with this token is over the rate limit.
export type Limit = (phoneToken: string) => Promise<boolean>;

/// The relay's answer to one send, as the route returns it.
export type Answer = { status: number; body: Record<string, unknown> };

/// `/api/push/phone`: the phone behind a handle, sending nothing, so a server
/// holding several handles from before they were one per phone can find which
/// are the same one before it next alerts them all.
export function relayPhone(body: Record<string, unknown> | null): Answer {
  if (typeof body?.handle !== "string") return { status: 400, body: { error: "invalid_request" } };
  const phone = unseal(body.handle);
  if (!phone) return { status: 410, body: { gone: true } };
  return { status: 200, body: { phone: phoneId(phone) } };
}

/// One alert to one phone: the whole of `/api/push/send` bar the rate limit's
/// store, so a test relay runs this same code.
///
/// Every answer past the unseal names the phone (`phone`), the same for each
/// handle sealed for it, so a server holding one phone under several handles
/// keeps one. 410 tells the server to forget the handle: one this relay cannot
/// read, or a token APNs or FCM says is gone. 502 carries APNs' or FCM's own reason.
export async function relaySend(body: Record<string, unknown> | null, limited: Limit): Promise<Answer> {
  const alert = body && readAlert(body);
  if (!alert || typeof body.handle !== "string") return { status: 400, body: { error: "invalid_request" } };
  const phone = unseal(body.handle);
  if (!phone) return { status: 410, body: { gone: true } };
  const id = phoneId(phone);
  if (!pushReady(phone.platform)) return { status: 503, body: { error: "push_off", phone: id } };
  if (await limited(phone.token)) return { status: 429, body: { error: "slow_down", phone: id } };

  // A Done or a Ready to merge replaces the last of its kind for its chat; an ask is one alert per request.
  const tag = (alert.request ?? `${alert.kind}-${alert.session}`).slice(0, 64);
  const sent =
    phone.platform === "fcm"
      ? await deliverFcm(phone.token, alert, tag)
      : await deliver(phone.token, phone.env, apnsPayload(alert), tag);
  if (sent.status === 200) return { status: 200, body: { ok: true, phone: id } };
  const gone = phone.platform === "fcm" ? fcmTokenGone(sent.status, sent.reason) : tokenGone(sent.status, sent.reason);
  if (gone) return { status: 410, body: { gone: true, phone: id } };
  console.error(`[push] ${phone.platform} ${sent.status} ${sent.reason ?? ""}`);
  return { status: 502, body: { error: sent.reason ?? "push_failed", upstream: sent.status, phone: id } };
}
