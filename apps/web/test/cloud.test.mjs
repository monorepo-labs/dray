import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, createHmac, randomBytes } from "node:crypto";
import { after, before, describe, test } from "node:test";
import pg from "pg";
import { fakeBoat } from "./fake-boat.mjs";
import { nextDev } from "./next-dev.mjs";

/// The Dray Cloud routes (#1820) under a real `next dev`, against a faked boat:
/// the signed-in user's `/api/app/cloud/machines`, and the machine's own
/// heartbeat, archived and sweep routes. What they decide is the plane's, in
/// cloud-plane.test.mjs; this is the wiring. The second half needs a scratch
/// Postgres it may migrate and write to: `TEST_DATABASE_URL=postgres://… pnpm test`.

const DB = process.env.TEST_DATABASE_URL;
const SECRET = "cloud-secret";
const BOAT_KEY = "boat_test";
const ORG = "dray-cloud-org";
const CRON = "cron-secret";
const AUTH_SECRET = "auth-secret-auth-secret-auth-secret";
const TOKEN = `dra_${randomBytes(24).toString("base64url")}`;
const hmac = (what) => createHmac("sha256", SECRET).update(what).digest("hex");

const MACHINE_ROUTES = [
  ["POST", "/api/cloud/heartbeat"],
  ["POST", "/api/cloud/archived"],
  ["GET", "/api/cloud/sweep"],
];

