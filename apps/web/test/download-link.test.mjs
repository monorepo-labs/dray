import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { nextDev } from "./next-dev.mjs";

/// `/api/download-link` refuses a bad address before it touches the rate
/// table or the mailer, so this needs no database. Run with `pnpm test`.

let app;
before(async () => {
  app = await nextDev("/api/download-link", { DATABASE_URL: "postgres://nobody@127.0.0.1:1/none" });
});
after(() => app?.stop());

test("a bad address answers invalid_email", async () => {
  for (const body of ['{"email":"nope"}', '{"email":"a@b"}', '{"email":"a,b@c.de"}', '{"email":"ü@c.de"}', "{}", "not json"]) {
    const res = await fetch(`${app.base}/api/download-link`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body,
    });
    assert.equal(res.status, 400, body);
    assert.deepEqual(await res.json(), { error: "invalid_email" });
  }
});
