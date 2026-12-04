import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, createHmac, randomBytes } from "node:crypto";
import { after, before, describe, test } from "node:test";
import pg from "pg";
import { fakeBoat } from "./fake-boat.mjs";
import { nextDev } from "./next-dev.mjs";

/// Bring-your-own sandbox (#1798) under a real `next dev`, against a faked
/// boat: connecting by API key and by OAuth, testing, listing, removing, and
/// the Dray Cloud provider built from a user's own connection. Needs a scratch
/// Postgres it may migrate and write to: `TEST_DATABASE_URL=postgres://… pnpm test`.

const DB = process.env.TEST_DATABASE_URL;
const AUTH_SECRET = "auth-secret-auth-secret-auth-secret";
const VAULT_KEY = randomBytes(32).toString("base64");
const BOAT_KEY = `boat_${randomBytes(18).toString("base64url")}`;
const OTHER_KEY = `boat_${randomBytes(18).toString("base64url")}`;
const IMAGE = "bsh_drayshared";
const OAUTH = { clientId: "boatapp_dray", clientSecret: "client-secret" };

describe("sandbox connections", { skip: !DB && "set TEST_DATABASE_URL to a scratch Postgres" }, () => {
  const USER = `byo-${randomBytes(4).toString("hex")}`;
  const STRANGER = `byo-${randomBytes(4).toString("hex")}`;
  const APP_TOKEN = `dra_${randomBytes(24).toString("base64url")}`;
  const STRANGER_TOKEN = `dra_${randomBytes(24).toString("base64url")}`;
  let app, boat, db, cookie;

  async function call(method, path, { token = APP_TOKEN, body, headers = {} } = {}) {
    const res = await fetch(app.base + path, {
      method,
      redirect: "manual",
      headers: { ...(token && { Authorization: `Bearer ${token}` }), "Content-Type": "application/json", ...headers },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const text = await res.text();
    let json = null;
    try {
      json = text ? JSON.parse(text) : null;
    } catch {}
    return { status: res.status, json, text, location: res.headers.get("location") };
  }

  const row = async (user = USER) =>
    (await db.query(`select * from sandbox_connection where "userId" = $1 and provider = 'boat'`, [user])).rows[0];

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
        `insert into "user" (id, name, email, "emailVerified", "createdAt", "updatedAt") values ($1, 'Test', $2, true, now(), now())`,
        [id, `${id}@example.com`],
      );
      await db.query(`insert into app_session (id, "userId", "tokenHash", name, app, "createdAt") values ($1, $2, $3, 'test', 'desktop', now())`, [
        `${id}-app`,
        id,
        createHash("sha256").update(token).digest("hex"),
      ]);
    }
    // A browser's Better Auth session, signed the way its cookie is.
    const session = randomBytes(16).toString("hex");
    await db.query(
      `insert into session (id, token, "userId", "expiresAt", "createdAt", "updatedAt") values ($1, $2, $3, now() + interval '1 hour', now(), now())`,
      [`${USER}-web`, session, USER],
    );
    const signature = createHmac("sha256", AUTH_SECRET).update(session).digest("base64");
    cookie = `better-auth.session_token=${encodeURIComponent(`${session}.${signature}`)}`;

    boat = await fakeBoat({ key: BOAT_KEY, login: "octo", images: [IMAGE], oauth: OAUTH });
    boat.keys.add(OTHER_KEY);
    app = await nextDev("/api/sandbox-connections", {
      DATABASE_URL: DB,
      BETTER_AUTH_SECRET: AUTH_SECRET,
      DRAY_VAULT_KEY: VAULT_KEY,
      BOAT_API_URL: boat.url,
      BOAT_OAUTH_URL: boat.oauthUrl,
      BOAT_OAUTH_CLIENT_ID: OAUTH.clientId,
      BOAT_OAUTH_CLIENT_SECRET: OAUTH.clientSecret,
      BOAT_BYO_IMAGE: IMAGE,
    });
  });

  after(async () => {
    await app?.stop();
    await boat?.close();
    for (const id of [USER, STRANGER]) await db?.query(`delete from "user" where id = $1`, [id]);
    await db?.end();
  });

  test("signed out is a 401, an unknown provider a 404", async () => {
    assert.equal((await call("GET", "/api/sandbox-connections", { token: null })).status, 401);
    assert.equal((await call("GET", "/api/sandbox-connections", { token: "dra_nobody" })).status, 401);
    assert.equal((await call("PUT", "/api/sandbox-connections/vercel", { body: { apiKey: BOAT_KEY } })).status, 404);
  });

  test("a key that is no boat key, or that boat refuses, is never saved", async () => {
    const shape = await call("PUT", "/api/sandbox-connections/boat", { body: { apiKey: "sk-nope" } });
    assert.deepEqual([shape.status, shape.json.error], [400, "invalid_key_shape"]);
    const refused = await call("PUT", "/api/sandbox-connections/boat", { body: { apiKey: `boat_${"x".repeat(24)}` } });
    assert.deepEqual([refused.status, refused.json.error], [400, "invalid_key"]);
    const org = await call("PUT", "/api/sandbox-connections/boat", { body: { apiKey: BOAT_KEY, org: "someone-else" } });
    assert.deepEqual([org.status, org.json.error], [400, "org_refused"]);
    assert.equal(await row(), undefined);
  });

  test("a key boat takes is saved sealed, and never answered back", async () => {
    const put = await call("PUT", "/api/sandbox-connections/boat", { body: { apiKey: ` ${BOAT_KEY} ` } });
    assert.equal(put.status, 200, put.text);
    assert.equal(put.json.connection.method, "api_key");
    assert.equal(put.json.connection.account, "octo");
    assert.equal(put.json.connection.hint, BOAT_KEY.slice(-4));
    assert.ok(put.json.connection.checkedAt);
    assert.ok(!put.text.includes(BOAT_KEY));

    const saved = await row();
    assert.ok(saved.secret.startsWith("v1."));
    assert.ok(!saved.secret.includes(BOAT_KEY));

    const list = await call("GET", "/api/sandbox-connections");
    assert.equal(list.status, 200);
    assert.deepEqual(list.json.connections.map((c) => [c.provider, c.method, c.account]), [["boat", "api_key", "octo"]]);
    assert.deepEqual(list.json.providers, [{ id: "boat", apiKey: true, oauth: true }]);
    assert.ok(!list.text.includes(BOAT_KEY) && !list.text.includes(saved.secret));
  });

  test("a browser signed in to the site reaches the same connections", async () => {
    const list = await call("GET", "/api/sandbox-connections", { token: null, headers: { cookie } });
    assert.equal(list.status, 200, list.text);
    assert.equal(list.json.connections.length, 1);
  });

  test("another user sees none of it, and their row cannot open this one's secret", async () => {
    const list = await call("GET", "/api/sandbox-connections", { token: STRANGER_TOKEN });
    assert.deepEqual(list.json.connections, []);
    assert.equal((await call("POST", "/api/sandbox-connections/boat/test", { token: STRANGER_TOKEN })).status, 404);
    // A secret copied onto another user's row is bound to its owner.
    const { secret } = await row();
    await db.query(
      `insert into sandbox_connection (id, "userId", provider, method, secret, "createdAt", "updatedAt") values ($1, $2, 'boat', 'api_key', $3, now(), now())`,
      [`${STRANGER}-copy`, STRANGER, secret],
    );
    const asked = boat.calls.length;
    const stolen = await call("POST", "/api/sandbox-connections/boat/test", { token: STRANGER_TOKEN });
    assert.equal(stolen.status, 500);
    assert.equal(boat.calls.length, asked, "nothing reached boat for the copy");
    await db.query(`delete from sandbox_connection where "userId" = $1`, [STRANGER]);
  });

  test("test asks boat again, and says why once boat stops taking the key", async () => {
    await db.query(`update sandbox_connection set "checkedAt" = null where "userId" = $1`, [USER]);
    const ok = await call("POST", "/api/sandbox-connections/boat/test");
    assert.equal(ok.status, 200, ok.text);
    assert.ok(ok.json.connection.checkedAt);
    boat.keys.delete(BOAT_KEY);
    const gone = await call("POST", "/api/sandbox-connections/boat/test");
    assert.deepEqual([gone.status, gone.json.error], [400, "invalid_key"]);
    assert.ok(await row(), "a failed test keeps the connection");
    const listed = await call("GET", "/api/sandbox-connections");
    assert.equal(listed.json.connections[0].lastError, "invalid_key", "the list says it stopped working");
    boat.keys.add(BOAT_KEY);
    const back = await call("POST", "/api/sandbox-connections/boat/test");
    assert.equal(back.json.connection.lastError, null);
  });

  test("boat out of reach says nothing about the key", async () => {
    boat.dropNext();
    const down = await call("POST", "/api/sandbox-connections/boat/test");
    assert.deepEqual([down.status, down.json.error], [502, "provider_unreachable"]);
    assert.equal((await row()).lastError, null);
  });

  test("the user's own boat account is a Dray Cloud provider, on their key and Dray's shared image", async () => {
    Object.assign(process.env, { DATABASE_URL: DB, DRAY_VAULT_KEY: VAULT_KEY, BOAT_API_URL: boat.url, BOAT_BYO_IMAGE: IMAGE });
    const { providerForUser } = await import("../src/lib/cloud/connections.ts");
    const { pool } = await import("../src/lib/db.ts");
    try {
      const pending = [];
      const provider = await providerForUser(USER, "boat", (task) => pending.push(task()));
      const m = await provider.create([{ path: ".dray/serve-token", content: "t" }]);
      await Promise.all(pending);
      const sandbox = boat.sandboxes.get(m.id);
      assert.equal(sandbox.owner, BOAT_KEY);
      assert.equal(sandbox.from, IMAGE);
      assert.deepEqual((await provider.list()).map((x) => x.id), [m.id]);
      await provider.delete(m);
      assert.equal(await providerForUser(STRANGER, "boat", () => {}), null);
    } finally {
      await pool.end();
    }
  });

  test("a second key replaces the first, and remove forgets it", async () => {
    const put = await call("PUT", "/api/sandbox-connections/boat", { body: { apiKey: OTHER_KEY } });
    assert.equal(put.json.connection.hint, OTHER_KEY.slice(-4));
    assert.equal((await db.query(`select count(*)::int as n from sandbox_connection where "userId" = $1`, [USER])).rows[0].n, 1);
    assert.equal((await call("DELETE", "/api/sandbox-connections/boat")).status, 204);
    assert.equal((await call("DELETE", "/api/sandbox-connections/boat")).status, 404);
    assert.equal((await call("POST", "/api/sandbox-connections/boat/test")).status, 404);
  });

  test("OAuth: start needs a browser session, and sends it to boat with PKCE", async () => {
    const signedOut = await call("GET", "/api/sandbox-connections/boat/oauth", { token: null });
    assert.equal(signedOut.status, 302);
    assert.match(signedOut.location, /\/login\?next=%2Fapi%2Fsandbox-connections%2Fboat%2Foauth$/);
    const start = await call("GET", "/api/sandbox-connections/boat/oauth", { token: null, headers: { cookie } });
    assert.equal(start.status, 302, start.text);
    const to = new URL(start.location);
    assert.equal(to.origin + to.pathname, `${boat.oauthUrl}/authorize`);
    assert.equal(to.searchParams.get("redirect_uri"), `${app.base}/api/sandbox-connections/boat/oauth/callback`);
    assert.match(to.searchParams.get("scope"), /sandbox\.create/);
    assert.ok(!to.searchParams.get("scope").includes("exec"));
  });

  async function connectByOAuth() {
    const start = await call("GET", "/api/sandbox-connections/boat/oauth", { token: null, headers: { cookie } });
    const to = new URL(start.location);
    const code = boat.authorize(start.location);
    const state = to.searchParams.get("state");
    return call("GET", `/api/sandbox-connections/boat/oauth/callback?code=${code}&state=${state}`, { token: null, headers: { cookie } });
  }

  test("OAuth: the callback saves the grant, once, for the browser that started it", async () => {
    const start = await call("GET", "/api/sandbox-connections/boat/oauth", { token: null, headers: { cookie } });
    const state = new URL(start.location).searchParams.get("state");
    const code = boat.authorize(start.location);
    const elsewhere = await call("GET", `/api/sandbox-connections/boat/oauth/callback?code=${code}&state=${state}`, { token: null });
    assert.match(elsewhere.location, /result=failed&error=wrong_user/);
    const replay = await call("GET", `/api/sandbox-connections/boat/oauth/callback?code=${code}&state=${state}`, { token: null, headers: { cookie } });
    assert.match(replay.location, /result=failed&error=invalid_state/, "a state is good once");
    assert.equal(await row(), undefined);

    const done = await connectByOAuth();
    assert.match(done.location, /\/app\/account\?sandbox=boat&result=connected$/);
    const saved = await row();
    assert.equal(saved.method, "oauth");
    assert.equal(saved.account, "octo");
    assert.match(saved.scope, /sandbox\.read/);
    assert.ok(!saved.secret.includes("boat_oauth") && !saved.secret.includes("boatrt_"));
  });

  test("OAuth: a lapsing token is refreshed by one request, however many arrive", async () => {
    await db.query(`update sandbox_connection set "accessExpiresAt" = now() - interval '1 minute' where "userId" = $1`, [USER]);
    const before = boat.grants.refreshed;
    const answers = await Promise.all([1, 2, 3, 4].map(() => call("POST", "/api/sandbox-connections/boat/test")));
    assert.deepEqual(answers.map((a) => a.status), [200, 200, 200, 200], answers.map((a) => a.text).join("\n"));
    assert.equal(boat.grants.refreshed - before, 1);
    assert.equal(boat.grants.reused, 0, "no used refresh token went back to boat");
    assert.ok((await row()).accessExpiresAt > new Date());
  });

  test("OAuth: a grant boat has ended is noted as needing a reconnect", async () => {
    const held = await row();
    await db.query(`update sandbox_connection set "accessExpiresAt" = now() - interval '1 minute' where "userId" = $1`, [USER]);
    const saved = new Map(boat.refreshes);
    boat.refreshes.clear();
    const ended = await call("POST", "/api/sandbox-connections/boat/test");
    assert.deepEqual([ended.status, ended.json.error], [401, "reconnect"]);
    assert.equal((await row()).lastError, "reconnect");
    for (const [k, v] of saved) boat.refreshes.set(k, v);
    await db.query(`update sandbox_connection set "accessExpiresAt" = $2, "lastError" = null where "userId" = $1`, [USER, held.accessExpiresAt]);
  });

  test("OAuth: a cancelled consent saves nothing, and remove revokes the grant", async () => {
    const start = await call("GET", "/api/sandbox-connections/boat/oauth", { token: null, headers: { cookie } });
    const state = new URL(start.location).searchParams.get("state");
    const cancelled = await call("GET", `/api/sandbox-connections/boat/oauth/callback?error=access_denied&state=${state}`, { token: null, headers: { cookie } });
    assert.match(cancelled.location, /result=cancelled/);
    assert.equal((await row()).method, "oauth", "the earlier grant stays");

    const revokedBefore = boat.grants.revoked.length;
    assert.equal((await call("DELETE", "/api/sandbox-connections/boat")).status, 204);
    assert.equal(boat.grants.revoked.length - revokedBefore, 1);
    assert.match(boat.grants.revoked.at(-1), /^boatrt_/);
  });

  test("no key ever reaches the server's log", () => {
    const log = app.log();
    for (const k of [BOAT_KEY, OTHER_KEY, "boat_oauth", "boatrt_"]) assert.ok(!log.includes(k), `log carries ${k.slice(0, 10)}`);
  });
});
