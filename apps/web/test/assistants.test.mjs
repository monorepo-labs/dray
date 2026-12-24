import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, createHmac, createPublicKey, randomBytes, verify } from "node:crypto";
import { get } from "node:http";
import { registerHooks } from "node:module";
import { after, before, describe, test } from "node:test";
import pg from "pg";
import { nextDev } from "./next-dev.mjs";

/// drayhq.com as the sign-in server for the one MCP address (#874), under a
/// real `next dev`: registering, the browser sign-in, link and code, and what
/// the service is told about a token. Needs a scratch Postgres it may migrate
/// and write to: `TEST_DATABASE_URL=postgres://… pnpm test`.

const DB = process.env.TEST_DATABASE_URL;
const MCP = "https://mcp.example.com";
const AUTH_SECRET = "auth-secret-auth-secret-auth-secret";
const SERVICE_SECRET = "service-secret-service-secret";
const DAY = 86400;
const hash = (s) => createHash("sha256").update(s).digest("hex");
const form = (o) => new URLSearchParams(o);

describe("assistants", { skip: !DB && "set TEST_DATABASE_URL to a scratch Postgres" }, () => {
  const tag = randomBytes(4).toString("hex");
  const USER = `ma-${tag}`;
  const OTHER = `mb-${tag}`;
  const HOME = `home-${tag}`;
  const WORK = `work-${tag}`;
  const LINK = `drs_${tag}-mac`;
  const APP = `dra_${tag}`;
  let app, db, lib;

  /// The browser going to `path`. Not `fetch`, which marks itself as a
  /// script's request and is answered with JSON in place of a redirect.
  const visit = (path, cookie = USER) =>
    new Promise((done, fail) => {
      const headers = { accept: "text/html", ...(cookie && { cookie: cookieOf(cookie) }) };
      get(new URL(path, app.base), { headers }, (res) => {
        let text = "";
        res.on("data", (d) => (text += d)).on("end", () => done({ status: res.statusCode, to: res.headers.location ?? "", text }));
      }).on("error", fail);
    });
  /// What the allow page's action hands on: the reader's own headers.
  const as = (id) => new Headers({ cookie: cookieOf(id), origin: app.base });
  /// A page's own call back to the site.
  const say = (path, body, cookie = USER) =>
    post(path, body, { cookie: cookieOf(cookie), origin: app.base, accept: "application/json" });
  const cookieOf = (id) => {
    const token = `session-${id}`;
    const sig = createHmac("sha256", AUTH_SECRET).update(token).digest("base64");
    return `better-auth.session_token=${encodeURIComponent(`${token}.${sig}`)}`;
  };
  const post = async (path, body, headers = {}) => {
    const json = !(body instanceof URLSearchParams);
    const res = await fetch(app.base + path, {
      method: "POST",
      headers: { ...(json && { "content-type": "application/json" }), ...headers },
      body: json ? JSON.stringify(body) : body,
    });
    const text = await res.text();
    return { status: res.status, body: text.startsWith("{") ? JSON.parse(text) : text };
  };
  const ask = (token) => post("/api/mcp/session", { token }, { authorization: `Bearer ${SERVICE_SECRET}` });
  const register = (extra) => post("/api/auth/oauth2/register", { client_name: "Grok", token_endpoint_auth_method: "none", ...extra });

  /// The allow page, as an assistant opens it in its reader's browser.
  async function openPage({ clientId, redirect, scope, resource = MCP, cookie = USER }) {
    const verifier = randomBytes(32).toString("base64url");
    const asked = form({
      response_type: "code",
      client_id: clientId,
      redirect_uri: redirect,
      state: "st",
      resource,
      code_challenge: createHash("sha256").update(verifier).digest("base64url"),
      code_challenge_method: "S256",
      ...(scope && { scope }),
    });
    const { to: page } = await visit(`/api/auth/oauth2/authorize?${asked}`, cookie);
    assert.match(page, /\/connect\?/, "the reader is always asked");
    const { text: shown } = await visit(page, cookie);
    return { verifier, shown, query: new URL(page, app.base).search.slice(1) };
  }

  /// A whole browser sign-in, as an assistant and its reader's browser do it.
  async function signIn({ readOnly = false, servers = "any", ...how }) {
    const { clientId, redirect, resource = MCP, cookie = USER } = how;
    const { verifier, shown, query } = await openPage(how);
    const back = new URL(await lib.answerQuery(query, true, { readOnly, servers }, as(cookie)));
    const token = await post(
      "/api/auth/oauth2/token",
      form({
        grant_type: "authorization_code",
        code: back.searchParams.get("code"),
        redirect_uri: redirect,
        client_id: clientId,
        code_verifier: verifier,
        resource,
      }),
    );
    return { back, shown, ...token };
  }
  const refresh = (clientId, token, resource) =>
    post("/api/auth/oauth2/token", form({ grant_type: "refresh_token", client_id: clientId, refresh_token: token, ...(resource && { resource }) }));

  /// Until `n` statements here are held up by another.
  async function waitsOnALock(n = 1) {
    const watch = new pg.Client({ connectionString: DB });
    await watch.connect();
    for (let i = 0; i < 100; i++) {
      const { rowCount } = await watch.query(`select 1 from pg_stat_activity where datname = current_database() and wait_event_type = 'Lock'`);
      if (rowCount >= n) break;
      await new Promise((r) => setTimeout(r, 20));
    }
    await watch.end();
  }

  /// A link and code, approved as the page's action does.
  async function byCode(name, { readOnly = false, servers = "any" } = {}) {
    const start = await post("/api/mcp/device", form({ client_name: name }));
    assert.equal(start.status, 200, JSON.stringify(start.body));
    const waiting = await post("/api/mcp/device/token", form({ device_code: start.body.device_code }));
    assert.equal(waiting.body.error, "authorization_pending");
    assert.match((await visit(start.body.verification_uri_complete)).text, new RegExp(name));
    assert.equal(await lib.answerCode(start.body.user_code, true, { readOnly, servers }, as(USER)), true);
    await db.query(`update "deviceCode" set "lastPolledAt" = null where "userCode" = $1`, [start.body.user_code.replace("-", "")]);
    assert.match(start.body.user_code, /^\w{4}-\w{4}$/);
    return post("/api/mcp/device/token", form({ device_code: start.body.device_code }));
  }

  before(async () => {
    const env = { DATABASE_URL: DB, BETTER_AUTH_SECRET: AUTH_SECRET, MCP_ORIGIN: MCP, MCP_SERVICE_SECRET: SERVICE_SECRET };
    const migrate = spawnSync("node_modules/.bin/auth", ["migrate", "--config", "src/lib/auth.ts", "-y"], {
      cwd: new URL("..", import.meta.url),
      env: { ...process.env, ...env },
      encoding: "utf8",
    });
    assert.equal(migrate.status, 0, migrate.stdout + migrate.stderr);
    db = new pg.Client({ connectionString: DB });
    await db.connect();
    await db.query(`delete from push_rate`);
    for (const id of [USER, OTHER]) {
      await db.query(
        `insert into "user" (id, name, email, "emailVerified", "createdAt", "updatedAt") values ($1, 'Sam', $2, true, now(), now())`,
        [id, `${id}@example.com`],
      );
      await db.query(
        `insert into session (id, token, "userId", "expiresAt", "createdAt", "updatedAt") values ($1, $1, $2, now() + interval '7 days', now(), now())`,
        [`session-${id}`, id],
      );
      for (const org of id === USER ? [HOME, WORK] : []) {
        await db.query(`insert into organization (id, name, slug, "createdAt") values ($1, $1, $1, now())`, [org]);
        await db.query(`insert into member (id, "organizationId", "userId", role, "createdAt") values ($1, $1, $2, 'owner', now())`, [org, id]);
        await db.query(
          `insert into server (id, "organizationId", name, "linkedBy", "linkedAt", "tokenHash", "lastUsedAt") values ($1, $1, $2, $3, now(), $4, now())`,
          [org, org === HOME ? "Mac" : "Box", id, hash(org === HOME ? LINK : `drs_${org}`)],
        );
        await db.query(`insert into server_access (id, "serverId", "userId") values ($1, $1, $2)`, [org, id]);
      }
    }
    await db.query(`insert into app_session (id, "userId", "tokenHash", name, app, "createdAt") values ($1, $2, $3, 'Mac', 'desktop', now())`, [
      APP,
      USER,
      hash(APP),
    ]);
    app = await nextDev("/api/mcp/ticket", (base) => ({ ...env, BETTER_AUTH_URL: base }));
    // The allow page answers through a server action, which has no address to
    // post to, so what it calls is called here. Next resolves its imports
    // without an extension; Node wants one.
    Object.assign(process.env, env, { BETTER_AUTH_URL: app.base });
    registerHooks({
      resolve: (what, ctx, next) => next(/^\.\.?\/[^.]+$/.test(what) && ctx.parentURL?.includes("/src/lib/") ? `${what}.ts` : what, ctx),
    });
    lib = await import("../src/lib/assistants.ts");
  });

  after(async () => {
    await app?.stop();
    await db?.query(`delete from organization where id = any($1)`, [[HOME, WORK]]);
    await db?.query(`delete from "user" where id = any($1)`, [[USER, OTHER]]);
    await db?.end();
    if (lib) await (await import("../src/lib/db.ts")).pool.end();
  });

  test("the Servers page keeps each server's allow list", async () => {
    const { text } = await visit(`/app/${HOME}/servers`);
    assert.match(text, /1 person can connect assistants/);
    assert.match(text, />Access</);
  });

  test("says how to sign in, at the issuer's own address", async () => {
    const meta = await (await fetch(`${app.base}/.well-known/oauth-authorization-server/api/auth`)).json();
    assert.equal(meta.issuer, `${app.base}/api/auth`);
    assert.equal(meta.registration_endpoint, `${app.base}/api/auth/oauth2/register`);
    assert.deepEqual(meta.code_challenge_methods_supported, ["S256"]);
    assert.equal(meta.client_id_metadata_document_supported, true);
    assert.equal(meta.authorization_response_iss_parameter_supported, true);
    assert.ok(meta.grant_types_supported.includes("refresh_token"));
    assert.ok(!meta.grant_types_supported.includes("client_credentials"));
  });

  test("takes Grok's cursor:// return address", async () => {
    const redirect = "cursor://anysphere.cursor-mcp/oauth/callback";
    const client = await register({ redirect_uris: [redirect] });
    assert.equal(client.status, 201, JSON.stringify(client.body));
    const got = await signIn({ clientId: client.body.client_id, redirect });
    assert.equal(`${got.back.protocol}//${got.back.host}${got.back.pathname}`, redirect);
    assert.equal(got.back.searchParams.get("state"), "st");
    assert.equal(got.back.searchParams.get("iss"), `${app.base}/api/auth`);
    assert.match(got.shown, /cursor:\/\/anysphere\.cursor-mcp/);
    assert.equal(got.status, 200, JSON.stringify(got.body));
    assert.match(got.body.access_token, /^dma_/);
    assert.ok(got.body.refresh_token, "stays signed in without asking for offline_access");
  });

  test("takes a loopback return on whatever port the agent got", async () => {
    const client = await register({ client_name: "Codex", redirect_uris: ["http://127.0.0.1:1455/callback"] });
    const got = await signIn({ clientId: client.body.client_id, redirect: "http://127.0.0.1:60123/callback" });
    assert.equal(got.back.port, "60123");
    assert.match(got.shown, />This computer</);
    assert.doesNotMatch(got.shown, />127\.0\.0\.1/);
    assert.equal(got.status, 200, JSON.stringify(got.body));
    // Any port, but no other path and no other host.
    for (const redirect of ["http://127.0.0.1:1455/other", "https://evil.example/callback"]) {
      const asked = form({ response_type: "code", client_id: client.body.client_id, redirect_uri: redirect, code_challenge: "x".repeat(43), code_challenge_method: "S256" });
      const { to } = await visit(`/api/auth/oauth2/authorize?${asked}`);
      assert.ok(!to.startsWith(redirect) && !to.includes("/connect?"), to);
    }
  });

  test("gives an agent that can't refresh one token that lasts while used", async () => {
    const got = await byCode("Shell agent");
    assert.equal(got.status, 200, JSON.stringify(got.body));
    assert.equal(got.body.refresh_token, undefined);
    assert.equal(got.body.expires_in, 30 * DAY);
    const life = async () =>
      (await db.query(`select extract(epoch from "expiresAt" - now())::int as left, "sessionId" from "oauthAccessToken" where "clientId" = (select "clientId" from "oauthClient" where name = 'Shell agent' order by "createdAt" desc limit 1)`)).rows[0];
    assert.ok((await life()).left > 29 * DAY);
    assert.equal((await life()).sessionId, null, "signing out of the site must not end it");
    // Twenty days unused, then used: thirty more.
    await db.query(`update "oauthAccessToken" set "expiresAt" = now() + interval '10 days' where "refreshId" is null`);
    await db.query(`update "oauthConsent" set "updatedAt" = now() - interval '20 days' where "userId" = $1`, [USER]);
    assert.equal((await ask(got.body.access_token)).status, 200);
    assert.ok((await life()).left > 29 * DAY);
  });

  test("tells the service who, what and where, with a permit per server", async () => {
    const client = await register({ redirect_uris: ["https://grok.example/cb"] });
    const { body } = await signIn({ clientId: client.body.client_id, redirect: "https://grok.example/cb" });
    const { status, body: said } = await ask(body.access_token);
    assert.equal(status, 200);
    assert.equal(said.person.id, USER);
    assert.equal(said.access, "full");
    assert.deepEqual(said.servers.map((s) => s.name), ["Box", "Mac"]);
    const [head, claims, sig] = said.servers[1].permit.split(".");
    const { keys } = await (await fetch(`${app.base}/api/auth/jwks`)).json();
    const kid = JSON.parse(Buffer.from(head, "base64url")).kid;
    const key = createPublicKey({ key: keys.find((k) => k.kid === kid), format: "jwk" });
    assert.ok(verify(null, Buffer.from(`${head}.${claims}`), key, Buffer.from(sig, "base64url")));
    const permit = JSON.parse(Buffer.from(claims, "base64url"));
    assert.equal(permit.use, "mcp-permit");
    assert.equal(permit.aud, HOME);
    assert.equal(permit.sub, USER);
    assert.equal(permit.access, "full");
    assert.equal(permit.iss, app.base);
    assert.equal(permit.exp - permit.iat, 60);

    assert.equal((await post("/api/mcp/session", { token: body.access_token })).status, 403);
    assert.equal((await post("/api/mcp/session", { token: body.access_token }, { authorization: "Bearer nope" })).status, 403);
    assert.equal((await ask("dma_nope")).status, 401);
  });

  test("Read only holds, whatever the assistant asks for later", async () => {
    const client = await register({ redirect_uris: ["https://grok.example/cb"] });
    const id = client.body.client_id;
    const { body } = await signIn({ clientId: id, redirect: "https://grok.example/cb", readOnly: true });
    assert.equal((await ask(body.access_token)).body.access, "read");
    const next = await refresh(id, body.refresh_token);
    assert.equal(next.status, 200, JSON.stringify(next.body));
    assert.equal((await ask(next.body.access_token)).body.access, "read");
    // Full once, narrowed on a later sign-in: the older token follows.
    const full = await signIn({ clientId: id, redirect: "https://grok.example/cb" });
    assert.equal((await ask(full.body.access_token)).body.access, "full");
    await signIn({ clientId: id, redirect: "https://grok.example/cb", readOnly: true });
    assert.equal((await ask(full.body.access_token)).body.access, "read");
  });

  const ADDRESSES = [MCP, `${MCP}/`, `${MCP}/mcp`];
  const namedBy = async (clientId) =>
    (await db.query(`select resources from "oauthAccessToken" where "clientId" = $1 union all select resources from "oauthRefreshToken" where "clientId" = $1`, [clientId])).rows.map((r) => [r.resources].flat());

  test("signs in and refreshes at the root, with its slash or without, and at /mcp", async () => {
    for (const resource of ADDRESSES) {
      const client = await register({ redirect_uris: ["https://grok.example/cb"] });
      const id = client.body.client_id;
      const got = await signIn({ clientId: id, redirect: "https://grok.example/cb", resource });
      assert.equal(got.status, 200, `${resource} ${JSON.stringify(got.body)}`);
      assert.equal((await ask(got.body.access_token)).status, 200, resource);
      // However it writes the address from then on, or leaves it out.
      let token = got.body.refresh_token;
      for (const later of [...ADDRESSES, undefined]) {
        const next = await refresh(id, token, later);
        assert.equal(next.status, 200, `${resource} then ${later}: ${JSON.stringify(next.body)}`);
        assert.equal((await ask(next.body.access_token)).status, 200, `${resource} then ${later}`);
        token = next.body.refresh_token;
      }
      for (const named of await namedBy(id)) assert.deepEqual(named, [`${MCP}/mcp`]);
      assert.equal((await refresh(id, token, "https://other.example")).body.error, "invalid_target");
    }
    const { rows } = await db.query(`select identifier from "oauthResource" where identifier like $1`, [`${MCP}%`]);
    assert.deepEqual(rows, [{ identifier: `${MCP}/mcp` }], "the root is a way to write it, not a row of its own");
  });

  test("refuses a sign-in for any other address", async () => {
    const client = await register({ redirect_uris: ["https://grok.example/cb"] });
    for (const resource of ["https://other.example", `${MCP}/other`, `${MCP}.evil.example`]) {
      const asked = form({ response_type: "code", client_id: client.body.client_id, redirect_uri: "https://grok.example/cb", resource, code_challenge: "x".repeat(43), code_challenge_method: "S256" });
      const { to } = await visit(`/api/auth/oauth2/authorize?${asked}`);
      assert.match(to, /error=invalid_target/, resource);
    }
  });

  test("a connection made before the root was an address goes on as it was", async () => {
    const client = await register({ redirect_uris: ["https://claude.example/cb"] });
    const id = client.body.client_id;
    // What the site wrote then: rows naming /mcp, whichever way they were asked for.
    const secret = (kind) => `${kind}-${tag}`.padEnd(32, "x");
    const stored = (kind) => createHash("sha256").update(secret(kind)).digest("base64url");
    const named = JSON.stringify([`${MCP}/mcp`]);
    const scopes = JSON.stringify(["dray:read", "dray:full", "offline_access"]);
    await db.query(
      `insert into "oauthConsent" (id, "clientId", "userId", resources, scopes, "createdAt", "updatedAt") values ($1, $2, $3, $4, $5, now(), now())`,
      [`old-${tag}`, id, USER, named, scopes],
    );
    await db.query(`insert into connection_server (id, "connectionId") values ($1, $1)`, [`old-${tag}`]);
    await db.query(
      `insert into "oauthRefreshToken" (id, token, "clientId", "userId", resources, scopes, "createdAt", "expiresAt") values ($1, $2, $3, $4, $5, $6, now(), now() + interval '20 days')`,
      [`old-${tag}`, stored("refresh"), id, USER, named, scopes],
    );
    await db.query(
      `insert into "oauthAccessToken" (id, token, "clientId", "userId", "refreshId", resources, scopes, "createdAt", "expiresAt") values ($1, $2, $3, $4, $1, $5, $6, now(), now() + interval '1 hour')`,
      [`old-${tag}`, stored("access"), id, USER, named, scopes],
    );
    assert.equal((await ask(`dma_${secret("access")}`)).status, 200);
    const next = await refresh(id, `dmr_${secret("refresh")}`, `${MCP}/mcp`);
    assert.equal(next.status, 200, JSON.stringify(next.body));
    assert.equal((await ask(next.body.access_token)).status, 200);
    const again = await refresh(id, next.body.refresh_token);
    assert.equal((await ask(again.body.access_token)).status, 200);
  });

  test("a client asking for a code itself may name the root too", async () => {
    const grant = "urn:ietf:params:oauth:grant-type:device_code";
    const client = await register({ client_name: "Device", grant_types: [grant] });
    for (const resource of ADDRESSES) {
      const code = await post("/api/auth/device/code", form({ client_id: client.body.client_id, scope: "dray:read", resource }));
      assert.equal(code.status, 200, `${resource} ${JSON.stringify(code.body)}`);
    }
    const other = await post("/api/auth/device/code", form({ client_id: client.body.client_id, scope: "dray:read", resource: "https://other.example" }));
    assert.equal(other.body.error, "invalid_target");
  });

  test("one sign-in allowed in two tabs at once is one assistant", async () => {
    const client = await register({ client_name: "Twice", redirect_uris: ["https://grok.example/cb"] });
    const how = { clientId: client.body.client_id, redirect: "https://grok.example/cb" };
    const pages = [await openPage(how), await openPage(how)];
    // Both held at the moment each would add its own.
    await db.query("begin");
    await db.query(`select 1 from "oauthClient" where "clientId" = $1 for update`, [how.clientId]);
    const both = Promise.all(pages.map(({ query }) => lib.answerQuery(query, true, { readOnly: false, servers: "any" }, as(USER))));
    await waitsOnALock(2);
    await db.query("commit");
    await both;
    const { rows } = await db.query(`select id from "oauthConsent" where "clientId" = $1`, [how.clientId]);
    assert.equal(rows.length, 1);
  });

  test("two pages allowed at once leave one page's choices whole", async () => {
    const client = await register({ client_name: "Mixed", redirect_uris: ["https://grok.example/cb"] });
    const how = { clientId: client.body.client_id, redirect: "https://grok.example/cb", scope: "dray:read dray:full offline_access" };
    await signIn(how);
    const picks = [{ readOnly: true, servers: "any" }, { readOnly: false, servers: [HOME] }];
    for (let n = 0; n < 5; n++) {
      const pages = [await openPage(how), await openPage(how)];
      await Promise.all(pages.map(({ query }, i) => lib.answerQuery(query, true, picks[i], as(USER))));
      const { rows } = await db.query(
        `select k.scopes, array(select "serverId" from connection_server where "connectionId" = k.id) as servers
           from "oauthConsent" k where "clientId" = $1`,
        [how.clientId],
      );
      assert.equal(rows.length, 1);
      const won = picks[JSON.stringify(rows[0].scopes).includes("full") ? 1 : 0];
      assert.deepEqual(rows[0].servers, won.servers === "any" ? [null] : won.servers);
    }
  });

  test("an allow that fails leaves the next page as it was", async () => {
    const client = await register({ redirect_uris: ["https://grok.example/cb"] });
    const { query } = await openPage({ clientId: client.body.client_id, redirect: "https://grok.example/cb" });
    await assert.rejects(lib.answerQuery(`${query}x`, true, { readOnly: false, servers: [HOME] }, as(USER)));
    assert.equal((await lib.offeredServers(USER, client.body.client_id)).chosen, "any");
  });

  test("the cleanup leaves an assistant whose allow page is open", async () => {
    const client = await register({ redirect_uris: ["https://grok.example/cb"] });
    const clientId = client.body.client_id;
    await db.query(`update "oauthClient" set "createdAt" = now() - interval '2 days', "updatedAt" = null where "clientId" = $1`, [clientId]);
    const { query } = await openPage({ clientId, redirect: "https://grok.example/cb" });
    // Starting a code runs the cleanup.
    await post("/api/mcp/device", form({ client_name: "Other" }));
    const to = await lib.answerQuery(query, true, { readOnly: false, servers: "any" }, as(USER));
    assert.ok(new URL(to).searchParams.get("code"));
  });

  test("a lost refresh answer can be asked for again", async () => {
    const client = await register({ redirect_uris: ["https://grok.example/cb"] });
    const { body } = await signIn({ clientId: client.body.client_id, redirect: "https://grok.example/cb" });
    const first = await refresh(client.body.client_id, body.refresh_token);
    const again = await refresh(client.body.client_id, body.refresh_token);
    assert.equal(again.body.refresh_token, first.body.refresh_token);
  });

  test("two refreshes of one token at once both stay signed in", async () => {
    const client = await register({ redirect_uris: ["https://grok.example/cb"] });
    const { body } = await signIn({ clientId: client.body.client_id, redirect: "https://grok.example/cb" });
    const both = await Promise.all([0, 1].map(() => refresh(client.body.client_id, body.refresh_token)));
    assert.deepEqual(both.map((r) => r.status), [200, 200], JSON.stringify(both.map((r) => r.body)));
    assert.equal(both[0].body.refresh_token, both[1].body.refresh_token);
    assert.equal((await refresh(client.body.client_id, "dmr_nope")).status, 400);
  });

  test("an assistant signed out mid-refresh stays out when it is connected again", async () => {
    const client = await register({ redirect_uris: ["https://grok.example/cb"] });
    const at = { clientId: client.body.client_id, redirect: "https://grok.example/cb" };
    const { body } = await signIn(at);
    // Holds the refresh between spending its token and writing the next.
    await db.query(`create function slow_${tag}() returns trigger language plpgsql as $f$ begin perform pg_sleep(1.5); return new; end $f$`);
    await db.query(`create trigger slow_${tag} before insert on "oauthRefreshToken" for each row when (new."clientId" = '${at.clientId}') execute function slow_${tag}()`);
    let old;
    try {
      const waiting = refresh(at.clientId, body.refresh_token);
      for (let i = 0; i < 100; i++) {
        const { rowCount } = await db.query(`select 1 from "oauthRefreshToken" where "clientId" = $1 and revoked is not null`, [at.clientId]);
        if (rowCount) break;
        await new Promise((r) => setTimeout(r, 20));
      }
      const { rows } = await db.query(`select id from "oauthConsent" where "clientId" = $1`, [at.clientId]);
      assert.equal(await lib.signOutAssistant(USER, rows[0].id), true);
      old = (await waiting).body;
    } finally {
      await db.query(`drop function slow_${tag} cascade`);
    }
    const now = await signIn(at);
    assert.equal((await ask(now.body.access_token)).status, 200);
    if (old.access_token) assert.equal((await ask(old.access_token)).status, 401);
    if (old.refresh_token) assert.equal((await refresh(at.clientId, old.refresh_token)).status, 400);
  });

  test("two changes to an assistant's servers at once leave one of them, never both", async () => {
    await byCode("Pulled agent");
    const { rows } = await db.query(`select k.id from "oauthConsent" k join "oauthClient" c on c."clientId" = k."clientId" where c.name = 'Pulled agent'`);
    for (let i = 0; i < 20; i++) {
      await lib.pickServers(USER, rows[0].id, [WORK]);
      await Promise.all([lib.pickServers(USER, rows[0].id, "any"), lib.pickServers(USER, rows[0].id, [HOME])]);
      const left = await db.query(`select "serverId" from connection_server where "connectionId" = $1`, [rows[0].id]);
      assert.equal(left.rowCount, 1, JSON.stringify(left.rows));
    }
  });

  test("a code allowed on two pages at once takes one page's choices whole", async () => {
    const picks = [{ readOnly: true, servers: [HOME] }, { readOnly: false, servers: "any" }];
    for (let n = 0; n < 5; n++) {
      const name = `Twice agent ${n}`;
      const { body } = await post("/api/mcp/device", form({ client_name: name }));
      const said = await Promise.all(picks.map((pick) => lib.answerCode(body.user_code, true, pick, as(USER))));
      assert.equal(said.filter(Boolean).length, 1, "one page is told it was already answered");
      const { rows } = await db.query(
        `select k.id, k.scopes, d.scope, d.status from "oauthConsent" k
           join "oauthClient" c on c."clientId" = k."clientId" join "deviceCode" d on d."oauthClientId" = c."clientId" where c.name = $1`,
        [name],
      );
      assert.equal(rows.length, 1);
      const won = picks[said.indexOf(true)];
      assert.equal(rows[0].status, "approved");
      assert.equal(!rows[0].scope.includes("full"), won.readOnly);
      assert.equal(!JSON.stringify(rows[0].scopes).includes("full"), won.readOnly);
      const reached = await db.query(`select "serverId" as id from connection_server where "connectionId" = $1`, [rows[0].id]);
      assert.deepEqual(reached.rows.map((r) => r.id), won.servers === "any" ? [null] : won.servers);
    }
  });

  test("two codes of one assistant are one connection, with the last one's servers", async () => {
    const first = (await post("/api/mcp/device", form({ client_name: "Again agent" }))).body;
    const { rows } = await db.query(`select "clientId" from "oauthClient" where name = 'Again agent'`);
    const { auth } = await import("../src/lib/auth.ts");
    const codes = [first.user_code];
    for (let n = 0; n < 2; n++) {
      const code = await auth.api.deviceCode({ body: { client_id: rows[0].clientId, scope: "dray:read dray:full" } });
      codes.push(code.user_code);
    }
    const allow = (code, servers) => lib.answerCode(code, true, { readOnly: false, servers }, as(USER));
    assert.deepEqual(await Promise.all(codes.slice(0, 2).map((code) => allow(code, "any"))), [true, true]);
    assert.equal(await allow(codes[2], [HOME]), true);
    const held = await db.query(
      `select p."serverId" as id from "oauthConsent" k left join connection_server p on p."connectionId" = k.id where k."clientId" = $1`,
      [rows[0].clientId],
    );
    assert.deepEqual(held.rows.map((r) => r.id), [HOME]);
  });

  test("signing out of the site leaves an assistant signed in", async () => {
    await db.query(
      `insert into session (id, token, "userId", "expiresAt", "createdAt", "updatedAt") values ($1, $2, $3, now() + interval '7 days', now(), now())`,
      [`session-${tag}-x`, `session-${tag}-x`, USER],
    );
    const client = await register({ redirect_uris: ["https://grok.example/cb"] });
    const { body } = await signIn({ clientId: client.body.client_id, redirect: "https://grok.example/cb", cookie: `${tag}-x` });
    assert.equal((await say("/api/auth/sign-out", {}, `${tag}-x`)).status, 200);
    const next = await refresh(client.body.client_id, body.refresh_token);
    assert.equal(next.status, 200, JSON.stringify(next.body));
    assert.equal((await ask(next.body.access_token)).status, 200);
  });

  test("a person off the list or out of the org loses that server at once", async () => {
    const { body } = await byCode("Dropped agent");
    const names = async () => (await ask(body.access_token)).body.servers.map((s) => s.name);
    await db.query(`delete from member where "organizationId" = $1`, [WORK]);
    assert.deepEqual(await names(), ["Mac"]);
    await db.query(`insert into member (id, "organizationId", "userId", role, "createdAt") values ($1, $1, $2, 'owner', now())`, [WORK, USER]);
    assert.deepEqual(await names(), ["Box", "Mac"]);
    await db.query(`delete from server_access where "serverId" = $1`, [HOME]);
    assert.deepEqual(await names(), ["Box"]);
    await db.query(`insert into server_access (id, "serverId", "userId") values ($1, $1, $2)`, [HOME, USER]);
  });

  test("a connection reaches the servers picked for it and no others", async () => {
    const { body } = await byCode("Picky agent", { servers: [HOME, "someone-elses"] });
    const names = async () => (await ask(body.access_token)).body.servers.map((s) => s.name);
    assert.deepEqual(await names(), ["Mac"]);
    const app_ = { authorization: `Bearer ${APP}`, "content-type": "application/json" };
    const { assistants } = await (await fetch(`${app.base}/api/mcp/assistants`, { headers: app_ })).json();
    const mine = assistants.find((a) => a.name === "Picky agent");
    assert.deepEqual(mine.servers, [HOME]);
    const pick = (servers, headers = app_) =>
      fetch(`${app.base}/api/mcp/assistants/${mine.id}`, { method: "PATCH", headers, body: JSON.stringify({ servers }) });
    // Changed without connecting again, on the very next call.
    assert.equal((await pick([WORK])).status, 204);
    assert.deepEqual(await names(), ["Box"]);
    assert.equal((await pick([])).status, 204);
    assert.deepEqual(await names(), []);
    assert.equal((await pick([HOME, WORK])).status, 204);
    assert.deepEqual(await names(), ["Box", "Mac"]);
    assert.equal((await pick("all")).status, 400);
    assert.equal((await pick([HOME], { ...app_, authorization: "Bearer dra_nope" })).status, 401);
    assert.equal(await lib.pickServers(OTHER, mine.id, []), false, "somebody else's connection");
    // A pick outlives an org the person is out of for now, and is no way in.
    await db.query(`delete from member where "organizationId" = $1`, [WORK]);
    assert.equal((await pick([HOME])).status, 204);
    assert.deepEqual(await names(), ["Mac"]);
    await db.query(`insert into member (id, "organizationId", "userId", role, "createdAt") values ($1, $1, $2, 'owner', now())`, [WORK, USER]);
    assert.deepEqual(await names(), ["Box", "Mac"]);
  });

  test("a server unlinked as it is picked costs only itself", async () => {
    const gone = `gone-${tag}`;
    await db.query(
      `insert into server (id, "organizationId", name, "linkedBy", "linkedAt", "tokenHash", "lastUsedAt") values ($1, $2, 'Old', $3, now(), $1, now())`,
      [gone, HOME, USER],
    );
    await db.query(`insert into server_access (id, "serverId", "userId") values ($1, $1, $2)`, [gone, USER]);
    const { body } = await byCode("Picker");
    const { id } = (await lib.assistantsOf(USER)).find((a) => a.name === "Picker");
    await db.query("begin");
    await db.query(`delete from server where id = $1`, [gone]);
    const picked = lib.pickServers(USER, id, [gone, WORK]).catch((e) => e);
    await waitsOnALock();
    await db.query("commit");
    assert.equal(await picked, true);
    assert.deepEqual((await ask(body.access_token)).body.servers.map((s) => s.id), [WORK]);
  });

  test("any of my servers takes in one linked later, only selected ones doesn't", async () => {
    const any = await byCode("Open agent");
    const some = await byCode("Closed agent", { servers: [HOME] });
    const names = async (got) => (await ask(got.body.access_token)).body.servers.map((s) => s.name);
    assert.deepEqual([await names(any), await names(some)], [["Box", "Mac"], ["Mac"]]);
    const NEW = `new-${tag}`;
    await db.query(`insert into server (id, "organizationId", name, "linkedBy", "linkedAt", "tokenHash") values ($1, $2, 'New', $3, now(), $1)`, [NEW, HOME, USER]);
    assert.deepEqual(await names(any), ["Box", "Mac"], "linked, but the person isn't on its Access list");
    await db.query(`insert into server_access (id, "serverId", "userId") values ($1, $1, $2)`, [NEW, USER]);
    assert.deepEqual([await names(any), await names(some)], [["Box", "Mac", "New"], ["Mac"]]);

    // Switched both ways without connecting again.
    const app_ = { authorization: `Bearer ${APP}`, "content-type": "application/json" };
    const listed = async (name) =>
      (await (await fetch(`${app.base}/api/mcp/assistants`, { headers: app_ })).json()).assistants.find((a) => a.name === name);
    const pick = async (name, servers) =>
      (await fetch(`${app.base}/api/mcp/assistants/${(await listed(name)).id}`, { method: "PATCH", headers: app_, body: JSON.stringify({ servers }) })).status;
    assert.equal((await listed("Open agent")).servers, "any");
    assert.equal(await pick("Open agent", [NEW]), 204);
    assert.deepEqual((await listed("Open agent")).servers, [NEW]);
    assert.deepEqual(await names(any), ["New"]);
    assert.equal(await pick("Closed agent", "any"), 204);
    assert.deepEqual(await names(some), ["Box", "Mac", "New"]);
    const { rows } = await db.query(`select "serverId" from connection_server where "connectionId" = $1`, [(await listed("Closed agent")).id]);
    assert.deepEqual(rows, [{ serverId: null }], "the ticks go with the switch");

    // The last ticked server unlinked: nothing left, never everything.
    await db.query(`delete from server where id = $1`, [NEW]);
    assert.deepEqual(await names(any), []);
    assert.deepEqual((await listed("Open agent")).servers, []);
  });

  test("a consent posted past the allow page reaches nothing", async () => {
    const { body } = await register({ redirect_uris: ["https://grok.example/cb"] });
    const asked = form({ response_type: "code", client_id: body.client_id, redirect_uri: "https://grok.example/cb", code_challenge: "x".repeat(43), code_challenge_method: "S256" });
    const { to } = await visit(`/api/auth/oauth2/authorize?${asked}`);
    const said = await say("/api/auth/oauth2/consent", { accept: true, oauth_query: new URL(to, app.base).search.slice(1) });
    assert.match(said.body.url, /code=/);
    const { rows } = await db.query(`select id from "oauthConsent" where "clientId" = $1`, [body.client_id]);
    assert.deepEqual(await lib.serversFor(USER, rows[0].id), []);
  });

  test("the app lists the assistants, and signing one out ends it", async () => {
    const { body } = await byCode("Listed agent", { readOnly: true });
    const list = async () =>
      (await (await fetch(`${app.base}/api/mcp/assistants`, { headers: { authorization: `Bearer ${APP}` } })).json());
    const said = await list();
    assert.equal(said.url, MCP);
    assert.deepEqual(said.servers, [
      { id: WORK, name: "Box", org: WORK },
      { id: HOME, name: "Mac", org: HOME },
    ]);
    const mine = said.assistants.find((a) => a.name === "Listed agent");
    assert.equal(mine.access, "read");
    assert.deepEqual(Object.keys(mine).sort(), ["access", "connectedAt", "id", "name", "servers", "usedAt"]);
    const drop = (token) => fetch(`${app.base}/api/mcp/assistants/${mine.id}`, { method: "DELETE", headers: { authorization: `Bearer ${token}` } });
    assert.equal((await drop("dra_nope")).status, 401);
    assert.equal((await ask(body.access_token)).status, 200);
    assert.equal((await drop(APP)).status, 204);
    assert.equal((await ask(body.access_token)).status, 401);
    assert.ok(!(await list()).assistants.some((a) => a.id === mine.id));
  });

  test("a signed-out assistant connects again with the registration it kept, for 90 days", async () => {
    const at = { redirect: "https://grok.example/cb" };
    const added = async () => (await register({ redirect_uris: [at.redirect] })).body.client_id;
    const [kept, spent, idle, never] = [await added(), await added(), await added(), await added()];
    const left = async () => {
      // Asking for a code is what clears.
      await post("/api/mcp/device", form({ client_name: "Sweeper" }));
      const { rows } = await db.query(`select "clientId" as id from "oauthClient" where "clientId" = any($1)`, [[kept, spent, idle, never]]);
      return new Set(rows.map((r) => r.id));
    };
    const tokens = {};
    for (const id of [kept, spent, idle]) tokens[id] = (await signIn({ clientId: id, ...at })).body;
    const back = (days, ids, column) =>
      db.query(`update "oauthClient" set ${column} = now() - make_interval(days => $1) where "clientId" = any($2)`, [days, ids]);
    await back(200, [kept, spent, idle, never], `"createdAt"`);
    await back(200, [kept, spent, idle, never], `"updatedAt"`);
    for (const id of [kept, spent]) {
      const { rows } = await db.query(`select id from "oauthConsent" where "clientId" = $1`, [id]);
      assert.equal(await lib.signOutAssistant(USER, rows[0].id), true);
      assert.equal((await ask(tokens[id].access_token)).status, 401);
      assert.equal((await refresh(id, tokens[id].refresh_token)).status, 400);
    }
    // Last used 40 days ago, so its tokens have lapsed and its connection goes.
    await db.query(`delete from "oauthRefreshToken" where "clientId" = $1`, [idle]);
    await db.query(`delete from "oauthAccessToken" where "clientId" = $1`, [idle]);
    await db.query(`update "oauthConsent" set "updatedAt" = now() - interval '40 days' where "clientId" = $1`, [idle]);
    assert.deepEqual(await left(), new Set([kept, spent, idle]), "one nobody ever connected goes in a day");
    assert.equal((await db.query(`select 1 from "oauthConsent" where "clientId" = $1`, [idle])).rowCount, 0);

    await back(89, [kept], `"updatedAt"`);
    await back(91, [spent], `"updatedAt"`);
    await db.query(`update "oauthClient" set "updatedAt" = "updatedAt" - interval '51 days' where "clientId" = $1`, [idle]);
    assert.deepEqual(await left(), new Set([kept]), "90 days from the sign-out, or from the last use");

    const again = await signIn({ clientId: kept, ...at });
    assert.equal((await ask(again.body.access_token)).status, 200);
    assert.equal((await ask(tokens[kept].access_token)).status, 401);
    // Connected, it stays however old.
    await back(200, [kept], `"updatedAt"`);
    assert.deepEqual(await left(), new Set([kept]));
  });

  test("a code can only be answered by the account that opened it", async () => {
    const { body } = await post("/api/mcp/device", form({ client_name: "Borrowed" }));
    // One with no servers isn't tied to it: they may be about to switch.
    assert.match((await visit(body.verification_uri_complete, OTHER)).text, /You have no servers yet/);
    assert.match((await visit(body.verification_uri_complete)).text, /Borrowed/);
    assert.equal(await lib.openCode(body.user_code, as(OTHER)), null);
    assert.equal(await lib.answerCode(body.user_code, true, { readOnly: false, servers: "any" }, as(OTHER)), false);
  });

  test("signed out, the request survives the trip through sign-in", async () => {
    const client = await register({ redirect_uris: ["https://grok.example/cb"] });
    const asked = form({ response_type: "code", client_id: client.body.client_id, redirect_uri: "https://grok.example/cb", state: "keep", code_challenge: "x".repeat(43), code_challenge_method: "S256" });
    const first = await visit(`/api/auth/oauth2/authorize?${asked}`, null);
    const to = new URL((await visit(first.to, null)).to);
    assert.equal(to.pathname, "/login");
    const next = to.searchParams.get("next");
    assert.match(next, /^\/api\/auth\/oauth2\/authorize\?/);
    assert.ok(!/[?&](sig|ba_\w+)=/.test(next));
    assert.match((await visit(next)).to, /\/connect\?.*state=keep/);
  });

  test("a linked server gets a ticket, an unlinked one doesn't", async () => {
    const got = await post("/api/mcp/ticket", {}, { authorization: `Bearer ${LINK}` });
    assert.equal(got.status, 200);
    assert.equal(got.body.url, MCP);
    const claims = JSON.parse(Buffer.from(got.body.ticket.split(".")[1], "base64url"));
    assert.deepEqual([claims.use, claims.sub, claims.aud, claims.exp - claims.iat], ["mcp-link", HOME, MCP, 600]);
    assert.equal((await post("/api/mcp/ticket", {}, { authorization: "Bearer drs_nope" })).status, 401);
  });
});
