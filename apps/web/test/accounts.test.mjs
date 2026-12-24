import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, createHmac, randomBytes } from "node:crypto";
import { registerHooks } from "node:module";
import { after, before, describe, test } from "node:test";
import pg from "pg";

/// Signing in, linking a server and signing out everywhere (#2460), on the
/// site's own routes and actions called in this process, with GitHub faked.
/// Needs a scratch Postgres it may migrate and write to:
/// `TEST_DATABASE_URL=postgres://… pnpm test`.

const DB = process.env.TEST_DATABASE_URL;
const SITE = "http://localhost:3000";
const SECRET = "auth-secret-auth-secret-auth-secret";
const SRC = new URL("../src/", import.meta.url).href;

/// What a server action reads its caller's headers from.
globalThis.testHeaders = new Headers();
const STUBS = {
  "next/headers": `export const headers = async () => globalThis.testHeaders;
    export const cookies = async () => ({ get() {}, set() {} });`,
  "next/cache": `export const revalidatePath = () => {};`,
  "next/navigation": `export const notFound = () => { throw new Error("not found"); };`,
};
registerHooks({
  resolve(what, ctx, next) {
    const stub = STUBS[what.replace(/\.js$/, "")];
    if (stub) return { url: `data:text/javascript,${encodeURIComponent(stub)}`, shortCircuit: true };
    if (what.startsWith("@/")) return next(`${SRC}${what.slice(2)}.ts`, ctx);
    return next(/^\.\.?\/[^.]+$/.test(what) && ctx.parentURL?.startsWith(SRC) ? `${what}.ts` : what, ctx);
  },
});

test("a sign-in only goes on to a path on this site", async () => {
  const { safeNext } = await import("../src/lib/safe-next.ts");
  for (const fine of ["/app", "/link?code=ABCD-EFGH", "/api/app/authorize?name=Sam%27s%20Mac&redirect=http://127.0.0.1:1/auth/callback"])
    assert.equal(safeNext(fine), fine);
  // Browsers drop tabs and newlines from an address, so these read `//evil.example`.
  for (const bad of ["/\t/evil.example", "/\n/evil.example", "/\r\\evil.example", "/a\n", "//evil.example", "/\\evil.example", "https://evil.example", ["/app"], undefined])
    assert.equal(safeNext(bad), "/app", JSON.stringify(bad));
});