async function call(base, method, path, { key = TOKEN, body } = {}) {
  const res = await fetch(base + path, {
    method,
    headers: { Authorization: `Bearer ${key}`, "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await res.text();
  return { status: res.status, json: text ? JSON.parse(text) : null };
}

describe("without Cloud set up", () => {
  let app;
  before(async () => {
    app = await nextDev("/api/cloud/heartbeat", { DRAY_CLOUD_SECRET: "", BOAT_API_KEY: BOAT_KEY, CRON_SECRET: CRON });
  });
  after(() => app?.stop());

  test("every route answers 404", async () => {
    for (const [method, path] of [...MACHINE_ROUTES, ["GET", "/api/app/cloud/machines"], ["POST", "/api/app/cloud/machines"]]) {
      assert.equal((await call(app.base, method, path, { key: CRON })).status, 404, `${method} ${path}`);
    }
  });
});

describe("with Cloud set up", { skip: !DB && "set TEST_DATABASE_URL to a scratch Postgres" }, () => {
  const USER = `cr-${randomBytes(4).toString("hex")}`;
  const ORG_ID = `org-${USER}`;
  let app, boat, db;

  before(async () => {
    const migrate = spawnSync("node_modules/.bin/auth", ["migrate", "--config", "src/lib/auth.ts", "-y"], {
      cwd: new URL("..", import.meta.url),
      env: { ...process.env, DATABASE_URL: DB, BETTER_AUTH_SECRET: AUTH_SECRET },
      encoding: "utf8",
    });
    assert.equal(migrate.status, 0, migrate.stdout + migrate.stderr);
    db = new pg.Client({ connectionString: DB });
    await db.connect();
    await db.query(`insert into "user" (id, name, email, "emailVerified", "createdAt", "updatedAt") values ($1, 'Test', $2, true, now(), now())`, [
      USER,
      `${USER}@example.com`,
    ]);
    await db.query(`insert into app_session (id, "userId", "tokenHash", name, app, "createdAt") values ($1, $2, $3, 'test', 'desktop', now())`, [
      `${USER}-app`,
      USER,
      createHash("sha256").update(TOKEN).digest("hex"),
    ]);
    await db.query(`insert into organization (id, name, slug, "createdAt") values ($1, $1, $1, now())`, [ORG_ID]);
    await db.query(`insert into member (id, "organizationId", "userId", role, "createdAt") values ($1, $2, $3, 'owner', now())`, [`${ORG_ID}-m`, ORG_ID, USER]);
    await db.query(`insert into org_github_account (id, "organizationId", "githubAccountId", login, "createdAt") values ($1, $2, 1, 'acme', now())`, [
      `${ORG_ID}-gh`,
      ORG_ID,
    ]);
    await db.query(
      `insert into cloud_plan (id, "organizationId", plan, "priceCents", "includedCents", "centsPerHour", "periodStart", "periodEnd", status, "createdAt", "updatedAt")
       values ($1, $2, 'pro', 10000, 12000, 10, now() - interval '1 day', now() + interval '29 days', 'active', now(), now())`,
      [`${ORG_ID}-plan`, ORG_ID],
    );
    boat = await fakeBoat({ key: BOAT_KEY, org: ORG });
    app = await nextDev("/api/app/cloud/machines", {
      DATABASE_URL: DB,
      BETTER_AUTH_SECRET: AUTH_SECRET,
      DRAY_CLOUD_SECRET: SECRET,
      BOAT_API_KEY: BOAT_KEY,
      BOAT_ORG: ORG,
      BOAT_API_URL: boat.url,
      CRON_SECRET: CRON,
      GITHUB_APP_ID: "",
    });
  });
  after(async () => {
    for (const t of ["machine_run", "cloud_machine", "cloud_plan", "org_github_account", "member"]) {
      await db?.query(`delete from ${t} where "organizationId" = $1`, [ORG_ID]);
    }
    await db?.query(`delete from organization where id = $1`, [ORG_ID]);
    await db?.query(`delete from "user" where id = $1`, [USER]);
    await db?.end();
    await app?.stop();
    await boat?.close();
  });

  test("signed out is a 401 on every user route", async () => {
    for (const [method, path] of [
      ["GET", "/api/app/cloud/machines"],
      ["POST", "/api/app/cloud/machines"],
      ["POST", "/api/app/cloud/machines/x/resume"],
      ["DELETE", "/api/app/cloud/machines/x"],
    ]) {
      assert.equal((await call(app.base, method, path, { key: "dra_nobody" })).status, 401, `${method} ${path}`);
    }
  });

  let id, sandbox;
  test("a start answers the machine with its own token, writes its files, and lists it", async () => {
    const { status, json } = await call(app.base, "POST", "/api/app/cloud/machines", { body: { repo: "acme/app", size: "4cpu-8gb" } });
    assert.equal(status, 200, JSON.stringify(json));
    id = json.machine.id;
    assert.equal(json.machine.token, hmac(`serve-token:${id}`));
    const { rows } = await db.query(`select "providerId" from cloud_machine where id = $1`, [id]);
    sandbox = rows[0].providerId;
    const files = Object.fromEntries(boat.sandboxes.get(sandbox).files.map((f) => [f.path, f.content]));
    assert.equal(files[".dray/serve-token"], json.machine.token);
    assert.equal(JSON.parse(files[".dray/cloud.json"]).secret, hmac(`machine:${id}`));
    const listed = await call(app.base, "GET", "/api/app/cloud/machines");
    assert.deepEqual(listed.json.machines.map((m) => m.id), [id]);
  });

  test("a refusal is the plane's code and sentence", async () => {
    const { status, json } = await call(app.base, "POST", "/api/app/cloud/machines", { body: { repo: "stranger/app" } });
    assert.equal(status, 403);
    assert.equal(json.error, "no_org");
    const sized = await call(app.base, "POST", "/api/app/cloud/machines", { body: { repo: "acme/app", size: "huge" } });
    assert.equal(sized.status, 400);
  });

  test("the machine routes take its own secret alone", async () => {
    const beat = (key, body) => call(app.base, "POST", "/api/cloud/heartbeat", { key, body });
    assert.equal((await beat(hmac(`machine:${id}`), { sandbox, busy: true, idle: { idleSeconds: 0 } })).status, 204);
    assert.equal((await beat(hmac("machine:other"), { sandbox, busy: true })).status, 401);
    assert.equal((await beat(hmac(`machine:${id}`), { busy: true })).status, 400);
    assert.equal((await beat(hmac(`machine:${id}`), { sandbox: "bx_nope", busy: true })).status, 401);
  });

  test("the sweep takes the cron's secret alone", async () => {
    assert.equal((await call(app.base, "GET", "/api/cloud/sweep", { key: "nope" })).status, 401);
    assert.equal((await call(app.base, "GET", "/api/cloud/sweep", { key: CRON })).status, 204);
  });

  test("delete forgets the machine, and asking again is no error", async () => {
    assert.equal((await call(app.base, "DELETE", `/api/app/cloud/machines/${id}`)).status, 200);
    assert.equal((await call(app.base, "DELETE", `/api/app/cloud/machines/${id}`)).status, 200);
    assert.deepEqual((await call(app.base, "GET", "/api/app/cloud/machines")).json.machines, []);
  });
});
