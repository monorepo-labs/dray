import { createCipheriv, createDecipheriv, randomBytes } from "node:crypto";

/// Per-user secrets at rest: AES-256-GCM under `DRAY_VAULT_KEY`, 32 bytes in
/// base64. A row opens only under the key that sealed it, so every environment
/// on one database needs the same key, and losing it loses every sealed value.
/// No `@/` imports, so `node --test` can load this file as is.

const VERSION = "v1";

function key(): Buffer {
  const key = Buffer.from(process.env.DRAY_VAULT_KEY ?? "", "base64");
  if (key.length !== 32) throw new Error("DRAY_VAULT_KEY must be 32 bytes in base64");
  return key;
}

/// Whether the vault can seal and open, so a route can answer 404 without one.
export function vaultConfigured(): boolean {
  return Buffer.from(process.env.DRAY_VAULT_KEY ?? "", "base64").length === 32;
}

const b64 = (b: Buffer) => b.toString("base64url");
const unb64 = (s: string) => Buffer.from(s, "base64url");

/// Seals `plain` for one owner and purpose. `bound` is authenticated, not
/// stored, so a value copied onto another user's row fails to open there.
export function seal(plain: string, bound: string): string {
  const iv = randomBytes(12);
  const cipher = createCipheriv("aes-256-gcm", key(), iv);
  cipher.setAAD(Buffer.from(bound));
  const body = Buffer.concat([cipher.update(plain, "utf8"), cipher.final()]);
  return [VERSION, b64(iv), b64(body), b64(cipher.getAuthTag())].join(".");
}

/// Opens what `seal` made under the same `bound`. Throws on any tampering, a
/// wrong key or a wrong owner.
export function open(sealed: string, bound: string): string {
  const [version, iv, body, tag] = sealed.split(".");
  if (version !== VERSION || !iv || !body || !tag) throw new Error("not a sealed value");
  const decipher = createDecipheriv("aes-256-gcm", key(), unb64(iv));
  decipher.setAAD(Buffer.from(bound));
  decipher.setAuthTag(unb64(tag));
  return Buffer.concat([decipher.update(unb64(body)), decipher.final()]).toString("utf8");
}
