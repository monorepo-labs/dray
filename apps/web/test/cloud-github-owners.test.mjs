import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, generateKeyPairSync, randomBytes } from "node:crypto";
import { after, before, describe, test } from "node:test";
import pg from "pg";
import { fakeGitHub } from "./fake-github.mjs";
import { nextDev } from "./next-dev.mjs";

/// Linking a GitHub owner to a Dray org (#1810, schema review finding 17)
/// under a real `next dev`, against a faked GitHub: proved per org, the
/// install kept once per owner. Needs a scratch Postgres it may migrate and
/// write to: `TEST_DATABASE_URL=postgres://… pnpm test`.

const DB = process.env.TEST_DATABASE_URL;
const AUTH_SECRET = "auth-secret-auth-secret-auth-secret";
const APP_ID = "4242";
const { publicKey, privateKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
const PEM = privateKey.export({ type: "pkcs8", format: "pem" });

describe("GitHub owners of an org", { skip: !DB && "set TEST_DATABASE_URL to a scratch Postgres" }, () => {
  const tag = randomBytes(4).toString("hex");
  const ADMIN = `gha-${tag}`;
  const MEMBER = `ghm-${tag}`;
  const ORG = `gho-${tag}`;
  const SECOND = `gho2-${tag}`;
  const TOKENS = { [ADMIN]: `dra_${randomBytes(24).toString("base64url")}`, [MEMBER]: `dra_${randomBytes(24).toString("base64url")}` };
  // GitHub ids, made unique per run since they are unique columns.
  const base = 100000 + Math.floor(Math.random() * 800000) * 10;
  const OCTO = base + 1;
  const ACME = base + 2;
  const OTHER = base + 3;
  let app, gh, db;

  async function call(method, path, { user = ADMIN, body } = {}) {
    const res = await fetch(app.base + path, {
      method,
      headers: { Authorization: `Bearer ${TOKENS[user]}`, "Content-Type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const text = await res.text();
    return { status: res.status, json: text ? JSON.parse(text) : null, text };
  }
  const link = (org, login, user) => call("POST", `/api/app/cloud/orgs/${org}/github`, { user, body: { login } });

  before(async () => {
    const migrate = spawnSync("node_modules/.bin/auth", ["migrate", "--config", "src/lib/auth.ts", "-y"], {
      cwd: new URL("..", import.meta.url),
      env: { ...process.env, DATABASE_URL: DB, BETTER_AUTH_SECRET: AUTH_SECRET },
      encoding: "utf8",
    });
    assert.equal(migrate.status, 0, migrate.stdout + migrate.stderr);
    db = new pg.Client({ connectionString: DB });
    await db.connect();
    for (const [id, githubId] of [[ADMIN, OCTO], [MEMBER, null]]) {
      await db.query(`insert into "user" (id, name, email, "emailVerified", "createdAt", "updatedAt") values ($1, 'T', $2, true, now(), now())`, [
        id,
        `${id}@example.com`,
      ]);
      await db.query(`insert into app_session (id, "userId", "tokenHash", name, app, "createdAt") values ($1, $2, $3, 't', 'desktop', now())`, [
        `${id}-app`,
        id,
        createHash("sha256").update(TOKENS[id]).digest("hex"),
      ]);
      if (githubId) {
        await db.query(
          `insert into "account" (id, "accountId", "providerId", "userId", "createdAt", "updatedAt") values ($1, $2, 'github', $3, now(), now())`,
          [`${id}-gh`, String(githubId), id],
        );
      }
    }
    for (const org of [ORG, SECOND]) {
      await db.query(`insert into organization (id, name, slug, "createdAt") values ($1, $1, $1, now())`, [org]);
      await db.query(`insert into member (id, "organizationId", "userId", role, "createdAt") values ($1, $2, $3, 'owner', now())`, [`${org}-a`, org, ADMIN]);
    }
    await db.query(`insert into member (id, "organizationId", "userId", role, "createdAt") values ($1, $2, $3, 'member', now())`, [`${ORG}-m`, ORG, MEMBER]);

    gh = await fakeGitHub({ appId: APP_ID, publicKey: publicKey.export({ type: "spki", format: "pem" }) });
    for (const id of [7, 8, 9]) gh.installations.set(id, true);
    gh.users.set(OCTO, { login: `octo-${tag}`, push: new Set() });
    gh.owners.set(`octo-${tag}`, { id: OCTO, login: `octo-${tag}`, type: "User", installation: 7 });
    gh.owners.set(`acme-${tag}`, { id: ACME, login: `acme-${tag}`, type: "Organization", installation: 8 });
    gh.owners.set(`other-${tag}`, { id: OTHER, login: `other-${tag}`, type: "Organization", installation: 9 });
    gh.admins.set(`acme-${tag}`, new Set([OCTO]));

    app = await nextDev("/api/app/cloud", {
      DATABASE_URL: DB,
      BETTER_AUTH_SECRET: AUTH_SECRET,
      DRAY_VAULT_KEY: randomBytes(32).toString("base64"),
      GITHUB_API_URL: gh.url,
      GITHUB_APP_ID: APP_ID,
      GITHUB_APP_PRIVATE_KEY: PEM.replace(/\n/g, "\\n"),
    });
  });

  after(async () => {
    await app?.stop();
    await gh?.close();
    await db?.query(`delete from github_installation where "githubAccountId" = any($1)`, [[OCTO, ACME, OTHER]]);
    for (const org of [ORG, SECOND]) await db?.query(`delete from organization where id = $1`, [org]);
    for (const id of [ADMIN, MEMBER]) await db?.query(`delete from "user" where id = $1`, [id]);
    await db?.end();
  });

  const held = async (org) =>
    (await db.query(`select login, "verifiedBy" from org_github_account where "organizationId" = $1 order by login`, [org])).rows;

  test("only an owner or admin of the Dray org may link, and only a login", async () => {
    assert.equal((await link(ORG, `octo-${tag}`, MEMBER)).status, 403);
    assert.equal((await link(ORG, "not a login")).status, 400);
    assert.equal((await link(`nobody-${tag}`, `octo-${tag}`)).status, 404);
  });

  test("an owner the app isn't on, or one the user doesn't hold on GitHub, is refused", async () => {
    const missing = await link(ORG, `ghost-${tag}`);
    assert.deepEqual([missing.status, missing.json.error], [409, "github"]);
    const notAdmin = await link(ORG, `other-${tag}`);
    assert.equal(notAdmin.status, 409);
    assert.match(notAdmin.json.message, /aren't an admin/);
    assert.deepEqual(await held(ORG), []);
  });

  test("the user's own account and a GitHub org they administer link, proved by them", async () => {
    assert.equal((await link(ORG, `octo-${tag}`)).status, 200);
    const org = await link(ORG, `acme-${tag}`);
    assert.deepEqual([org.status, org.json.type], [200, "Organization"]);
    assert.deepEqual(await held(ORG), [
      { login: `acme-${tag}`, verifiedBy: ADMIN },
      { login: `octo-${tag}`, verifiedBy: ADMIN },
    ]);
  });

  test("one GitHub owner in two orgs keeps one install, read by both", async () => {
    assert.equal((await link(SECOND, `acme-${tag}`)).status, 200);
    const { rows } = await db.query(`select "installationId" from github_installation where "githubAccountId" = $1`, [ACME]);
    assert.deepEqual(rows.map((r) => Number(r.installationId)), [8]);
    const account = await call("GET", "/api/app/cloud");
    const integration = (id) => account.json.orgs.find((o) => o.id === id).integration.find((i) => i.login === `acme-${tag}`);
    assert.equal(integration(ORG).installed, true);
    assert.equal(integration(SECOND).installed, true);
  });

  test("unlinking drops the org's hold and leaves the install for the other org", async () => {
    const out = await call("DELETE", `/api/app/cloud/orgs/${SECOND}/github/acme-${tag}`);
    assert.deepEqual(out.json, { removed: true });
    assert.deepEqual(await held(SECOND), []);
    const { rowCount } = await db.query(`select 1 from github_installation where "githubAccountId" = $1`, [ACME]);
    assert.equal(rowCount, 1);
  });
});