describe("accounts", { skip: !DB && "set TEST_DATABASE_URL to a scratch Postgres" }, () => {
  const tag = randomBytes(4).toString("hex");
  const ANN = `ann-${tag}`;
  const BOB = `bob-${tag}`;
  const ORG = `org-${tag}`;
  const realFetch = globalThis.fetch;
  let db, auth, link, claim, trade, mintAppCode, actions;

  const cookieOf = (id) => {
    const token = `session-${id}`;
    return `better-auth.session_token=${encodeURIComponent(`${token}.${createHmac("sha256", SECRET).update(token).digest("base64")}`)}`;
  };
  const post = async (route, body) => {
    const res = await route(new Request(`${SITE}/api`, { method: "POST", body: JSON.stringify(body) }));
    return { status: res.status, body: await res.json() };
  };
  const servers = async () =>
    (await db.query(`select s.id, s.name from server s where s."organizationId" = $1 order by s."linkedAt"`, [ORG])).rows;

  /// A server's code, approved for the org by `by` as `/link` records it.
  async function approved(by, token) {
    const { body } = await post(link, { name: "box", token });
    await db.query(`update server_link set "organizationId" = $1, "approvedBy" = $2 where "userCode" = $3`, [
      ORG,
      by,
      body.userCode.replace("-", ""),
    ]);
    return body.deviceCode;
  }

  /// Signs in with a GitHub account whose primary email is `email`, and
  /// answers whose session came back.
  async function github(id, email, verified) {
    const start = await auth.handler(
      new Request(`${SITE}/api/auth/sign-in/social`, {
        method: "POST",
        headers: { "content-type": "application/json", origin: SITE },
        body: JSON.stringify({ provider: "github", callbackURL: "/app" }),
      }),
    );
    const cookie = start.headers.getSetCookie().map((c) => c.split(";")[0]).join("; ");
    const state = new URL((await start.json()).url).searchParams.get("state");
    globalThis.fetch = async (url) => {
      const { pathname } = new URL(url.url ?? url);
      if (pathname === "/login/oauth/access_token") return Response.json({ access_token: "t", token_type: "bearer", scope: "user:email" });
      if (pathname === "/user/emails") return Response.json([{ email, primary: true, verified }]);
      return Response.json({ id, login: `gh${id}`, name: null, email: null, avatar_url: "" });
    };
    try {
      const back = await auth.handler(new Request(`${SITE}/api/auth/callback/github?code=c&state=${state}`, { headers: { cookie } }));
      const session = back.headers.getSetCookie().find((c) => c.startsWith("better-auth.session_token="));
      const token = session && decodeURIComponent(session.split(/[=;]/)[1]).split(".")[0];
      return (await db.query(`select "userId" from session where token = $1`, [token])).rows[0]?.userId ?? null;
    } finally {
      globalThis.fetch = realFetch;
    }
  }

  before(async () => {
    Object.assign(process.env, {
      DATABASE_URL: DB,
      BETTER_AUTH_SECRET: SECRET,
      BETTER_AUTH_URL: SITE,
      GOOGLE_CLIENT_ID: "g",
      GOOGLE_CLIENT_SECRET: "g",
      GITHUB_CLIENT_ID: "h",
      GITHUB_CLIENT_SECRET: "h",
    });
    const done = spawnSync("node_modules/.bin/auth", ["migrate", "--config", "src/lib/auth.ts", "-y"], {
      cwd: new URL("..", import.meta.url),
      env: process.env,
      encoding: "utf8",
    });
    assert.equal(done.status, 0, done.stdout + done.stderr);
    db = new pg.Client({ connectionString: DB });
    await db.connect();
    for (const id of [ANN, BOB]) {
      await db.query(
        `insert into "user" (id, name, email, "emailVerified", "createdAt", "updatedAt") values ($1, $1, $2, true, now(), now())`,
        [id, `${id}@example.com`],
      );
      await db.query(
        `insert into session (id, token, "userId", "expiresAt", "createdAt", "updatedAt") values ($1, $1, $2, now() + interval '1 day', now(), now())`,
        [`session-${id}`, id],
      );
    }
    await db.query(`insert into organization (id, name, slug, "createdAt") values ($1, $1, $1, now())`, [ORG]);
    for (const [id, role] of [[ANN, "owner"], [BOB, "admin"]])
      await db.query(
        `insert into member (id, "organizationId", "userId", role, "createdAt") values ($1, $2, $1, $3, now())`,
        [id, ORG, role],
      );
    ({ auth } = await import("../src/lib/auth.ts"));
    ({ POST: link } = await import("../src/app/api/link/route.ts"));
    ({ POST: claim } = await import("../src/app/api/link/token/route.ts"));
    ({ POST: trade } = await import("../src/app/api/app/token/route.ts"));
    ({ mintAppCode } = await import("../src/lib/app-auth.ts"));
    actions = await import("../src/app/app/account/actions.ts");
  });

  after(async () => {
    await db?.query(`delete from organization where id = $1`, [ORG]);
    await db?.query(`delete from "user" where id = any($1)`, [[ANN, BOB]]);
    await db?.end();
    await (await import("../src/lib/db.ts")).pool.end();
  });

  test("a GitHub email joins an account only once GitHub has verified it", async () => {
    const id = parseInt(tag, 16);
    assert.equal(await github(id, `${ANN}@example.com`, false), null, "anyone can put your email on their GitHub");
    assert.equal(await github(id + 1, `${ANN}@example.com`, true), ANN);
    assert.equal(await github(id + 1, `${ANN}@example.com`, false), ANN, "a linked GitHub keeps working");
  });

  test("signing out everywhere takes a sign-in on its way back to an app with it", async () => {
    const verifier = randomBytes(32).toString("base64url");
    const asked = {
      provider: "github",
      state: "s",
      challenge: createHash("sha256").update(verifier).digest("base64url"),
      redirect: "http://127.0.0.1:1/auth/callback",
      name: "box",
      app: "desktop",
    };
    const [anns, bobs] = [await mintAppCode(ANN, asked), await mintAppCode(BOB, asked)];
    globalThis.testHeaders = new Headers({ cookie: cookieOf(ANN) });
    assert.equal(await actions.signOutEverywhere(), null);
    assert.deepEqual(await post(trade, { code: anns, verifier }), { status: 400, body: { error: "invalid_grant" } });
    assert.equal((await post(trade, { code: bobs, verifier })).status, 200, "nobody else is signed out");
    await db.query(`delete from server where "organizationId" = $1`, [ORG]);
  });

  test("a server whose claim's answer was lost gets the same one again", async () => {
    const code = await approved(ANN);
    const first = await post(claim, { deviceCode: code });
    assert.equal(first.status, 200);
    assert.deepEqual(await post(claim, { deviceCode: code }), first);
    assert.equal((await servers()).length, 1);

    // Linked again: the lost answer would leave it holding a dead credential.
    const again = await approved(ANN, first.body.token);
    const second = await post(claim, { deviceCode: again });
    assert.notEqual(second.body.token, first.body.token);
    assert.deepEqual(await post(claim, { deviceCode: again }), second);
    assert.equal((await post(claim, { deviceCode: code })).status, 400, "the first code went with its credential");

    await db.query(`update server set "linkedAt" = now() - interval '11 minutes' where id = $1`, [second.body.server.id]);
    assert.equal((await post(claim, { deviceCode: again })).body.error, "expired_token");
    await db.query(`delete from server where id = $1`, [second.body.server.id]);
  });

  test("a server joins an org only while whoever approved it still runs that org", async () => {
    const code = await approved(BOB);
    await db.query(`update member set role = 'member' where id = $1`, [BOB]);
    assert.equal((await post(claim, { deviceCode: code })).body.error, "access_denied");
    assert.deepEqual(await servers(), []);
    assert.equal((await post(claim, { deviceCode: code })).body.error, "expired_token", "and the code is spent");
  });
});
