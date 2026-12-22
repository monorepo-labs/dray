import { createCipheriv, createDecipheriv, createHash, randomBytes } from "node:crypto";

/// Per-user secrets at rest: AES-256-GCM under `DRAY_VAULT_KEY`, 32 bytes in
/// base64. Every environment on one database needs the same key, and losing
/// it loses every sealed value. No `@/` imports, so `node --test` can load
/// this file as is.
///
/// A sealed value names its key (`v2.<key id>.…`), so a rotation needs no
/// re-seal of every table at once: set the new `DRAY_VAULT_KEY`, list the old
/// one in `DRAY_VAULT_OLD_KEYS` (comma-separated), and values move to the new
/// key as they are written again. A `v1` value names none and is tried
/// against each key.

const VERSION = "v2";

const decode = (text: string) => Buffer.from(text.trim(), "base64");
/// A key's public name: enough to pick it among a few, nothing about it.
const keyId = (key: Buffer) => createHash("sha256").update(key).digest("base64url").slice(0, 8);

function key(): Buffer {
  const key = decode(process.env.DRAY_VAULT_KEY ?? "");
  if (key.length !== 32) throw new Error("DRAY_VAULT_KEY must be 32 bytes in base64");
  return key;
}

/// The current key, then any old ones still to be read.
function keys(): Buffer[] {
  const old = (process.env.DRAY_VAULT_OLD_KEYS ?? "").split(",").map(decode).filter((k) => k.length === 32);
  return [key(), ...old];
}

/// Whether the vault can seal and open, so a route can answer 404 without one.
export function vaultConfigured(): boolean {
  return decode(process.env.DRAY_VAULT_KEY ?? "").length === 32;
}

const b64 = (b: Buffer) => b.toString("base64url");
const unb64 = (s: string) => Buffer.from(s, "base64url");

/// Seals `plain` for one owner and purpose, under the current key. `bound`
/// is authenticated, not stored, so a value copied onto another user's row
/// fails to open there.
export function seal(plain: string, bound: string): string {
  const k = key();
  const iv = randomBytes(12);
  const cipher = createCipheriv("aes-256-gcm", k, iv);
  cipher.setAAD(Buffer.from(bound));
  const body = Buffer.concat([cipher.update(plain, "utf8"), cipher.final()]);
  return [VERSION, keyId(k), b64(iv), b64(body), b64(cipher.getAuthTag())].join(".");
}

function decrypt(k: Buffer, iv: string, body: string, tag: string, bound: string): string {
  const decipher = createDecipheriv("aes-256-gcm", k, unb64(iv));
  decipher.setAAD(Buffer.from(bound));
  decipher.setAuthTag(unb64(tag));
  return Buffer.concat([decipher.update(unb64(body)), decipher.final()]).toString("utf8");
}

/// Opens what `seal` made under the same `bound`. Throws on any tampering, a
/// key no longer held or a wrong owner.
export function open(sealed: string, bound: string): string {
  const parts = sealed.split(".");
  if (parts[0] === VERSION && parts.length === 5 && parts.every(Boolean)) {
    const [, id, iv, body, tag] = parts;
    const k = keys().find((k) => keyId(k) === id);
    if (!k) throw new Error(`sealed under a vault key not held here (${id})`);
    return decrypt(k, iv, body, tag, bound);
  }
  if (parts[0] === "v1" && parts.length === 4 && parts.every(Boolean)) {
    const [, iv, body, tag] = parts;
    for (const k of keys()) {
      try {
        return decrypt(k, iv, body, tag, bound);
      } catch {}
    }
    throw new Error("sealed under no vault key held here");
  }
  throw new Error("not a sealed value");
}

/// Whether `sealed` is under an old key or the old envelope, so a writer
/// passing by can seal it again under the current one.
export function stale(sealed: string): boolean {
  const [version, id] = sealed.split(".");
  return version !== VERSION || id !== keyId(key());
}
