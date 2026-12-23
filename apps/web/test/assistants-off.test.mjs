import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHmac, randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { after, before, describe, test } from "node:test";
import pg from "pg";
import { nextDev } from "./next-dev.mjs";

/// The site with no `MCP_ORIGIN`, as production runs until assistants are
/// switched on (#874): nothing about them shows, answers or writes. Needs the
/// same scratch Postgres as `assistants.test.mjs`.

const DB = process.env.TEST_DATABASE_URL;
const SECRET = "auth-secret-auth-secret-auth-secret";

describe("assistants, switched off", { skip: !DB && "set TEST_DATABASE_URL to a scratch Postgres" }, () => {
  const tag = randomBytes(4).toString("hex");
  const OWNER = `oa-${tag}`;
  const MEMBER = `ob-${tag}`;
  const ORG = `off-${tag}`;
  let app, db;

  const cookie = () => {
    const sig = createHmac("sha256", SECRET).update(OWNER).digest("base64");
    return `better-auth.session_token=${encodeURIComponent(`${OWNER}.${sig}`)}`;
  };
  const visit = async (path, init = {}) => {
    const res = await fetch(app.base + path, { redirect: "manual", ...init, headers: { cookie: cookie(), ...init.headers } });
    return { status: res.status, to: res.headers.get("location"), text: await res.text() };
  };
  const allowed = async () =>
    (await db.query(`select "userId" from server_access where "serverId" = $1 order by 1`, [ORG])).rows.map((r) => r.userId);

  before(async () => {
    const env = { DATABASE_URL: DB, BETTER_AUTH_SECRET: SECRET, MCP_ORIGIN: "", MCP_SERVICE_SECRET: "" };
    const migrate = spawnSync("node_modules/.bin/auth", ["migrate", "--config", "src/lib/auth.ts", "-y"], {
      cwd: new URL("..", import.meta.url),
      env: { ...process.env, ...env },
      encoding: "utf8",
    });
    assert.equal(migrate.status, 0, migrate.stdout + migrate.stderr);
    db = new pg.Client({ connectionString: DB });
    await db.connect();
    await db.query(`insert into organization (id, name, slug, "createdAt") values ($1, $1, $1, now())`, [ORG]);
    for (const [id, role] of [[OWNER, "owner"], [MEMBER, "member"]]) {
      await db.query(
        `insert into "user" (id, name, email, "emailVerified", "createdAt", "updatedAt") values ($1, 'Sam', $2, true, now(), now())`,
        [id, `${id}@example.com`],
      );
      await db.query(`insert into member (id, "organizationId", "userId", role, "createdAt") values ($1, $2, $1, $3, now())`, [id, ORG, role]);
    }
    await db.query(
      `insert into session (id, token, "userId", "expiresAt", "createdAt", "updatedAt") values ($1, $1, $1, now() + interval '7 days', now(), now())`,
      [OWNER],
    );
    await db.query(
      `insert into server (id, "organizationId", name, "linkedBy", "linkedAt", "tokenHash", "lastUsedAt") values ($1, $1, 'Mac', $2, now(), $1, now())`,
      [ORG, OWNER],
    );
    await db.query(`insert into server_access (id, "serverId", "userId") values ($1, $1, $2)`, [ORG, OWNER]);
    app = await nextDev("/api/link/server", (base) => ({ ...env, BETTER_AUTH_URL: base }));
  });

  after(async () => {
    await app?.stop();
    await db?.query(`delete from organization where id = $1`, [ORG]);
    await db?.query(`delete from "user" where id = any($1)`, [[OWNER, MEMBER]]);
    await db?.end();
  });

  test("the Servers page has no allow list, nor the members it would name", async () => {
    const { status, text } = await visit(`/app/${ORG}/servers`);
    assert.equal(status, 200);
    assert.match(text, />Rename</);
    // The whole answer, what the page hands its scripts included.
    for (const said of ["can connect assistants", ">Access<", `${MEMBER}@example.com`]) assert.ok(!text.includes(said), said);
  });

  test("no other page names an assistant, and theirs aren't there", async () => {
    assert.doesNotMatch((await visit("/app/account")).text, /assistants?\b/i);
    assert.doesNotMatch((await visit("/robots.txt")).text, /connect/);
    assert.equal((await visit("/login?error=invalid_request", { headers: { cookie: "" } })).status, 200);
    for (const path of ["/connect", "/connect/code?user_code=ABCD-EFGH", "/connect/refused", "/connect/login"]) {
      const { status, text } = await visit(path);
      assert.equal(status, 404, path);
      assert.doesNotMatch(text, /Connect an assistant/, path);
    }
  });

  test("none of their routes answers", async () => {
    for (const path of ["/.well-known/oauth-authorization-server/api/auth", "/api/mcp/assistants", "/api/auth/jwks", "/api/auth/oauth2/authorize"])
      assert.equal((await visit(path)).status, 404, path);
    for (const path of ["device", "device/token", "session", "ticket"])
      assert.equal((await visit(`/api/mcp/${path}`, { method: "POST" })).status, 404, path);
    for (const method of ["PATCH", "DELETE"]) assert.equal((await visit("/api/mcp/assistants/x", { method })).status, 404, method);
  });

  test("none of their server actions runs", async () => {
    // Visited above, so `next dev` has built each page with its actions.
    const manifest = JSON.parse(readFileSync(new URL("../.next/dev/server/server-reference-manifest.json", import.meta.url), "utf8"));
    const idOf = (name) => Object.entries(manifest.node).find(([, a]) => a.exportedName === name)?.[0];
    const run = (name, path, args) => {
      const id = idOf(name);
      assert.ok(id, `${name} is a server action`);
      return visit(path, { method: "POST", headers: { "next-action": id, origin: app.base, "content-type": "text/plain;charset=UTF-8" }, body: JSON.stringify(args) });
    };
    const servers = `/app/${ORG}/servers`;
    // One that stays, so a 404 below is the switch and not a call made wrong.
    assert.equal((await run("renameServer", servers, [ORG, "Renamed"])).status, 200);
    assert.equal((await db.query(`select name from server where id = $1`, [ORG])).rows[0].name, "Renamed");

    assert.equal((await run("setServerAccess", servers, [ORG, MEMBER, true])).status, 404);
    assert.equal((await run("setServerAccess", servers, [ORG, OWNER, false])).status, 404);
    assert.deepEqual(await allowed(), [OWNER]);
    assert.equal((await run("setAssistantServers", "/app/account", ["x", "any"])).status, 404);
    assert.equal((await run("signOutAssistantHere", "/app/account", ["x"])).status, 404);
    const picked = { readOnly: false, servers: "any" };
    assert.equal((await run("answerSignIn", "/connect", ["x=1", true, picked])).status, 404);
    assert.equal((await run("answerDevice", "/connect/code", ["ABCD-EFGH", true, picked])).status, 404);
  });
});
