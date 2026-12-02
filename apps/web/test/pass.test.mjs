import assert from "node:assert/strict";
import { createPublicKey, verify } from "node:crypto";
import { test } from "node:test";

import { passKeys, signPass } from "../src/lib/pass.ts";

/// Team passes (#1742), run on Node's own type stripping:
/// `node --test test/pass.test.mjs` from apps/web. The server's half, which
/// checks one signed here, is `team::tests` in the desktop crate.

const SECRET = "test-secret";
const claims = { aud: "srv", sub: "u1", name: "Sam", image: null, device: "Pixel" };

function publicKey(raw) {
  // SPKI's fixed prefix for a raw Ed25519 key.
  const der = Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), Buffer.from(raw, "base64url")]);
  return createPublicKey({ key: der, format: "der", type: "spki" });
}

test("a pass verifies against the published key and names its server", () => {
  const pass = signPass(claims, SECRET, 1_000);
  const [payload, signature] = pass.split(".");
  const [{ kid, key }] = passKeys(SECRET);
  assert.ok(verify(null, Buffer.from(payload), publicKey(key), Buffer.from(signature, "base64url")));
  const body = JSON.parse(Buffer.from(payload, "base64url").toString());
  assert.equal(body.kid, kid);
  assert.equal(body.aud, "srv");
  assert.equal(body.exp - body.iat, 300);
});

test("the key follows the secret, and each pass is used once", () => {
  assert.notEqual(passKeys(SECRET)[0].key, passKeys("another")[0].key);
  assert.deepEqual(passKeys(SECRET), passKeys(SECRET));
  const a = JSON.parse(Buffer.from(signPass(claims, SECRET).split(".")[0], "base64url").toString());
  const b = JSON.parse(Buffer.from(signPass(claims, SECRET).split(".")[0], "base64url").toString());
  assert.notEqual(a.jti, b.jti);
});

test("a changed byte fails the signature", () => {
  const [payload, signature] = signPass(claims, SECRET).split(".");
  const body = JSON.parse(Buffer.from(payload, "base64url").toString());
  const forged = Buffer.from(JSON.stringify({ ...body, sub: "someone-else" })).toString("base64url");
  assert.ok(!verify(null, Buffer.from(forged), publicKey(passKeys(SECRET)[0].key), Buffer.from(signature, "base64url")));
});
