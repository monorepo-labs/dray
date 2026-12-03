import assert from "node:assert/strict";
import { createCipheriv, randomBytes } from "node:crypto";
import { test } from "node:test";

process.env.DRAY_VAULT_KEY = randomBytes(32).toString("base64");
const { open, seal, stale, vaultConfigured } = await import("../src/lib/cloud/vault.ts");

test("a sealed value opens only for the owner it was sealed for", () => {
  const sealed = seal("boat_secret-key", "sandbox:boat:user-1");
  assert.ok(!sealed.includes("secret"));
  assert.equal(open(sealed, "sandbox:boat:user-1"), "boat_secret-key");
  assert.throws(() => open(sealed, "sandbox:boat:user-2"));
  const [v, id, iv, body, tag] = sealed.split(".");
  const flipped = Buffer.from(body, "base64url");
  flipped[0] ^= 1;
  assert.throws(() => open([v, id, iv, flipped.toString("base64url"), tag].join("."), "sandbox:boat:user-1"));
  assert.notEqual(seal("x", "a"), seal("x", "a"), "a fresh iv every time");
});

test("a wrong or missing key refuses to seal or open", () => {
  const sealed = seal("x", "a");
  const held = process.env.DRAY_VAULT_KEY;
  process.env.DRAY_VAULT_KEY = randomBytes(32).toString("base64");
  assert.throws(() => open(sealed, "a"), /not held here/);
  process.env.DRAY_VAULT_KEY = "short";
  assert.equal(vaultConfigured(), false);
  assert.throws(() => seal("x", "a"), /32 bytes/);
  process.env.DRAY_VAULT_KEY = held;
  assert.equal(vaultConfigured(), true);
});

test("a rotated key still opens values sealed under the old one, v1 included", () => {
  const old = process.env.DRAY_VAULT_KEY;
  const underOld = seal("token", "agent-login:u:claude");
  // A v1 envelope, as sealed before key ids: no id, tried against each key.
  const iv = randomBytes(12);
  const c = createCipheriv("aes-256-gcm", Buffer.from(old, "base64"), iv);
  c.setAAD(Buffer.from("cloud-env:o:r"));
  const v1 = ["v1", iv, Buffer.concat([c.update("env", "utf8"), c.final()]), c.getAuthTag()]
    .map((p) => (typeof p === "string" ? p : p.toString("base64url")))
    .join(".");

  process.env.DRAY_VAULT_KEY = randomBytes(32).toString("base64");
  process.env.DRAY_VAULT_OLD_KEYS = old;
  assert.equal(open(underOld, "agent-login:u:claude"), "token");
  assert.equal(open(v1, "cloud-env:o:r"), "env");
  assert.equal(stale(underOld), true);
  assert.equal(stale(v1), true);
  assert.equal(stale(seal("x", "a")), false);

  delete process.env.DRAY_VAULT_OLD_KEYS;
  assert.throws(() => open(underOld, "agent-login:u:claude"), /not held here/);
  process.env.DRAY_VAULT_KEY = old;
});
