import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { after, before, describe, test } from "node:test";
import pg from "pg";
import { nextDev } from "./next-dev.mjs";

/// Settings › Cloud's site half (#1810) under a real `next dev`: the account
/// read, a project's setup with sealed env, the eye, and recording and
/// canceling a base build. Needs a scratch Postgres it may migrate and write
/// to: `TEST_DATABASE_URL=postgres://… pnpm test`.

const DB = process.env.TEST_DATABASE_URL;
const AUTH_SECRET = "auth-secret-auth-secret-auth-secret";
const VAULT_KEY = randomBytes(32).toString("base64");

describe("cloud account", { skip: !DB && "set TEST_DATABASE_URL to a scratch Postgres" }, () => {
  const tag = randomBytes(4).toString("hex");
  const USER = `ca-${tag}`;
  const STRANGER = `cb-${tag}`;
  const ORG = `org-${tag}`;
  const OTHER = `org2-${tag}`;
  const APP_TOKEN = `dra_${randomBytes(24).toString("base64url")}`;
  const STRANGER_TOKEN = `dra_${randomBytes(24).toString("base64url")}`;
  const PROJECT = `/api/app/cloud/orgs/${ORG}/projects/pennant-hq/pennant`;
  let app, db;

  async function call(method, path, { token = APP_TOKEN, body } = {}) {
    const res = await fetch(app.base + path, {
      method,
      headers: { ...(token && { Authorization: `Bearer ${token}` }), "Content-Type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const text = await res.text();
    let json = null;
    try {
      json = text ? JSON.parse(text) : null;
    } catch {}
    return { status: res.status, json, text };
  }

  before(async () => {
    const migrate = spawnSync("node_modules/.bin/auth", ["migrate", "--config", "src/lib/auth.ts", "-y"], {
      cwd: new URL("..", import.meta.url),
      env: { ...process.env, DATABASE_URL: DB, BETTER_AUTH_SECRET: AUTH_SECRET },
      encoding: "utf8",
    });
    assert.equal(migrate.status, 0, migrate.stdout + migrate.stderr);
    db = new pg.Client({ connectionString: DB });
    await db.connect();
    for (const [id, token] of [[USER, APP_TOKEN], [STRANGER, STRANGER_TOKEN]]) {
      await db.query(
        `insert into "user" (id, name, email, "emailVerified", "githubLogin", "createdAt", "updatedAt") values ($1, 'Test', $2, true, 'alex-rivera', now(), now())`,
        [id, `${id}@example.com`],
      );
      await db.query(`insert into app_session (id, "userId", "tokenHash", name, app, "createdAt") values ($1, $2, $3, 'test', 'desktop', now())`, [
        `${id}-app`,
        id,
        createHash("sha256").update(token).digest("hex"),
      ]);
    }
    for (const [id, slug] of [[ORG, `pennant-${tag}`], [OTHER, `side-${tag}`]]) {
      await db.query(`insert into organization (id, name, slug, "createdAt") values ($1, $2, $2, now())`, [id, slug]);
      await db.query(`insert into member (id, "organizationId", "userId", role, "createdAt") values ($1, $2, $3, 'owner', now())`, [
        `${id}-m`,
        id,
        USER,
      ]);
    }
    await db.query(
      `insert into cloud_plan (id, "organizationId", plan, "priceCents", "includedCents", "centsPerHour", "periodStart", "periodEnd", status, "createdAt", "updatedAt")
       values ($1, $2, 'starter', 1, 1, 10, '2026-11-18', '2026-12-18', 'active', now(), now()),
              ($3, $4, 'free', 0, 0, 10, '2026-11-18', '2026-12-18', 'active', now(), now())`,
      [`${ORG}-plan`, ORG, `${OTHER}-plan`, OTHER],
    );
    await db.query(`insert into cloud_credit (id, "organizationId", "amountCents", reason, "createdAt") values ($1, $2, 1500, 'top-up', now()), ($3, $2, -300, 'overage', now())`, [
      `${ORG}-c1`,
      ORG,
      `${ORG}-c2`,
    ]);
    await db.query(`insert into cloud_usage_day (id, "organizationId", day, seconds, cents) values ($1, $2, '2026-11-20', 7200, 20), ($3, $2, '2025-01-01', 3600, 10)`, [
      `${ORG}-u1`,
      ORG,
      `${ORG}-u2`,
    ]);
    await db.query(
      `insert into org_github_account (id, "organizationId", "githubAccountId", login, "createdAt") values ($1, $2, 4242, 'pennant-hq', now())`,
      [`${ORG}-gh`, ORG],
    );
    app = await nextDev("/api/app/cloud", { DATABASE_URL: DB, BETTER_AUTH_SECRET: AUTH_SECRET, DRAY_VAULT_KEY: VAULT_KEY });
  });

  after(async () => {
    await app?.stop();
    for (const id of [ORG, OTHER]) await db?.query(`delete from organization where id = $1`, [id]);
    for (const id of [USER, STRANGER]) await db?.query(`delete from "user" where id = $1`, [id]);
    await db?.end();
  });

  test("signed out is a 401", async () => {
    assert.equal((await call("GET", "/api/app/cloud", { token: null })).status, 401);
    assert.equal((await call("GET", "/api/app/cloud", { token: "dra_nobody" })).status, 401);
  });

  // The row's own price is stale on purpose: the tier table wins.
  test("the account names each org's plan, credits, this period's usage and GitHub owners", async () => {
    const res = await call("GET", "/api/app/cloud");
    assert.equal(res.status, 200, res.text);
    const [org, other] = res.json.orgs;
    assert.equal(org.id, ORG);
    assert.deepEqual(org.plan, {
      name: "Starter",
      priceCents: 2000,
      includedCents: 2000,
      tasksAwake: 10,
      centsPerHour: 10,
      periodStart: "2026-11-18T00:00:00.000Z",
      periodEnd: "2026-12-18T00:00:00.000Z",
      status: "active",
    });
    assert.equal(org.creditsCents, 1200);
    assert.deepEqual(org.usage, [{ day: "2026-11-20", seconds: 7200, cents: 20 }]);
    assert.deepEqual(org.github, ["pennant-hq"]);
    assert.deepEqual(org.integration, [{ login: "pennant-hq", installed: false, repos: [], url: null }]);
    assert.ok(org.links.manage.endsWith(`/app/pennant-${tag}/settings`));
    // Free is a plan row with nothing included: Cloud there runs on credit alone.
    assert.deepEqual([other.plan.name, other.plan.priceCents, other.plan.includedCents, other.plan.tasksAwake], ["Free", 0, 0, 0]);
    assert.deepEqual(res.json.accounts.github, "alex-rivera");
    assert.equal(res.json.accounts.claude, null);
  });

  test("a project's setup saves with its env sealed, and only its names come back", async () => {
    const empty = await call("GET", PROJECT);
    assert.equal(empty.status, 200);
    assert.equal(empty.json.status, "not_set_up");

    const body = {
      branch: "main",
      runtime: "Node 22.19 · pnpm 10.4",
      install: "pnpm install --frozen-lockfile",
      workspace: "pnpm workspace",
      apps: [
        { name: "web", path: "apps/web", enabled: true, build: "pnpm --filter web build", test: "pnpm --filter web test" },
        { name: "docs", path: "apps/docs", enabled: false, build: "pnpm --filter docs build", test: "" },
      ],
      env: [
        { name: "DATABASE_URL", value: "postgres://secret-db" },
        { name: "POSTHOG_KEY", value: "phc_secret" },
      ],
    };
    const saved = await call("PUT", PROJECT, { body });
    assert.equal(saved.status, 200, saved.text);
    assert.deepEqual(saved.json.env, ["DATABASE_URL", "POSTHOG_KEY"]);
    assert.ok(!saved.text.includes("secret-db"));
    const { rows } = await db.query(`select env from cloud_project where "organizationId" = $1`, [ORG]);
    assert.ok(rows[0].env.startsWith("v1.") && !rows[0].env.includes("secret-db"));

    // A null value keeps the saved one; a name left out is dropped.
    await call("PUT", PROJECT, { body: { ...body, env: [{ name: "DATABASE_URL", value: null }, { name: "NEW", value: "n" }] } });
    const reveal = await call("GET", `${PROJECT}/env`);
    assert.deepEqual(reveal.json.env, { DATABASE_URL: "postgres://secret-db", NEW: "n" });

    const bad = await call("PUT", PROJECT, { body: { ...body, env: [{ name: "not a name", value: "x" }] } });
    assert.equal(bad.status, 400);

    // Every set, remove and reveal is logged with who and which names, in
    // order, and no value ever reaches the log.
    const log = await db.query(
      `select action, names, "userId", actor, slug from cloud_env_audit where "organizationId" = $1 order by "createdAt", action`,
      [ORG],
    );
    assert.deepEqual(
      log.rows.map((r) => [r.action, r.names]),
      [
        ["set", ["DATABASE_URL", "POSTHOG_KEY"]],
        ["remove", ["POSTHOG_KEY"]],
        ["set", ["NEW"]],
        ["reveal", ["DATABASE_URL", "NEW"]],
      ],
    );
    assert.ok(log.rows.every((r) => r.userId === USER && r.actor === `${USER}@example.com` && r.slug === "pennant-hq/pennant"));
    const raw = JSON.stringify(log.rows);
    assert.ok(!raw.includes("secret-db") && !raw.includes("phc_secret") && !raw.includes('"n"'));

    const list = await call("GET", "/api/app/cloud");
    assert.deepEqual(list.json.orgs[0].projects.map((p) => [p.slug, p.status, p.apps]), [["pennant-hq/pennant", "not_set_up", 1]]);
  });

  test("Build base records the planned steps; Cancel puts the project back", async () => {
    const built = await call("POST", `${PROJECT}/build`);
    assert.equal(built.status, 200, built.text);
    assert.equal(built.json.status, "building");
    assert.deepEqual(
      built.json.build.steps.map((s) => [s.name, s.detail, s.state]),
      [
        ["Machine", null, "waiting"],
        ["Clone", "pennant-hq/pennant @ main", "waiting"],
        ["Install", "pnpm install --frozen-lockfile", "waiting"],
        ["Build web", "pnpm --filter web build", "waiting"],
        ["Test", "web", "waiting"],
        ["Snapshot", null, "waiting"],
      ],
    );
    const again = await call("POST", `${PROJECT}/build`);
    assert.equal(again.json.build.id, built.json.build.id);
    const list = await call("GET", "/api/app/cloud");
    assert.equal(list.json.orgs[0].projects[0].status, "building");

    const canceled = await call("DELETE", `${PROJECT}/build`);
    assert.equal(canceled.json.status, "not_set_up");
    assert.equal(canceled.json.build.status, "canceled");
  });

  test("a server's check-in keeps its OS and task count, and ignores junk", async () => {
    const token = `drs_${randomBytes(24).toString("base64url")}`;
    await db.query(
      `insert into server (id, "organizationId", name, "linkedAt", "tokenHash", "lastUsedAt") values ($1, $2, 'box', now(), $3, now())`,
      [`${ORG}-srv`, ORG, createHash("sha256").update(token).digest("hex")],
    );
    const seen = async () => (await db.query(`select os, "taskCount" from server where id = $1`, [`${ORG}-srv`])).rows[0];
    assert.equal((await call("GET", "/api/link/server?os=linux&tasks=3", { token })).status, 200);
    assert.deepEqual(await seen(), { os: "linux", taskCount: 3 });
    await call("GET", "/api/link/server?os=<script>&tasks=-1", { token });
    await call("GET", "/api/link/server", { token });
    assert.deepEqual(await seen(), { os: "linux", taskCount: 3 });
  });

  test("another user's org is not found, and a bad repo is refused", async () => {
    assert.equal((await call("GET", PROJECT, { token: STRANGER_TOKEN })).status, 404);
    assert.equal((await call("GET", `${PROJECT}/env`, { token: STRANGER_TOKEN })).status, 404);
    assert.equal((await call("POST", `${PROJECT}/build`, { token: STRANGER_TOKEN })).status, 404);
    assert.equal((await call("GET", `/api/app/cloud/orgs/${ORG}/projects/a/..`)).status, 404);
  });
});
