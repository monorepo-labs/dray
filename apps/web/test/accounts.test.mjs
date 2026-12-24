import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, createHmac, randomBytes } from "node:crypto";
import { registerHooks } from "node:module";
import { after, before, describe, test } from "node:test";
import pg from "pg";

/// Signing in, linking a server, signing out everywhere (#2460) and what
/// proving an address clears (#2492), on the site's own routes and actions
/// called in this process, with GitHub faked and mail read off the console.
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
  let db, auth, link, claim, trade, authorize, mintAppCode, actions, sentTo;

  const sessionOf = (id) => ({ id: `session-${id}`, userId: id });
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
  /// answers whose session came back. `sentTo` is where the browser went.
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
      sentTo = back.headers.get("location");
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
      EMAIL_SIGN_IN: "on",
      MCP_ORIGIN: "https://mcp.example.com",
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
    ({ GET: authorize } = await import("../src/app/api/app/authorize/route.ts"));
    ({ mintAppCode } = await import("../src/lib/app-auth.ts"));
    actions = await import("../src/app/app/account/actions.ts");
  });

  after(async () => {
    await db?.query(`delete from organization where id = $1`, [ORG]);
    await db?.query(`delete from "user" where id = any($1) or email like $2`, [[ANN, BOB], `%${tag}@example.com`]);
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
    const [anns, bobs] = [await mintAppCode(sessionOf(ANN), asked), await mintAppCode(sessionOf(BOB), asked)];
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

  test("a sign-in on its way back to an app ends with the browser's session", async () => {
    const verifier = randomBytes(32).toString("base64url");
    const challenge = createHash("sha256").update(verifier).digest("base64url");
    const id = `gone-${tag}`;
    await db.query(
      `insert into session (id, token, "userId", "expiresAt", "createdAt", "updatedAt") values ($1, $1, $2, now() + interval '1 day', now(), now())`,
      [id, ANN],
    );
    for (const end of [`update session set "expiresAt" = now() - interval '1 second' where id = $1`, `delete from session where id = $1`]) {
      const code = await mintAppCode({ id, userId: ANN }, { challenge, redirect: "http://127.0.0.1:1/auth/callback", name: "box", app: "desktop" });
      await db.query(end, [id]);
      assert.deepEqual(await post(trade, { code, verifier }), { status: 400, body: { error: "invalid_grant" } });
    }
  });

  test("GitHub makes an account only from an email verified there", async () => {
    const id = parseInt(tag, 16) + 10;
    const email = `new-${tag}@example.com`;
    const made = async () => (await db.query(`select id from "user" where email = $1`, [email])).rows[0]?.id;
    assert.equal(await github(id, email, false), null);
    assert.equal(new URL(sentTo, SITE).searchParams.get("error"), "github_email_unverified");
    assert.equal(await made(), undefined);
    const user = await github(id, email, true);
    assert.ok(user);
    assert.equal(user, await made());
    assert.equal(await github(id, email, false), user, "one already linked keeps signing in");
  });

  test("the app's sign-in is told about it on the sign-in page, and only about it", async () => {
    const asked = new URLSearchParams({
      provider: "github",
      state: "s".repeat(40),
      challenge: "c".repeat(43),
      redirect: "http://127.0.0.1:1/auth/callback",
      confirmed: "1",
    });
    const back = async (error) => new URL((await authorize(new Request(`${SITE}/api/app/authorize?${asked}&error=${error}`))).headers.get("location"));
    const page = await back("github_email_unverified&error_description=x");
    assert.equal(page.pathname, "/login");
    assert.equal(page.searchParams.get("error"), "github_email_unverified");
    asked.delete("confirmed");
    assert.equal(page.searchParams.get("next"), `/api/app/authorize?${asked}`);
    assert.equal((await back("access_denied")).searchParams.get("error"), "cancelled");
  });

  describe("proving an address with an emailed code", () => {
    const TABLES = ["session", "app_session", '"oauthConsent"'];
    const authPost = async (path, body) => {
      const res = await auth.handler(
        new Request(`${SITE}/api/auth${path}`, {
          method: "POST",
          headers: { "content-type": "application/json", origin: SITE },
          body: JSON.stringify(body),
        }),
      );
      assert.ok(res.status === 200 || res.status === 401, `${path} ${res.status}`);
      return res.status === 200;
    };
    /// Runs `send` and answers the code it mailed.
    const mailed = async (send) => {
      const log = console.log;
      let code;
      console.log = (line) => (code = String(line).match(/Your code is (\d+)/)?.[1] ?? code);
      try {
        await send();
      } finally {
        console.log = log;
      }
      return code;
    };
    const send = (email, type) => mailed(() => authPost("/email-otp/send-verification-otp", { email, type }));
    const STEPS = {
      "a sign-up's code": async (email) =>
        authPost("/email-otp/verify-email", { email, otp: await send(email, "email-verification"), password: "typed-just-now" }),
      "a code with no password": async (email) =>
        authPost("/email-otp/verify-email", { email, otp: await send(email, "email-verification") }),
      "a password reset": async (email) =>
        authPost("/email-otp/reset-password", {
          email,
          otp: await mailed(() => authPost("/email-otp/request-password-reset", { email })),
          password: "typed-just-now",
        }),
      "a sign-in by code": async (email) => authPost("/sign-in/email-otp", { email, otp: await send(email, "sign-in") }),
    };

    /// An account with every kind of sign-in on it.
    async function account(name, verified) {
      const id = `${name}-${tag}`;
      const email = `${id}@example.com`;
      const { password } = await auth.$context;
      await db.query(
        `insert into "user" (id, name, email, "emailVerified", "createdAt", "updatedAt") values ($1, $1, $2, $3, now(), now())`,
        [id, email, verified],
      );
      for (const [provider, hash] of [["credential", await password.hash("typed-long-ago")], ["github", null], ["google", null]])
        await db.query(
          `insert into account (id, "accountId", "providerId", "userId", password, "createdAt", "updatedAt") values ($1, $2, $3, $2, $4, now(), now())`,
          [`${provider}-${id}`, id, provider, hash],
        );
      await db.query(
        `insert into session (id, token, "userId", "expiresAt", "createdAt", "updatedAt") values ($1, $1, $1, now() + interval '1 day', now(), now())`,
        [id],
      );
      await db.query(
        `insert into app_session (id, "userId", "tokenHash", name, app, "createdAt") values ($1, $1, $1, 'box', 'desktop', now())`,
        [id],
      );
      await db.query(`insert into "oauthClient" (id, "clientId", "redirectUris") values ($1, $1, '[]')`, [id]);
      await db.query(`insert into "oauthConsent" (id, "clientId", "userId", scopes, "createdAt", "updatedAt") values ($1, $1, $1, '[]', now(), now())`, [id]);
      const verifier = randomBytes(32).toString("base64url");
      const code = await mintAppCode({ id, userId: id }, {
        challenge: createHash("sha256").update(verifier).digest("base64url"),
        redirect: "http://127.0.0.1:1/auth/callback",
        name: "box",
        app: "desktop",
      });
      const left = async () => {
        const held = (await db.query(`select "providerId" as p from account where "userId" = $1 order by 1`, [id])).rows.map((r) => r.p);
        for (const table of TABLES)
          if ((await db.query(`select 1 from ${table} where id = $1`, [id])).rowCount) held.push(table);
        if ((await post(trade, { code, verifier })).status === 200) held.push("app code");
        return held;
      };
      return { id, email, left };
    }
    const signsIn = (email, password) => authPost("/sign-in/email", { email, password });

    for (const [i, [name, step]] of Object.entries(STEPS).entries()) {
      const setsPassword = !/no password|sign-in/.test(name);
      test(`${name} clears what was on an account never verified`, async () => {
        const { email, left } = await account(`new${i}`, false);
        assert.equal(await step(email), true);
        assert.deepEqual(await left(), setsPassword ? ["credential"] : []);
        assert.equal(await signsIn(email, "typed-just-now"), setsPassword);
        assert.equal(await signsIn(email, "typed-long-ago"), false);
      });

      test(`${name} leaves a verified account alone`, async () => {
        const { email, left } = await account(`old${i}`, true);
        assert.equal(await step(email), true);
        assert.deepEqual(await left(), ["credential", "github", "google", ...TABLES, "app code"]);
        assert.equal(await signsIn(email, "typed-long-ago"), name !== "a password reset");
      });
    }

    test("a wrong code clears nothing", async () => {
      const { email, left } = await account("wrong", false);
      const code = await send(email, "email-verification");
      const res = await auth.handler(
        new Request(`${SITE}/api/auth/email-otp/verify-email`, {
          method: "POST",
          headers: { "content-type": "application/json", origin: SITE },
          body: JSON.stringify({ email, otp: code === "000000" ? "111111" : "000000", password: "typed-just-now" }),
        }),
      );
      assert.equal(res.status, 400);
      assert.deepEqual(await left(), ["credential", "github", "google", ...TABLES, "app code"]);
    });
  });
});
