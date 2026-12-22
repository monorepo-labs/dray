import { createCipheriv, createDecipheriv, createHash, createHmac, createPrivateKey, sign } from "node:crypto";
import http2 from "node:http2";

/// The push relay (#1299). A Dray server hands an alert here and this sends it
/// through APNs to an iPhone or FCM to an Android phone, the one place either
/// key lives. A server never sees a phone's token: the phone trades it here for
/// a sealed handle, and only a handle this relay sealed can be sent to.

export type PushEnv = "sandbox" | "production";

/// What a handle reaches: an iPhone through APNs in one of its environments, or an Android phone through FCM.
export type Phone = { platform: "apns"; token: string; env: PushEnv } | { platform: "fcm"; token: string };

/// The iPhone app's bundle id: every push is pinned to it, so a handle can only ever reach Dray.
const TOPIC = "com.yogesh.dray.ios";

/// Whether the relay can reach a platform at all; without its keys a register or send for it answers 503.
export function pushReady(platform: Phone["platform"]): boolean {
  if (!process.env.PUSH_HANDLE_SECRET) return false;
  return platform === "apns" ? !!(process.env.APNS_KEY && process.env.APNS_KEY_ID) : !!process.env.FCM_SERVICE_ACCOUNT;
}

function sealKey(): Buffer {
  return createHash("sha256").update(process.env.PUSH_HANDLE_SECRET ?? "").digest();
}

/// Where a handle goes, as one string: `s` and `p` for APNs' two environments,
/// `a` for FCM, so a handle sealed before Android still opens; then the token.
const marked = (phone: Phone) =>
  `${phone.platform === "fcm" ? "a" : phone.env === "sandbox" ? "s" : "p"}${phone.token}`;

/// A phone's token, encrypted and authenticated under the relay's own secret.
/// The IV is derived from the phone, so one phone always gets the same handle:
/// a server keys its list on the handle, and a fresh one per launch left one
/// iPhone registered seven times, each alert sent to it seven times over. Two
/// equal handles reveal only that they are one phone, which is what a server
/// needs. A handle sealed with a random IV before this still opens.
export function seal(phone: Phone): string {
  const iv = createHmac("sha256", sealKey()).update(`iv:${marked(phone)}`).digest().subarray(0, 12);
  const c = createCipheriv("aes-256-gcm", sealKey(), iv);
  const body = Buffer.concat([c.update(marked(phone)), c.final()]);
  return "dph_" + Buffer.concat([iv, body, c.getAuthTag()]).toString("base64url");
}

/// An opaque id for the phone behind a handle, the same for every handle ever
/// sealed for it, so a server holding several can keep one.
export function phoneId(phone: Phone): string {
  return createHmac("sha256", sealKey()).update(`phone:${marked(phone)}`).digest("base64url").slice(0, 22);
}

/// The phone inside a handle, or null for one this relay did not seal.
export function unseal(handle: string): Phone | null {
  if (!handle.startsWith("dph_")) return null;
  const raw = Buffer.from(handle.slice(4), "base64url");
  if (raw.length < 12 + 16 + 2) return null;
  try {
    const d = createDecipheriv("aes-256-gcm", sealKey(), raw.subarray(0, 12));
    d.setAuthTag(raw.subarray(raw.length - 16));
    const text = Buffer.concat([d.update(raw.subarray(12, raw.length - 16)), d.final()]).toString();
    if (text[0] === "a") return { platform: "fcm", token: text.slice(1) };
    return { platform: "apns", env: text[0] === "s" ? "sandbox" : "production", token: text.slice(1) };
  } catch {
    return null;
  }
}

let held: { jwt: string; at: number } | null = null;

/// How often the provider token's `iat` moves. APNs refuses a key's token
/// changing more often than every 20 minutes (`TooManyProviderTokenUpdates`),
/// and every serverless instance mints its own, so all share one `iat` per window.
const TOKEN_WINDOW = 20 * 60;

/// APNs' provider token: ES256 over the team and time, good for an hour.
function providerToken(): string {
  const now = Math.floor(Date.now() / 1000);
  const iat = now - (now % TOKEN_WINDOW);
  if (held && held.at === iat) return held.jwt;
  const part = (o: object) => Buffer.from(JSON.stringify(o)).toString("base64url");
  const unsigned = `${part({ alg: "ES256", kid: process.env.APNS_KEY_ID })}.${part({
    iss: process.env.APNS_TEAM_ID || "7WYP3LRDL8",
    iat,
  })}`;
  // An env var often carries the .p8's newlines escaped.
  const key = createPrivateKey((process.env.APNS_KEY ?? "").replace(/\\n/g, "\n"));
  const sig = sign("sha256", Buffer.from(unsigned), { key, dsaEncoding: "ieee-p1363" }).toString("base64url");
  held = { jwt: `${unsigned}.${sig}`, at: iat };
  return held.jwt;
}

const clients = new Map<string, http2.ClientHttp2Session>();

/// One HTTP/2 connection per APNs host, kept while the instance lives: APNs asks for reuse.
function client(origin: string): http2.ClientHttp2Session {
  const open = clients.get(origin);
  if (open && !open.closed && !open.destroyed) return open;
  const c = http2.connect(origin);
  c.on("error", () => forget(origin, c));
  c.on("close", () => forget(origin, c));
  // A session APNs is closing takes no new streams, so the next send opens another.
  c.on("goaway", () => forget(origin, c));
  c.unref();
  clients.set(origin, c);
  return c;
}

