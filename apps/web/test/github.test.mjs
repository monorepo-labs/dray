import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, createHmac, generateKeyPairSync, randomBytes } from "node:crypto";
import { after, before, describe, test } from "node:test";
import pg from "pg";
import { fakeBoat } from "./fake-boat.mjs";
import { fakeGitHub } from "./fake-github.mjs";
import { nextDev } from "./next-dev.mjs";

/// Dray Cloud's GitHub tokens (#1792) under a real `next dev`, against a
/// faked boat and GitHub. Machines start as a signed-in user for the repo's
/// org (#1820), so both halves need a scratch Postgres they may migrate and
/// write to: `TEST_DATABASE_URL=postgres://… pnpm test`.

const DB = process.env.TEST_DATABASE_URL;
const SECRET = "cloud-secret";
const BOAT_KEY = "boat_test";
const ORG = "dray-cloud-org";
const APP_ID = "123";
const OCTO = 42;
const APP = 1001;
const READONLY = 1002;
const ELSEWHERE = 1003;

const MACHINE_PERMISSIONS = {
  contents: "write",
  pull_requests: "write",
  issues: "write",
  checks: "read",
  statuses: "read",
  actions: "read",
  metadata: "read",
};

const { publicKey, privateKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
const PEM = privateKey.export({ type: "pkcs8", format: "pem" });

const TOKEN = `dra_${randomBytes(24).toString("base64url")}`;
const AUTH_SECRET = "auth-secret-auth-secret-auth-secret";

async function call(base, method, path, { key = TOKEN, body } = {}) {
  const res = await fetch(base + path, {
    method,
    headers: { Authorization: `Bearer ${key}`, "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await res.text();
  return { status: res.status, json: text ? JSON.parse(text) : null };
}

const cloudJson = (sandbox) => JSON.parse(sandbox.files.find((f) => f.path === ".dray/cloud.json").content);

/// A signed-in user in an org on Pro holding the `acme` and `other` owners.
async function account(db, user) {
  const org = `org-${user}`;
  await db.query(`insert into "user" (id, name, email, "emailVerified", "createdAt", "updatedAt") values ($1, 'Test', $2, true, now(), now())`, [
    user,
    `${user}@example.com`,
  ]);
  await db.query(`insert into app_session (id, "userId", "tokenHash", name, app, "createdAt") values ($1, $2, $3, 'test', 'desktop', now())`, [
    `${user}-app`,
    user,
    createHash("sha256").update(TOKEN).digest("hex"),
  ]);
  await db.query(`insert into organization (id, name, slug, "createdAt") values ($1, $1, $1, now())`, [org]);
  await db.query(`insert into member (id, "organizationId", "userId", role, "createdAt") values ($1, $2, $3, 'owner', now())`, [`${org}-m`, org, user]);
  for (const [n, login] of [[1, "acme"], [2, "other"]]) {
    await db.query(`insert into org_github_account (id, "organizationId", "githubAccountId", login, "createdAt") values ($1, $2, $3, $4, now())`, [
      `${org}-gh${n}`,
      org,
      n,
      login,
    ]);
  }
  await db.query(
    `insert into cloud_plan (id, "organizationId", plan, "priceCents", "includedCents", "periodStart", "periodEnd", status, "createdAt", "updatedAt")
     values ($1, $2, 'pro', 10000, 12000, now() - interval '1 day', now() + interval '29 days', 'active', now(), now())`,
    [`${org}-plan`, org],
  );
  return async () => {
    for (const t of ["machine_run", "cloud_machine", "cloud_plan", "org_github_account", "member"]) {
      await db.query(`delete from ${t} where "organizationId" = $1`, [org]);
    }
    await db.query(`delete from organization where id = $1`, [org]);
    await db.query(`delete from "account" where "userId" = $1`, [user]);
    await db.query(`delete from "user" where id = $1`, [user]);
  };
}

function migrate() {
  const run = spawnSync("node_modules/.bin/auth", ["migrate", "--config", "src/lib/auth.ts", "-y"], {
    cwd: new URL("..", import.meta.url),
    env: { ...process.env, DATABASE_URL: DB, BETTER_AUTH_SECRET: AUTH_SECRET },
    encoding: "utf8",
  });
  assert.equal(run.status, 0, run.stdout + run.stderr);
}

/// The boat sandbox under a machine the site answered.
async function sandboxOf(db, boat, json) {
  const { rows } = await db.query(`select "providerId" from cloud_machine where id = $1`, [json.machine.id]);
  return boat.sandboxes.get(rows[0].providerId);
}

describe("without the GitHub App", { skip: !DB && "set TEST_DATABASE_URL to a scratch Postgres" }, () => {
  const USER = `nogh-${randomBytes(4).toString("hex")}`;
  let app, boat, db, drop;
  before(async () => {
    migrate();
    db = new pg.Client({ connectionString: DB });
    await db.connect();
    drop = await account(db, USER);
    boat = await fakeBoat({ key: BOAT_KEY, org: ORG });
    app = await nextDev("/api/app/cloud/machines", {
      DATABASE_URL: DB,
      BETTER_AUTH_SECRET: AUTH_SECRET,
      DRAY_CLOUD_SECRET: SECRET,
      BOAT_API_KEY: BOAT_KEY,
      BOAT_ORG: ORG,
      BOAT_API_URL: boat.url,
      GITHUB_APP_ID: "",
      GITHUB_APP_PRIVATE_KEY: "",
    });
  });
  after(async () => {
    await drop?.();
    await db?.end();
    await app?.stop();
    await boat?.close();
  });

  test("a machine for a repo starts as before, with no grant", async () => {
    const { status, json } = await call(app.base, "POST", "/api/app/cloud/machines", { body: { repo: "acme/app" } });
    assert.equal(status, 200, JSON.stringify(json));
    const s = await sandboxOf(db, boat, json);
    assert.deepEqual(s.labels, { dray: "cloud" });
    assert.equal(cloudJson(s).github, undefined);
  });

  test("a repo that is no slug is refused", async () => {
    for (const repo of ["acme", "acme/app/x", "../etc", "acme/..", 7]) {
      const { status } = await call(app.base, "POST", "/api/app/cloud/machines", { body: { repo } });
      assert.equal(status, 400, String(repo));
    }
  });

  test("signed out is a 401", async () => {
    assert.equal((await call(app.base, "POST", "/api/app/cloud/machines", { key: "dra_nobody", body: { repo: "acme/app" } })).status, 401);
  });

  test("the token route is not there", async () => {
    assert.equal((await call(app.base, "POST", "/api/cloud/github/token", { key: "dgg1.x.y" })).status, 404);
  });
});

describe("with the GitHub App", { skip: !DB && "set TEST_DATABASE_URL to a scratch Postgres" }, () => {
  const USER = `test-${randomBytes(4).toString("hex")}`;
  let app, boat, gh, db, drop;

  before(async () => {
    migrate();
    db = new pg.Client({ connectionString: DB });
    await db.connect();
    drop = await account(db, USER);
    await linkGitHub();

    gh = await fakeGitHub({ appId: APP_ID, publicKey: publicKey.export({ type: "spki", format: "pem" }) });
    gh.installations.set(7, true);
    gh.repos.set(APP, { name: "acme/app", installation: 7 });
    gh.repos.set(READONLY, { name: "acme/readonly", installation: 7 });
    gh.repos.set(ELSEWHERE, { name: "other/repo", installation: 8 });
    gh.users.set(OCTO, { login: "octo", push: new Set([APP, ELSEWHERE]) });

    boat = await fakeBoat({ key: BOAT_KEY, org: ORG });
    app = await nextDev("/api/app/cloud/machines", {
      DATABASE_URL: DB,
      BETTER_AUTH_SECRET: AUTH_SECRET,
      DRAY_CLOUD_SECRET: SECRET,
      BOAT_API_KEY: BOAT_KEY,
      BOAT_ORG: ORG,
      BOAT_API_URL: boat.url,
      GITHUB_API_URL: gh.url,
      GITHUB_APP_ID: APP_ID,
      // Flattened, as an env store keeps it.
      GITHUB_APP_PRIVATE_KEY: PEM.replace(/\n/g, "\\n"),
    });
  });
  after(async () => {
    await drop?.();
    await db?.end();
    await app?.stop();
    await boat?.close();
    await gh?.close();
  });

  async function linkGitHub() {
    await db.query(
      `insert into "account" (id, "accountId", "providerId", "userId", "createdAt", "updatedAt")
       values ($1, $2, 'github', $3, now(), now())`,
      [randomBytes(8).toString("hex"), String(OCTO), USER],
    );
  }
  const unlinkGitHub = () => db.query(`delete from "account" where "userId" = $1`, [USER]);

  const start = (repo) => call(app.base, "POST", "/api/app/cloud/machines", { body: { repo } });
  const token = (grant) => call(app.base, "POST", "/api/cloud/github/token", { key: grant });
  const mints = () => gh.calls.filter((c) => c.path.endsWith("/access_tokens"));

  let machine, grant, rowId;
  test("a machine for a repo the user can push to is bound to it", async () => {
    const { status, json } = await start("acme/app");
    assert.equal(status, 200, JSON.stringify(json));
    machine = await sandboxOf(db, boat, json);
    rowId = json.machine.id;
    const file = cloudJson(machine);
    grant = file.github.grant;
    assert.match(grant, /^dgg1\.[\w-]+\.[\w-]+$/);
    assert.deepEqual(file.github.author, { name: "octo", email: "42+octo@users.noreply.github.com" });
    const claims = JSON.parse(Buffer.from(grant.split(".")[1], "base64url").toString());
    assert.deepEqual({ ...claims, n: "?" }, { v: 1, u: USER, g: OCTO, i: 7, r: APP, s: "acme/app", n: "?" });
    assert.deepEqual(machine.labels, { dray: "cloud", "dray-tag": claims.n });
    // The look-up token read metadata alone and was revoked straight after.
    const [lookup] = mints();
    assert.deepEqual(lookup.body, { repositories: ["app"], permissions: { metadata: "read" } });
    assert.ok([...gh.tokens.values()].every((t) => t.revoked));
  });

  let first;
  test("the grant buys an hour-long token for that one repo, no workflows", async () => {
    const { status, json } = await token(grant);
    assert.equal(status, 200, JSON.stringify(json));
    assert.match(json.token, /^ghs_/);
    assert.equal(json.repo, "acme/app");
    const left = json.expiresAt - Date.now() / 1000;
    assert.ok(left > 3500 && left <= 3600, String(left));
    const held = gh.tokens.get(json.token);
    assert.deepEqual([...held.ids], [APP]);
    assert.deepEqual(held.permissions, MACHINE_PERMISSIONS);
    assert.equal(held.revoked, false);
    assert.deepEqual(mints().at(-1).body, { repository_ids: [APP], permissions: MACHINE_PERMISSIONS });
    first = json.token;
  });

  test("a grant is the only bearer the token route takes", async () => {
    const [p, body, mac] = grant.split(".");
    const claims = JSON.parse(Buffer.from(body, "base64url").toString());
    const forged = Buffer.from(JSON.stringify({ ...claims, r: READONLY })).toString("base64url");
    for (const key of [`${p}.${forged}.${mac}`, TOKEN, "dgg1.x.y", ""]) {
      assert.equal((await token(key)).status, 401, key);
    }
  });

  test("a renamed repo keeps its machine, by id", async () => {
    gh.repos.get(APP).name = "acme/app-renamed";
    const { status, json } = await token(grant);
    assert.equal(status, 200);
    assert.equal(json.repo, "acme/app-renamed");
    assert.notEqual(json.token, first);
    gh.repos.get(APP).name = "acme/app";
  });

  test("a repo the user can't push to is refused at create", async () => {
    const { status, json } = await start("acme/readonly");
    assert.equal(status, 409);
    assert.deepEqual(json, { error: "github", message: "octo can't push to acme/readonly." });
  });

  test("a repo without the app is refused at create", async () => {
    const { status, json } = await start("other/repo");
    assert.equal(status, 409);
    assert.match(json.message, /isn't installed on other\/repo/);
  });

  test("a repo the installation doesn't cover is refused at create, not a 502", async () => {
    // GitHub names the account's installation, then refuses a token for the repo.
    gh.repos.set(1004, { name: "acme/unpicked", installation: 7, unpicked: true });
    const { status, json } = await start("acme/unpicked");
    assert.equal(status, 409);
    assert.match(json.message, /isn't installed on acme\/unpicked/);
  });

  test("push access lost stops the next mint, and its token is revoked", async () => {
    gh.users.get(OCTO).push.delete(APP);
    const { status, json } = await token(grant);
    assert.equal(status, 409);
    assert.equal(json.message, "octo can no longer push to acme/app.");
    const newest = [...gh.tokens.values()].at(-1);
    assert.equal(newest.permissions.contents, "write");
    assert.equal(newest.revoked, true, "minted for the check, never handed over");
    gh.users.get(OCTO).push.add(APP);
  });

  test("the app taken off the repo stops the next mint", async () => {
    gh.repos.get(APP).installation = 9;
    const { status, json } = await token(grant);
    assert.equal(status, 409);
    assert.match(json.message, /no longer reaches acme\/app/);
    gh.repos.get(APP).installation = 7;
  });

  test("an unlinked GitHub account stops the next mint and the next create", async () => {
    await unlinkGitHub();
    const minted = await token(grant);
    assert.equal(minted.status, 409);
    assert.match(minted.json.message, /no longer linked/);
    const started = await start("acme/app");
    assert.equal(started.status, 409);
    assert.match(started.json.message, /^Link GitHub/);
    await linkGitHub();
    assert.equal((await token(grant)).status, 200);
  });

  test("a bot's machine asks a token per repo, for its org's GitHub accounts alone", async () => {
    const started = await call(app.base, "POST", "/api/app/cloud/machines", { body: { kind: "bot", task: "Ops" } });
    assert.equal(started.status, 200, JSON.stringify(started.json));
    const botId = started.json.machine.id;
    const { rows } = await db.query(`select "providerId" from cloud_machine where id = $1`, [botId]);
    const sandbox = rows[0].providerId;
    assert.equal(cloudJson(boat.sandboxes.get(sandbox)).github?.grant, undefined, "no grant at create");
    const ask = (id, box, repo) =>
      call(app.base, "POST", "/api/cloud/github/repo-token", { key: createHmac("sha256", SECRET).update(`machine:${id}`).digest("hex"), body: { sandbox: box, repo } });

    const minted = await ask(botId, sandbox, "acme/app");
    assert.equal(minted.status, 200, JSON.stringify(minted.json));
    assert.equal(minted.json.repo, "acme/app");
    assert.deepEqual([...gh.tokens.get(minted.json.token).ids], [APP]);
    const elsewhere = await ask(botId, sandbox, "stranger/app");
    assert.equal(elsewhere.status, 409);
    assert.match(elsewhere.json.message, /isn't one of this organization's GitHub accounts/);
    assert.equal((await ask(botId, sandbox, "acme/readonly")).status, 409, "push access still checked");
    assert.equal((await ask(rowId, machine.id, "acme/app")).json?.error, "not_a_bot");
  });

  test("a stopped or deleted machine's grant is dead", async () => {
    machine.state = "archived";
    assert.equal((await token(grant)).status, 409);
    machine.state = "ready";
    assert.equal((await token(grant)).status, 200);
    assert.equal((await call(app.base, "DELETE", `/api/app/cloud/machines/${rowId}`)).status, 200);
    const { status, json } = await token(grant);
    assert.equal(status, 409);
    assert.equal(json.message, "This machine is no longer part of Dray Cloud.");
  });

  test("GitHub out of reach is a 502, not a refusal", async () => {
    const { json } = await start("acme/app");
    const live = cloudJson(await sandboxOf(db, boat, json)).github.grant;
    await gh.close();
    const { status, json: body } = await token(live);
    assert.equal(status, 502);
    assert.equal(body.error, "github_unavailable");
  });
});

test("a PEM flattened to one line, by spaces or by \\n, still signs", async () => {
  const { readPem } = await import("../src/lib/cloud/github-app.ts");
  const { createSign } = await import("node:crypto");
  const { privateKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
  const pem = privateKey.export({ type: "pkcs1", format: "pem" });
  for (const flat of [pem, pem.replace(/\n/g, " "), pem.replace(/\n/g, "\\n")]) {
    assert.equal(readPem(flat), pem);
    assert.ok(createSign("RSA-SHA256").update("x").sign(readPem(flat)).length > 0);
  }
});
