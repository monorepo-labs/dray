import { createHash, createHmac, createPrivateKey, createPublicKey, randomUUID, sign, type KeyObject } from "node:crypto";

/// How long a pass lets a device in. Only its first connect needs one: the
/// server answers a device key of its own, which every reconnect uses.
const PASS_LIFE_SECS = 5 * 60;

/// PKCS#8's fixed prefix for a raw Ed25519 seed.
const ED25519_PKCS8 = Buffer.from("302e020100300506032b657004220420", "hex");

type Signer = { kid: string; key: KeyObject; publicRaw: Buffer };
const signers = new Map<string, Signer>();

/// The key passes are signed with, derived from `secret` (the site's
/// `BETTER_AUTH_SECRET`) so a deploy needs no secret of its own and dev and
/// production, which share that secret, sign alike. Changing the secret
/// changes the key, which servers pick up on their next minute check.
function signerFor(secret: string): Signer {
  const held = signers.get(secret);
  if (held) return held;
  const seed = createHmac("sha256", secret).update("dray-team-pass-v1").digest();
  const key = createPrivateKey({ key: Buffer.concat([ED25519_PKCS8, seed]), format: "der", type: "pkcs8" });
  // The raw key is the last 32 bytes of its SPKI form.
  const publicRaw = createPublicKey(key).export({ format: "der", type: "spki" }).subarray(-32);
  const kid = createHash("sha256").update(publicRaw).digest("base64url").slice(0, 11);
  const signer = { kid, key, publicRaw };
  signers.set(secret, signer);
  return signer;
}

function siteSecret(): string {
  const secret = process.env.BETTER_AUTH_SECRET;
  if (!secret) throw new Error("BETTER_AUTH_SECRET isn't set.");
  return secret;
}

/// The keys a server checks passes against, by id. One today; a list so a
/// rotation can carry the old one alongside for a minute.
export function passKeys(secret = siteSecret()): { kid: string; key: string }[] {
  const { kid, publicRaw } = signerFor(secret);
  return [{ kid, key: publicRaw.toString("base64url") }];
}

export type PassClaims = {
  v: 1;
  kid: string;
  /// The `server` row's id, which the server knows from its own link.
  aud: string;
  sub: string;
  name: string;
  image: string | null;
  device: string;
  iat: number;
  exp: number;
  jti: string;
};

/// A pass: the claims as base64url JSON, a dot, and an Ed25519 signature over
/// the first part's bytes exactly as sent, so the server never re-serializes.
export function signPass(
  claims: Omit<PassClaims, "v" | "kid" | "iat" | "exp" | "jti">,
  secret = siteSecret(),
  now = Math.floor(Date.now() / 1000),
): string {
  const { kid, key } = signerFor(secret);
  const body: PassClaims = { v: 1, kid, ...claims, iat: now, exp: now + PASS_LIFE_SECS, jti: randomUUID() };
  const payload = Buffer.from(JSON.stringify(body)).toString("base64url");
  return `${payload}.${sign(null, Buffer.from(payload), key).toString("base64url")}`;
}
