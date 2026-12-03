import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { test } from "node:test";

process.env.DRAY_VAULT_KEY = randomBytes(32).toString("base64");
const { open, seal, vaultConfigured } = await import("../src/lib/cloud/vault.ts");

test("a sealed value opens only for the owner it was sealed for", () => {
  const sealed = seal("boat_secret-key", "sandbox:boat:user-1");
  assert.ok(!sealed.includes("secret"));
  assert.equal(open(sealed, "sandbox:boat:user-1"), "boat_secret-key");
  assert.throws(() => open(sealed, "sandbox:boat:user-2"));
  const [v, iv, body, tag] = sealed.split(".");
  const flipped = Buffer.from(body, "base64url");
  flipped[0] ^= 1;
  assert.throws(() => open([v, iv, flipped.toString("base64url"), tag].join("."), "sandbox:boat:user-1"));
  assert.notEqual(seal("x", "a"), seal("x", "a"), "a fresh iv every time");
});

test("a wrong or missing key refuses to seal or open", () => {
  const sealed = seal("x", "a");
  const held = process.env.DRAY_VAULT_KEY;
  process.env.DRAY_VAULT_KEY = randomBytes(32).toString("base64");
  assert.throws(() => open(sealed, "a"));
  process.env.DRAY_VAULT_KEY = "short";
  assert.equal(vaultConfigured(), false);
  assert.throws(() => seal("x", "a"), /32 bytes/);
  process.env.DRAY_VAULT_KEY = held;
  assert.equal(vaultConfigured(), true);
});
