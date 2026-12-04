import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { after, before, describe, test } from "node:test";
import pg from "pg";
import { fakeInstabox } from "./fake-instabox.mjs";
import { nextDev } from "./next-dev.mjs";

/// Settings › Cloud's site half (#1810) under a real `next dev`: the account
/// read, a project's setup with sealed env, the eye, and building a base on
/// a fake Instabox: its steps and log, a failure, a snapshot, and Cancel. Needs a scratch Postgres it may migrate and write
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
  let app, db, box;
  /// What the fake build machine holds: files the runner wrote, whether the
  /// script started, and the progress and log a test scripts for it.
  const machine = { files: {}, launched: 0, progress: "", log: "", removed: 0 };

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
      `insert into cloud_plan (id, "organizationId", plan, "priceCents", "includedCents", "periodStart", "periodEnd", status, "createdAt", "updatedAt")
       values ($1, $2, 'starter', 1, 1, '2026-11-18', '2026-12-18', 'active', now(), now()),
              ($3, $4, 'free', 0, 0, '2026-11-18', '2026-12-18', 'active', now(), now())`,
      [`${ORG}-plan`, ORG, `${OTHER}-plan`, OTHER],
    );
    await db.query(`insert into cloud_credit (id, "organizationId", "amountCents", kind, "createdAt") values ($1, $2, 1500, 'topup', now()), ($3, $2, -300, 'usage', now())`, [
      `${ORG}-c1`,
      ORG,
      `${ORG}-c2`,
    ]);
    // Usage is read off runs: one inside the period, one long before it.
    await db.query(`insert into cloud_machine (id, "organizationId", "userId", kind, slug, size, state) values ($1, $2, $3, 'task', 'pennant-hq/pennant', '4cpu-8gb', 'deleted')`, [
      `${ORG}-m`,
      ORG,
      USER,
    ]);
    await db.query(
      `insert into machine_run (id, "organizationId", "machineId", size, "startedAt", "endedAt", "perHourCents")
       values ($1, $2, $3, '4cpu-8gb', '2026-11-20T01:00:00Z', '2026-11-20T03:00:00Z', 10), ($4, $2, $3, '4cpu-8gb', '2025-01-01T01:00:00Z', '2025-01-01T02:00:00Z', 10)`,
      [`${ORG}-u1`, ORG, `${ORG}-m`, `${ORG}-u2`],
    );
    await db.query(
      `insert into org_github_account (id, "organizationId", "githubAccountId", login, "createdAt") values ($1, $2, 4242, 'pennant-hq', now())`,
      [`${ORG}-gh`, ORG],
    );
    box = await fakeInstabox({ key: "ibk_test" });
    box.addSnapshot("dray-cloud");
    box.onExec = (_m, { argv, stdin }) => {
      const [cmd, , script, , name] = argv;
      if (cmd === "rm") return (machine.removed++, {});
      if (script.includes("cat > /tmp/dray-base/")) return ((machine.files[name] = stdin), {});
      if (script.startsWith("nohup bash /tmp/dray-base/run.sh")) return (machine.launched++, {});
      if (script.startsWith("cat /tmp/dray-base/progress")) return { stdout: `${machine.progress}\n--dray-base--\n${machine.log}` };
      return null;
    };
    app = await nextDev("/api/app/cloud", {
      DATABASE_URL: DB,
      BETTER_AUTH_SECRET: AUTH_SECRET,
      DRAY_VAULT_KEY: VAULT_KEY,
      DRAY_CLOUD_PROVIDER: "instabox",
      INSTABOX_API_KEY: "ibk_test",
      INSTABOX_API_URL: box.url,
      GITHUB_APP_ID: "",
    });
  });

  after(async () => {
    await app?.stop();
    await box?.close();
    // Runs, machines and money rows restrict an org's delete, so they go first.
    for (const t of ["machine_run", "cloud_machine"]) await db?.query(`delete from ${t} where "organizationId" = $1`, [ORG]);
    for (const table of ["cloud_credit", "cloud_period", "cloud_plan"]) {
      await db?.query(`delete from ${table} where "organizationId" = any($1)`, [[ORG, OTHER]]);
    }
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
      tasksAwake: 25,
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
    assert.ok(rows[0].env.startsWith("v2.") && !rows[0].env.includes("secret-db"));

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
      built.json.build.steps.map((s) => [s.name, s.detail, s.state === "running" ? "waiting" : s.state]),
      [
        ["Machine", null, "waiting"],
        ["Clone", "pennant-hq/pennant @ main", "waiting"],
        ["Runtime", "Node 22.19 · pnpm 10.4", "waiting"],
        ["Install", "pnpm install --frozen-lockfile", "waiting"],
        ["Build web", "pnpm --filter web build", "waiting"],
        ["Test", "web", "waiting"],
        ["Snapshot", null, "waiting"],
      ],
    );
    const again = await call("POST", `${PROJECT}/build`);
    assert.equal(again.json.build.id, built.json.build.id);
    const { rows: building } = await db.query(
      `select count(*)::int as n from cloud_base_build b join cloud_project p on p.id = b."projectId" where p."organizationId" = $1 and b.status = 'building'`,
      [ORG],
    );
    assert.equal(building[0].n, 1);
    const list = await call("GET", "/api/app/cloud");
    assert.equal(list.json.orgs[0].projects[0].status, "building");

    const canceled = await call("DELETE", `${PROJECT}/build`);
    assert.equal(canceled.json.status, "not_set_up");
    assert.equal(canceled.json.build.status, "canceled");
    // Cancel deletes the build's machine.
    const { rows } = await db.query(`select "providerMachineId" from cloud_base_build where id = $1`, [built.json.build.id]);
    assert.ok(rows[0].providerMachineId);
    await until(async () => box.machines.get(rows[0].providerMachineId)?.state === "deleted" || null);
  });

  /// Polls `fn` until it answers something truthy.
  async function until(fn, ms = 20_000) {
    const end = Date.now() + ms;
    for (;;) {
      const got = await fn();
      if (got) return got;
      if (Date.now() > end) throw new Error("timed out waiting");
      await new Promise((r) => setTimeout(r, 300));
    }
  }
  const read = async (want) =>
    until(async () => {
      const res = await call("GET", PROJECT);
      return want(res.json) ? res.json : null;
    });
  const states = (p) => Object.fromEntries(p.build.steps.map((s) => [s.name, s.state]));

  test("a build runs its script on the machine and fails with the log", async () => {
    Object.assign(machine, { files: {}, launched: 0, progress: "", log: "" });
    const built = await call("POST", `${PROJECT}/build`);
    assert.equal(built.status, 200, built.text);
    let p = await read((p) => p.build.steps[0].state === "done");
    assert.equal(machine.launched > 0, true);
    // The script clones to where a task machine looks, and the env and no
    // token (no GitHub App here) ride the secrets file it deletes.
    assert.match(machine.files["run.sh"], /git clone --branch 'main' https:\/\/github.com\/pennant-hq\/pennant.git "\$DEST"/);
    assert.match(machine.files["run.sh"], /DEST="\$HOME\/dray\/pennant"/);
    assert.match(machine.files["secrets"], /export DATABASE_URL='postgres:\/\/secret-db'/);
    assert.ok(!machine.files["secrets"].includes("DRAY_GIT_TOKEN"));
    assert.ok(!JSON.stringify(p).includes("secret-db"));

    machine.progress = "1 start 1000\n1 done 3500\n2 start 3500";
    machine.log = "\x1b[36mClone\x1b[0m\nCloning into 'pennant'...\n";
    p = await read((p) => states(p).Runtime === "running");
    assert.equal(p.build.steps[1].ms, 2500);
    assert.deepEqual(p.build.log, ["Clone", "Cloning into 'pennant'..."]);

    machine.progress += "\n2 done 4000\n3 start 4000\n3 fail 9000 1\nend fail";
    machine.log += "connecting to postgres://secret-db\nERR_PNPM_OUTDATED_LOCKFILE  Cannot install with frozen-lockfile\n";
    p = await read((p) => p.status === "failed");
    assert.equal(p.build.status, "failed");
    assert.equal(states(p).Install, "failed");
    assert.equal(states(p)["Build web"], "waiting");
    assert.equal(p.build.log.at(-1), "ERR_PNPM_OUTDATED_LOCKFILE  Cannot install with frozen-lockfile");
    // An env value a step printed is masked before the log is stored.
    assert.equal(p.build.log.at(-2), "connecting to ••••");
    const stored = await db.query(`select log::text as log from cloud_base_build where id = $1`, [p.build.id]);
    assert.ok(!stored.rows[0].log.includes("secret-db"));
    const list = await call("GET", "/api/app/cloud");
    assert.deepEqual(list.json.orgs[0].projects[0].build.step, "Install");
    const { rows } = await db.query(`select "providerMachineId" from cloud_base_build where id = $1`, [p.build.id]);
    await until(async () => box.machines.get(rows[0].providerMachineId)?.state === "deleted" || null);
  });

  test("a sealed build is stopped, saved as the project's base, and goes out of date with its setup", async () => {
    Object.assign(machine, { files: {}, launched: 0, progress: "", log: "", removed: 0 });
    await call("POST", `${PROJECT}/build`);
    await read((p) => p.build.status === "building" && p.build.steps[0].state === "done");
    machine.progress = ["1", "2", "3", "4", "5"].map((i) => `${i} start 1000\n${i} done 2000`).join("\n") + "\n6 start 2000\nsealed";
    let p = await read((p) => p.build.log.at(-1) === "Saving the snapshot");
    assert.equal(states(p).Snapshot, "running");
    assert.ok(machine.removed > 0);
    const { rows } = await db.query(`select "providerMachineId" from cloud_base_build where id = $1`, [p.build.id]);
    const id = rows[0].providerMachineId;
    // Stopped, not suspended: Instabox saves no suspended disk.
    await until(async () => box.machines.get(id).state === "stopping" || null);
    box.machines.get(id).state = "stopped";
    p = await read((p) => p.status === "ready");
    assert.equal(p.build.status, "ready");
    assert.equal(states(p).Snapshot, "done");
    const saved = (await db.query(`select snapshot, "builtAt" from cloud_project where "organizationId" = $1`, [ORG])).rows[0];
    assert.match(saved.snapshot, /^base-/);
    const ran = await db.query(`select snapshot from cloud_base_build where id = $1`, [p.build.id]);
    assert.equal(ran.rows[0].snapshot, saved.snapshot);
    assert.ok([...box.snapshots.values()].some((s) => s.name === saved.snapshot && s.status === "ready"));
    await until(async () => box.machines.get(id).state === "deleted" || null);

    // Saving the same setup again keeps the base; changing it dates it.
    const setup = await call("GET", PROJECT);
    const body = { ...setup.json, env: setup.json.env.map((name) => ({ name, value: null })) };
    assert.equal((await call("PUT", PROJECT, { body })).json.status, "ready");
    assert.equal((await call("PUT", PROJECT, { body: { ...body, install: "pnpm install" } })).json.status, "out_of_date");

    // Cancel puts an out-of-date project back as it was.
    await call("POST", `${PROJECT}/build`);
    assert.equal((await call("DELETE", `${PROJECT}/build`)).json.status, "out_of_date");
  });

  test("Cloud's Claude token is saved sealed, never answered back, and signed out", async () => {
    const token = `sk-ant-oat01-${randomBytes(30).toString("base64url")}`;
    const saved = await call("PUT", "/api/app/cloud/accounts/claude", { body: { token } });
    assert.equal(saved.status, 200, saved.text);
    assert.equal(saved.json.hint, token.slice(-4));
    assert.ok(!saved.text.includes(token));
    const { rows } = await db.query(`select secret from agent_login where "userId" = $1`, [USER]);
    assert.ok(rows[0].secret.startsWith("v2.") && !rows[0].secret.includes(token.slice(13)));
    const list = await call("GET", "/api/app/cloud");
    assert.equal(list.json.accounts.claude.hint, token.slice(-4));
    assert.ok(!list.text.includes(token));
    assert.equal((await call("PUT", "/api/app/cloud/accounts/claude", { body: { token: "sk-live-nope" } })).status, 400);
    assert.equal((await call("DELETE", "/api/app/cloud/accounts/claude")).status, 200);
    assert.equal((await call("GET", "/api/app/cloud")).json.accounts.claude, null);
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