function forget(origin: string, c: http2.ClientHttp2Session) {
  if (clients.get(origin) === c) clients.delete(origin);
}

/// How long one try waits on APNs, which answers in well under a second. Two
/// tries fit inside the 15s a Dray server waits on this relay.
const TRY_MS = 5_000;

type Sent = { status: number; reason?: string };

/// Sends one alert. `APNS_ORIGIN` points every send at a stand-in, for tests.
///
/// A send that got no answer at all is tried once more on a new connection:
/// the kept one can be dead without saying so after the instance slept, and
/// every send after it failed on that same connection too.
export async function deliver(token: string, env: PushEnv, payload: object, collapseId?: string): Promise<Sent> {
  const origin =
    process.env.APNS_ORIGIN || (env === "sandbox" ? "https://api.sandbox.push.apple.com" : "https://api.push.apple.com");
  const sent = await attempt(origin, token, payload, collapseId);
  return sent.status === 0 ? attempt(origin, token, payload, collapseId) : sent;
}

function attempt(origin: string, token: string, payload: object, collapseId?: string): Promise<Sent> {
  const session = client(origin);
  return new Promise((resolve) => {
    let failed: string | undefined;
    // A stream that failed leaves its connection suspect, so the next send
    // opens its own; one that went silent is dead, and goes.
    const drop = (why: string) => {
      failed ??= why;
      forget(origin, session);
      if (why === "timeout") session.destroy();
    };
    const req = session.request({
      ":method": "POST",
      ":path": `/3/device/${token}`,
      authorization: `bearer ${providerToken()}`,
      "apns-topic": TOPIC,
      "apns-push-type": "alert",
      "apns-priority": "10",
      ...(collapseId ? { "apns-collapse-id": collapseId } : {}),
    });
    let status = 0;
    let body = "";
    req.setTimeout(TRY_MS, () => drop("timeout"));
    req.on("response", (h) => (status = Number(h[":status"])));
    req.on("data", (d) => (body += d));
    req.on("error", (e) => drop(e.message));
    req.on("close", () => {
      if (status === 0) return resolve({ status, reason: failed ?? "no answer" });
      let reason: string | undefined;
      try {
        reason = body ? JSON.parse(body).reason : undefined;
      } catch {}
      resolve({ status, reason });
    });
    req.end(JSON.stringify(payload));
  });
}

/// Whether APNs said the token is dead for good, so the server holding its handle should forget it.
export function tokenGone(status: number, reason?: string): boolean {
  return status === 410 || reason === "BadDeviceToken" || reason === "DeviceTokenNotForTopic";
}

export type Alert = {
  kind: "done" | "permission" | "question" | "ready";
  /// The phone's own id for the server, echoed back so a tap opens the right chat.
  server: string;
  session: string;
  /// The chat a tap opens, where not `session`: a bot's task opens the bot's chat.
  open?: string;
  title: string;
  body: string;
  request?: string;
  allow?: string;
  deny?: string;
  question?: { text: string; options: string[]; freeText: boolean };
  bot?: { id: string; shape?: string; hue?: number };
};

const str = (v: unknown, max: number) => (typeof v === "string" ? v.slice(0, max) : undefined);

/// A server's alert as the relay will send it, every field typed and capped,
/// or null where something it needs is missing.
export function readAlert(v: Record<string, unknown>): Alert | null {
  const kind = v.kind;
  if (kind !== "done" && kind !== "permission" && kind !== "question" && kind !== "ready") return null;
  const server = str(v.server, 64);
  const session = str(v.session, 128);
  if (!server || !session) return null;
  const alert: Alert = {
    kind,
    server,
    session,
    title: str(v.title, 100) || "Dray",
    body: str(v.body, 240) ?? "",
    open: str(v.open, 128),
  };
  if (kind === "permission" || kind === "question") {
    alert.request = str(v.request, 128);
    if (!alert.request) return null;
  }
  if (kind === "permission") {
    alert.allow = str(v.allow, 128);
    alert.deny = str(v.deny, 128);
  }
  // The phone answers with these strings verbatim and the agent matches on
  // them, so one too long is dropped whole, never shortened: the alert then
  // opens the app instead of offering buttons that answer something else.
  const q = v.question as Record<string, unknown> | undefined;
  const options = Array.isArray(q?.options) ? q.options : [];
  if (
    kind === "question" &&
    q &&
    typeof q.text === "string" &&
    q.text.length <= 300 &&
    options.length <= 4 &&
    options.every((o) => typeof o === "string" && o.length <= 60)
  ) {
    alert.question = { text: q.text, options: options as string[], freeText: q.freeText === true };
  }
  const bot = v.bot as Record<string, unknown> | undefined;
  if (bot && typeof bot.id === "string") {
    alert.bot = {
      id: bot.id.slice(0, 64),
      shape: str(bot.shape, 32),
      hue: typeof bot.hue === "number" ? bot.hue : undefined,
    };
  }
  return alert;
}

/// The APNs payload: `aps` for the system, `dray` for the app's extension and its actions.
/// `mutable-content` lets the extension put a bot's face on and a question's options in.
export function apnsPayload(a: Alert): object {
  const { kind, title, body, ...dray } = a;
  return {
    aps: {
      alert: { title, body },
      sound: "default",
      "thread-id": a.open ?? a.session,
      "mutable-content": 1,
      category: `dray.${kind}`,
    },
    dray: { kind, ...dray },
  };
}
