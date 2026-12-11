import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { createHmac, randomBytes } from "node:crypto";
import { after, before, beforeEach, describe, test } from "node:test";
import pg from "pg";

/// Dray Cloud's control plane against the fake provider and a real Postgres
/// (#1820): a task's machine through start, idle, archive, pause, wake, delete
/// a day later and restore, metered all the way. Needs a scratch Postgres it
/// may migrate and write to: `TEST_DATABASE_URL=postgres://… pnpm test`.

const DB = process.env.TEST_DATABASE_URL;
const SECRET = "cloud-secret";
const hmac = (what) => createHmac("sha256", SECRET).update(what).digest("hex");
const R2 = { accountId: "acct", accessKeyId: "AKIA", secretAccessKey: "s", bucket: "archives", endpoint: "http://127.0.0.1:9" };

describe("cloud plane", { skip: !DB && "set TEST_DATABASE_URL to a scratch Postgres" }, () => {
  const tag = randomBytes(4).toString("hex");
  const USER = `cp-${tag}`;
  const OTHER_USER = `cq-${tag}`;
  const ORG = `cporg-${tag}`;
  const OWNER = `owner-${tag}`;
  const REPO = `${OWNER}/app`;
  let db, plane, meter, cloudMod, fake, cloud, fakeProvider, PLAN;

  before(async () => {
    process.env.DATABASE_URL = DB;
    process.env.DRAY_CLOUD_PAUSE_AFTER = "600";
    process.env.DRAY_CLOUD_DELETE_AFTER = "86400";
    const migrate = spawnSync("node_modules/.bin/auth", ["migrate", "--config", "src/lib/auth.ts", "-y"], {
      cwd: new URL("..", import.meta.url),
      env: { ...process.env, DATABASE_URL: DB, BETTER_AUTH_SECRET: "auth-secret-auth-secret-auth-secret" },
      encoding: "utf8",
    });
    assert.equal(migrate.status, 0, migrate.stdout + migrate.stderr);
    plane = await import("../src/lib/cloud/machines.ts");
    meter = await import("../src/lib/cloud/meter.ts");
    cloudMod = await import("../src/lib/cloud/cloud.ts");
    ({ fakeProvider } = await import("../src/lib/cloud/fake.ts"));
    PLAN = cloudMod.PLAN;
    db = new pg.Client({ connectionString: DB });
    await db.connect();
    // What db:migrate can't make (the open-run unique index) and the
    // defaults it leaves off live in the hand migrations, run as production's are.
    const migrations = new URL("../migrations/", import.meta.url);
    for (const f of readdirSync(migrations).filter((f) => f.includes("cloud-machine")).sort()) {
      await db.query(readFileSync(new URL(f, migrations), "utf8"));
    }
    for (const id of [USER, OTHER_USER]) {
      await db.query(`insert into "user" (id, name, email, "emailVerified", "createdAt", "updatedAt") values ($1, 'T', $2, true, now(), now())`, [
        id,
        `${id}@example.com`,
      ]);
    }
    await db.query(`insert into organization (id, name, slug, "createdAt") values ($1, $1, $1, now())`, [ORG]);
    await db.query(`insert into member (id, "organizationId", "userId", role, "createdAt") values ($1, $2, $3, 'owner', now())`, [`${ORG}-m`, ORG, USER]);
    await db.query(`insert into org_github_account (id, "organizationId", "githubAccountId", login, "createdAt") values ($1, $2, 99, $3, now())`, [
      `${ORG}-gh`,
      ORG,
      OWNER,
    ]);
  });

  after(async () => {
    for (const t of ["machine_run", "cloud_machine", "cloud_credit", "cloud_plan"]) await db?.query(`delete from ${t} where "organizationId" = $1`, [ORG]);
    await db?.query(`delete from organization where id = $1`, [ORG]);
    for (const id of [USER, OTHER_USER]) await db?.query(`delete from "user" where id = $1`, [id]);
    await db?.end();
    const { pool } = await import("../src/lib/db.ts");
    await pool.end();
  });

  async function setPlan({ plan = "starter", status = "active", included = 2000, credit = 0, kind = "topup" } = {}) {
    await db.query(`delete from cloud_plan where "organizationId" = $1`, [ORG]);
    await db.query(`delete from cloud_credit where "organizationId" = $1`, [ORG]);
    await db.query(`delete from machine_run where "organizationId" = $1`, [ORG]);
    await db.query(`delete from cloud_machine where "organizationId" = $1`, [ORG]);
    await db.query(
      `insert into cloud_plan (id, "organizationId", plan, "priceCents", "includedCents", "periodStart", "periodEnd", status, "createdAt", "updatedAt")
       values ($1, $2, $5, $6, $3, now() - interval '3 days', now() + interval '27 days', $4, now(), now())`,
      [`${ORG}-plan`, ORG, plan === "free" ? 0 : included, status, plan, plan === "free" ? 0 : 2000],
    );
    if (credit) {
      await db.query(`insert into cloud_credit (id, "organizationId", "amountCents", kind, "createdAt") values ($1, $2, $3, $4, now())`, [`${ORG}-c`, ORG, credit, kind]);
    }
  }

  beforeEach(async () => {
    fake = fakeProvider(PLAN);
    cloud = { provider: fake.provider, secret: SECRET, r2: R2 };
    await setPlan();
  });

  const row = async (id) => (await db.query(`select * from cloud_machine where id = $1`, [id])).rows[0];
  const runs = async (id) => (await db.query(`select * from machine_run where "machineId" = $1 order by "startedAt"`, [id])).rows;
  const beat = (providerId, id, body) =>
    cloudMod.machineRoute(() => cloud, cloudMod.heartbeat)(
      new Request("http://x/api/cloud/heartbeat", {
        method: "POST",
        headers: { Authorization: `Bearer ${hmac(`machine:${id}`)}` },
        body: JSON.stringify({ sandbox: providerId, ...body }),
      }),
    );
  const archivedCall = (providerId, id, body) =>
    cloudMod.machineRoute(() => cloud, cloudMod.archived)(
      new Request("http://x/api/cloud/archived", {
        method: "POST",
        headers: { Authorization: `Bearer ${hmac(`machine:${id}`)}` },
        body: JSON.stringify({ sandbox: providerId, ...body }),
      }),
    );
  const fileOf = (providerId, path) => fake.held(providerId).files.find((f) => f.path === path)?.content;

  test("a start writes the machine's own token and secret, opens a run at the size's rate, and lists it", async () => {
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { repo: REPO, size: "2cpu-4gb", task: "Fix it" });
    assert.equal(machine.token, hmac(`serve-token:${machine.id}`));
    const r = await row(machine.id);
    assert.equal(r.state, "awake");
    assert.equal(r.size, "2cpu-4gb");
    assert.deepEqual(fake.held(r.providerId).spec, { vcpus: 2, memMiB: 4096 });
    const { cloudAccount } = await import("../src/lib/cloud/account.ts");
    const org = (await cloudAccount(USER, "http://site", null, [{ vcpus: 2, memMiB: 4096 }, { vcpus: 4, memMiB: 8192 }])).orgs.find((o) => o.id === ORG);
    // Starter takes up to 8 vCPU · 16 GB, but the provider here makes no 8 vCPU · 16 GB.
    assert.deepEqual(org.sizes.map((z) => [z.id, z.allowed]), [["2cpu-4gb", true], ["4cpu-8gb", true], ["8cpu-16gb", false], ["16cpu-32gb", false]]);
    assert.equal(fileOf(r.providerId, ".dray/serve-token"), machine.token);
    assert.deepEqual(JSON.parse(fileOf(r.providerId, ".dray/cloud.json")), { url: "http://site/api/cloud", secret: hmac(`machine:${machine.id}`), kind: "task", machine: machine.id });
    const [run] = await runs(machine.id);
    assert.equal(run.perHourCents, 5);
    assert.equal(run.endedAt, null);
    assert.equal(run.task, "Fix it");
    const listed = await plane.listMachines(cloud, USER);
    assert.deepEqual(listed.machines.map((m) => m.id), [machine.id]);
    assert.deepEqual((await plane.listMachines(cloud, OTHER_USER)).machines, []);
  });

  test("a repo no org of the user holds, a Free org with no credit, and a size past the plan are refused, leaving no row", async () => {
    await assert.rejects(plane.startMachine(cloud, USER, "http://site", { repo: "stranger/app" }), { code: "no_org" });
    await assert.rejects(plane.startMachine(cloud, OTHER_USER, "http://site", { repo: REPO }), { code: "no_org" });
    await assert.rejects(plane.startMachine(cloud, USER, "http://site", { repo: REPO, size: "16cpu-32gb" }), { code: "size_not_in_plan" });
    // A size the provider can't make is refused before anything is made.
    fake.provider.sizes = async () => [{ vcpus: 4, memMiB: 8192 }];
    await assert.rejects(plane.startMachine(cloud, USER, "http://site", { repo: REPO, size: "2cpu-4gb" }), { code: "size_unavailable" });
    delete fake.provider.sizes;
    await assert.rejects(plane.startMachine(cloud, USER, "http://site", { repo: REPO, size: "huge" }), { code: "invalid_size" });
    await db.query(`update cloud_plan set status = 'canceled' where "organizationId" = $1`, [ORG]);
    await assert.rejects(plane.startMachine(cloud, USER, "http://site", { repo: REPO }), { code: "no_plan" });
    await setPlan({ plan: "free" });
    await assert.rejects(plane.startMachine(cloud, USER, "http://site", { repo: REPO }), { code: "no_plan" });

    assert.equal((await db.query(`select count(*) from cloud_machine where "organizationId" = $1`, [ORG])).rows[0].count, "0");
    await setPlan({ plan: "free", credit: 500, kind: "trial" });
    await plane.startMachine(cloud, USER, "http://site", { repo: REPO });
  });

  test("the project's built base is the image", async () => {
    await db.query(
      `insert into cloud_project (id, "organizationId", slug, branch, status, runtime, install, apps, "envNames", snapshot, "createdAt", "updatedAt")
       values ($1, $2, $3, 'main', 'ready', '', '', '[]', '[]', 'sn_base', now(), now())`,
      [`${ORG}-p`, ORG, REPO.toLowerCase()],
    );
    try {
      const { machine } = await plane.startMachine(cloud, USER, "http://site", { repo: REPO });
      assert.equal(fake.held((await row(machine.id)).providerId).image, "sn_base");
    } finally {
      await db.query(`delete from cloud_project where id = $1`, [`${ORG}-p`]);
    }
  });

  test("busy or briefly idle keeps it awake; ten idle minutes pauses it and ends the run", async () => {
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { repo: REPO });
    const p = (await row(machine.id)).providerId;
    fake.set(p, "running");
    assert.equal((await beat(p, machine.id, { busy: true, idle: { idleSeconds: 0 }, sessions: ["s1"] })).status, 204);
    assert.equal((await beat(p, machine.id, { busy: false, idle: { idleSeconds: 120 }, sessions: ["s1"] })).status, 204);
    assert.equal(fake.held(p).awake, 2);
    assert.equal((await beat(p, "wrong", { busy: true })).status, 401);

    // No archive is asked for any more: the pause is the whole step.
    const res = await beat(p, machine.id, { busy: false, idle: { idleSeconds: 600 }, sessions: ["s1"] });
    assert.equal(res.status, 204);
    const r = await row(machine.id);
    assert.equal(r.state, "paused");
    assert.equal(r.archived, null);
    assert.equal(fake.held(p).state, "stopping");
    assert.notEqual((await runs(machine.id))[0].endedAt, null);
    assert.equal((await plane.listMachines(cloud, USER)).machines[0].state, "stopped");
  });

  test("a machine woken only to be looked at asks for a shorter pause, never a longer one", async () => {
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { kind: "bot", task: "Look" });
    const p = (await row(machine.id)).providerId;
    fake.set(p, "running");
    await beat(p, machine.id, { busy: false, idle: { idleSeconds: 599, pauseAfter: 3600 } });
    assert.equal((await row(machine.id)).state, "awake");
    await beat(p, machine.id, { busy: false, idle: { idleSeconds: 299, pauseAfter: 300 } });
    assert.equal((await row(machine.id)).state, "awake", "under five minutes stays up");
    await beat(p, machine.id, { busy: false, idle: { idleSeconds: 300, pauseAfter: 300 } });
    assert.equal((await row(machine.id)).state, "paused", "five minutes, not ten");

    fake.set(p, "stopped");
    await plane.startMachine(cloud, USER, "http://site", { kind: "bot", task: "Look" });
    fake.set(p, "running");
    await beat(p, machine.id, { busy: false, idle: { idleSeconds: 600, pauseAfter: 3600 } });
    assert.equal((await row(machine.id)).state, "paused", "a longer ask is held to ours");
  });

  test("a day idle snapshots a task's machine, deletes it once the snapshot is ready, and the next wake makes it from the snapshot", async () => {
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { repo: REPO });
    const first = (await row(machine.id)).providerId;
    fake.set(first, "running");
    await beat(first, machine.id, { busy: false, idle: { idleSeconds: 600 } });
    fake.set(first, "stopped");
    await db.query(`update cloud_machine set "idleSince" = now() - interval '25 hours' where id = $1`, [machine.id]);
    const name = cloudMod.snapshotName(machine.id);

    // Two sweeps at once (the cron's and a listing's) ask for one snapshot.
    // It stays saving through both: which one reads the row first is the
    // pool's, and a second reading it claimed would rightly find it ready.
    fake.saving.add(name);
    await Promise.all([cloudMod.sweep(cloud), cloudMod.sweep(cloud)]);
    let r = await row(machine.id);
    assert.equal(r.archived.snapshot, name, "saved, and looked at again next sweep");
    assert.equal(fake.calls.filter((c) => c.op === "snapshot" && c.arg === name).length, 1);
    await cloudMod.sweep(cloud);
    assert.ok(fake.held(first), "kept until the snapshot is ready");

    fake.saving.delete(name);
    await cloudMod.sweep(cloud);
    r = await row(machine.id);
    assert.equal(r.state, "archived");
    assert.deepEqual(r.archived, { snapshot: name, ready: true });
    assert.equal(fake.held(first), undefined);
    assert.equal((await plane.listMachines(cloud, USER)).machines[0].state, "stopped");

    await plane.resumeMachine(cloud, USER, machine.id, "http://site");
    r = await row(machine.id);
    assert.equal(r.state, "awake");
    assert.notEqual(r.providerId, first);
    assert.equal(fake.held(r.providerId).image, name);
    assert.deepEqual(fake.held(r.providerId).files.map((f) => f.path), [".dray/serve-token", ".dray/cloud.json"]);
    assert.equal(fileOf(r.providerId, ".dray/serve-token"), machine.token);
    assert.ok(fake.images.has(name), "kept until the new machine is up");

    fake.set(r.providerId, "running");
    await beat(r.providerId, machine.id, { busy: true, idle: { idleSeconds: 0 } });
    assert.equal(fake.images.has(name), false);
    assert.equal((await row(machine.id)).archived, null);
    assert.equal((await runs(machine.id)).length, 2);
  });

  test("a wake while the snapshot saves keeps the machine and drops the snapshot", async () => {
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { repo: REPO });
    const p = (await row(machine.id)).providerId;
    fake.set(p, "running");
    await beat(p, machine.id, { busy: false, idle: { idleSeconds: 600 } });
    fake.set(p, "stopped");
    await db.query(`update cloud_machine set "idleSince" = now() - interval '25 hours' where id = $1`, [machine.id]);
    await cloudMod.sweep(cloud);
    await plane.resumeMachine(cloud, USER, machine.id, "http://site");
    const r = await row(machine.id);
    assert.equal(r.providerId, p);
    assert.equal(r.archived, null);
    assert.equal(fake.images.has(cloudMod.snapshotName(machine.id)), false);
  });

  test("a task archived to R2 before snapshots is still restored from it", async () => {
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { repo: REPO });
    const p = (await row(machine.id)).providerId;
    await fake.provider.delete({ id: p });
    await db.query(`update cloud_machine set state = 'archived', "providerId" = null, archived = '["s1"]' where id = $1`, [machine.id]);
    await meter.closeRun(machine.id);
    await plane.resumeMachine(cloud, USER, machine.id, "http://site");
    const r = await row(machine.id);
    const files = fake.held(r.providerId).files.map((f) => f.path);
    assert.deepEqual(files, [".dray/cloud-restore.json", ".dray/serve-token", ".dray/cloud.json"]);
    const restore = JSON.parse(fileOf(r.providerId, ".dray/cloud-restore.json"));
    assert.equal(restore.sessions[0].id, "s1");
    assert.match(restore.sessions[0].url, /cloud-archives\/.+\/s1\.tar\.gz\?X-Amz-/);
  });

  test("a user's bots share one 2 vCPU · 4 GB machine on a 20 GB disk, listed as Cloud, which only ever pauses", async () => {
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { kind: "bot", task: "Ops", size: "8cpu-16gb" });
    const r = await row(machine.id);
    assert.equal(r.kind, "bot");
    assert.equal(r.slug, "");
    assert.equal(r.size, "2cpu-4gb", "a bot machine has one size, whatever is asked");
    assert.equal(fake.held(r.providerId).diskGiB, 20);
    assert.equal(JSON.parse(fileOf(r.providerId, ".dray/cloud.json")).kind, "bot");
    const listed = (await plane.listMachines(cloud, USER)).machines.find((m) => m.id === machine.id);
    assert.deepEqual([listed.kind, listed.name], ["bot", "Cloud"]);
    const [again, alongside] = await Promise.all([
      plane.startMachine(cloud, USER, "http://site", { kind: "bot", task: "Ops 2" }),
      plane.startMachine(cloud, USER, "http://site", { kind: "bot", task: "Ops 3" }),
    ]);
    assert.deepEqual([again.machine.id, alongside.machine.id], [machine.id, machine.id], "a second bot lands on the same machine");
    assert.equal((await db.query(`select count(*)::int as n from cloud_machine where "userId" = $1 and kind = 'bot'`, [USER])).rows[0].n, 1);

    fake.set(r.providerId, "running");
    await beat(r.providerId, machine.id, { busy: false, idle: { idleSeconds: 600 } });
    assert.equal((await row(machine.id)).state, "paused");
    fake.set(r.providerId, "stopped");
    await db.query(`update cloud_machine set "idleSince" = now() - interval '30 days' where id = $1`, [machine.id]);
    await cloudMod.sweep(cloud);
    await cloudMod.sweep(cloud);
    assert.equal((await row(machine.id)).state, "paused");
    assert.ok(fake.held(r.providerId), "never deleted for idleness");
    assert.equal(fake.calls.filter((c) => c.op === "snapshot").length, 0);
  });

  test("a paused machine wakes for a client holding its serve token, and for no other token", async () => {
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { kind: "bot", task: "Phone" });
    const r = await row(machine.id);
    fake.set(r.providerId, "running");
    await beat(r.providerId, machine.id, { busy: false, idle: { idleSeconds: 600 } });
    assert.equal((await row(machine.id)).state, "paused");
    fake.set(r.providerId, "stopped");

    assert.equal(JSON.parse(fileOf(r.providerId, ".dray/cloud.json")).machine, machine.id, "the machine names its row");

    const wrongToken = hmac(`machine:${machine.id}`);
    await assert.rejects(plane.resumeByToken(cloud, wrongToken, { machine: machine.id }, "http://site"), { code: "not_found" });
    await assert.rejects(plane.resumeByToken(cloud, machine.token, { sandbox: "ib_nothing" }, "http://site"), { code: "not_found" });
    assert.equal((await row(machine.id)).state, "paused");

    // A cloud.json from before `machine` names the provider's id alone.
    const woken = await plane.resumeByToken(cloud, machine.token, { sandbox: r.providerId }, "http://site");
    assert.deepEqual(Object.keys(woken), ["state"], "answers no token or address");
    assert.equal((await row(machine.id)).state, "awake");
    assert.equal((await runs(machine.id)).at(-1).endedAt, null, "a wake opens a run");
  });

  test("a phone wakes an archived task by its row, whose provider machine is gone", async () => {
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { repo: REPO });
    const first = (await row(machine.id)).providerId;
    fake.set(first, "running");
    await beat(first, machine.id, { busy: false, idle: { idleSeconds: 600 } });
    fake.set(first, "stopped");
    await db.query(`update cloud_machine set "idleSince" = now() - interval '25 hours' where id = $1`, [machine.id]);
    await cloudMod.sweep(cloud);
    await cloudMod.sweep(cloud);
    assert.equal((await row(machine.id)).state, "archived");
    assert.equal((await row(machine.id)).providerId, null);

    await assert.rejects(plane.resumeByToken(cloud, machine.token, { sandbox: first }, "http://site"), { code: "not_found" });
    await plane.resumeByToken(cloud, machine.token, { machine: machine.id, sandbox: first }, "http://site");
    const r = await row(machine.id);
    assert.equal(r.state, "awake");
    assert.notEqual(r.providerId, first, "restored onto a new machine");
  });

  test("a bot's routine keeps it awake when near, and wakes it from pause just before it is due", async () => {
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { kind: "bot", task: "Clock" });
    const p = (await row(machine.id)).providerId;
    fake.set(p, "running");
    const at = (seconds) => new Date(Date.now() + seconds * 1000).toISOString();
    await beat(p, machine.id, { busy: false, idle: { idleSeconds: 600 }, nextRoutineAt: at(60) });
    assert.equal((await row(machine.id)).state, "awake", "a routine a minute off keeps it up");

    await beat(p, machine.id, { busy: false, idle: { idleSeconds: 600 }, nextRoutineAt: at(600) });
    const paused = await row(machine.id);
    assert.equal(paused.state, "paused");
    assert.ok(Math.abs(paused.wakeAt.getTime() - Date.now() - 600_000) < 5000, "the routine's time is kept");
    fake.set(p, "stopped");

    await plane.wakeDue(cloud, "http://site");
    assert.equal((await row(machine.id)).state, "paused", "ten minutes off is too early");
    await db.query(`update cloud_machine set "wakeAt" = now() + interval '90 seconds' where id = $1`, [machine.id]);
    await plane.wakeDue(cloud, "http://site");
    const woke = await row(machine.id);
    assert.deepEqual([woke.state, woke.wakeAt], ["awake", null]);
    assert.equal(fake.held(p).state, "starting");
    assert.equal((await runs(machine.id)).filter((r) => r.endedAt === null).length, 1, "a wake is a run");

    // A task's heartbeat keeps no routine time: tasks have no routines.
    const task = (await plane.startMachine(cloud, USER, "http://site", { repo: REPO })).machine;
    const tp = (await row(task.id)).providerId;
    fake.set(tp, "running");
    await beat(tp, task.id, { busy: true, nextRoutineAt: at(60) });
    assert.equal((await row(task.id)).wakeAt, null);
  });

  test("a bot the org can no longer pay for is not woken again and again", async () => {
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { kind: "bot", task: "Broke" });
    const p = (await row(machine.id)).providerId;
    fake.set(p, "running");
    await beat(p, machine.id, { busy: false, idle: { idleSeconds: 600 }, nextRoutineAt: new Date(Date.now() + 600_000).toISOString() });
    await db.query(`update cloud_plan set status = 'canceled' where "organizationId" = $1`, [ORG]);
    await db.query(`update cloud_machine set "wakeAt" = now() where id = $1`, [machine.id]);
    await plane.wakeDue(cloud, "http://site");
    const r = await row(machine.id);
    assert.deepEqual([r.state, r.wakeAt], ["paused", null]);
  });

  test("a disk past 90% grows: a bot machine made smaller to its 20 GB, a task's by half up to the cap", async () => {
    assert.deepEqual([10, 15, 20].map((gb) => cloudMod.grownDisk("bot", gb)), [20, 20, null]);
    assert.deepEqual([20, 30, 190, 200].map((gb) => cloudMod.grownDisk("task", gb)), [30, 45, 200, null]);

    const { machine } = await plane.startMachine(cloud, USER, "http://site", { kind: "bot", task: "Disk" });
    const p = (await row(machine.id)).providerId;
    fake.set(p, "running");
    const GiB = 2 ** 30;
    await beat(p, machine.id, { busy: true, disk: { usedBytes: 19 * GiB, totalBytes: 20 * GiB } });
    assert.equal(fake.held(p).diskGiB, 20, "a full 20 GB is as big as it gets");
    await beat(p, machine.id, { busy: true, disk: { usedBytes: 9.5 * GiB, totalBytes: 10 * GiB } });
    assert.equal(fake.held(p).diskGiB, 20, "one made at 10 GB grows straight to 20");
  });

  test("Cloud for bots needs a plan, and a plan that ended a week ago takes the machine with it", async () => {
    await setPlan({ plan: "free", credit: 5000, kind: "topup" });
    await assert.rejects(plane.startMachine(cloud, USER, "http://site", { kind: "bot" }), (e) => e.status === 402 && e.code === "no_plan");
    await setPlan({ plan: "bots", included: 1000 });
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { kind: "bot" });
    const p = (await row(machine.id)).providerId;
    fake.set(p, "running");
    await cloudMod.sweep(cloud);
    assert.equal((await row(machine.id)).state, "awake", "a live plan keeps it");

    // No plan, and none ever paid for: a machine from before bots needed a
    // plan, on credit, is never deleted for it.
    await db.query(`update cloud_plan set plan = 'free', "priceCents" = 0, "includedCents" = 0 where "organizationId" = $1`, [ORG]);
    await cloudMod.sweep(cloud);
    assert.notEqual((await row(machine.id)).state, "deleted", "never paid, never deleted");

    // A paid plan that ended two days ago: inside the week's grace.
    await db.query(`delete from cloud_period where "organizationId" = $1`, [ORG]);
    await db.query(
      `insert into cloud_period (id, "organizationId", "periodStart", "periodEnd", plan, "includedCents", "usedCents", "closedAt")
       values ($1, $2, now() - interval '32 days', now() - interval '2 days', 'bots', 1000, 0, now() - interval '2 days')`,
      [`${ORG}-period`, ORG],
    );
    await cloudMod.sweep(cloud);
    assert.notEqual((await row(machine.id)).state, "deleted", "a failed renewal gets a week");

    await db.query(`update cloud_period set "periodEnd" = now() - interval '8 days' where "organizationId" = $1`, [ORG]);
    await cloudMod.sweep(cloud);
    const r = await row(machine.id);
    assert.deepEqual([r.state, r.providerId], ["deleted", null]);
    assert.equal(fake.held(p), undefined, "the provider machine is gone");
    assert.equal((await runs(machine.id)).filter((x) => x.endedAt === null).length, 0);
    await db.query(`delete from cloud_period where "organizationId" = $1`, [ORG]);
  });

  test("a machine the provider stopped on its own ends its run; one gone ends its task", async () => {
    const a = (await plane.startMachine(cloud, USER, "http://site", { repo: REPO })).machine;
    const b = (await plane.startMachine(cloud, USER, "http://site", { repo: REPO })).machine;
    fake.set((await row(a.id)).providerId, "stopped");
    // Just woken, a provider's "paused" is lag: left awake.
    await cloudMod.sweep(cloud, USER);
    assert.equal((await row(a.id)).state, "awake");
    await db.query(`update machine_run set "startedAt" = now() - interval '3 minutes' where "machineId" = $1`, [a.id]);
    await fake.provider.delete({ id: (await row(b.id)).providerId });
    await cloudMod.sweep(cloud, USER);
    assert.equal((await row(a.id)).state, "paused");
    assert.notEqual((await runs(a.id))[0].endedAt, null);
    assert.equal((await row(b.id)).state, "deleted");
    await assert.rejects(plane.resumeMachine(cloud, USER, b.id, "http://site"), { code: "not_found" });
  });

  test("delete ends the run and forgets the machine; asking again is no error", async () => {
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { repo: REPO });
    const p = (await row(machine.id)).providerId;
    await plane.deleteMachine(cloud, USER, machine.id);
    assert.equal((await row(machine.id)).state, "deleted");
    assert.equal(fake.held(p), undefined);
    assert.notEqual((await runs(machine.id))[0].endedAt, null);
    await plane.deleteMachine(cloud, USER, machine.id);
    assert.deepEqual((await plane.listMachines(cloud, USER)).machines, []);
  });

  test("usage is read off runs: the plan's included amount, then credit, and no new machines at zero", async () => {
    await setPlan({ plan: "pro", included: 150, credit: 50 });
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { repo: REPO, size: "8cpu-16gb" });
    // 10 hours at 20c/h is 200c: 150 included, then 50 of credit.
    await db.query(`update machine_run set "startedAt" = now() - interval '10 hours', "lastSeenAt" = now() where "machineId" = $1`, [machine.id]);
    const p = (await row(machine.id)).providerId;
    await archivedCall(p, machine.id, { archived: ["s1"], failed: [], idle: { idle: true } });
    fake.set(p, "stopped");
    const { cloudAccount } = await import("../src/lib/cloud/account.ts");
    const org = (await cloudAccount(USER, "http://site")).orgs.find((o) => o.id === ORG);
    assert.equal(Math.round(org.usage.reduce((s, d) => s + d.seconds, 0) / 60), 600);
    assert.equal(org.usage.reduce((s, d) => s + d.cents, 0), 200);
    // Plus and up take every size.
    assert.deepEqual(org.sizes.map((z) => [z.id, z.allowed]), [["2cpu-4gb", true], ["4cpu-8gb", true], ["8cpu-16gb", true], ["16cpu-32gb", true]]);
    await assert.rejects(plane.startMachine(cloud, USER, "http://site", { repo: REPO }), { code: "no_usage_left" });
    await assert.rejects(plane.resumeMachine(cloud, USER, machine.id, "http://site"), { code: "no_usage_left" });
  });

  test("an org with nothing left has its busy machines paused at their next beat, kept, and woken once it has credit", async () => {
    await setPlan({ plan: "pro", included: 150, credit: 50 });
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { repo: REPO, size: "8cpu-16gb" });
    const p = (await row(machine.id)).providerId;
    fake.set(p, "running");
    // Something left: a busy beat keeps it awake.
    await beat(p, machine.id, { busy: true });
    assert.equal((await row(machine.id)).state, "awake");
    // 10 hours at 20c/h is the 150 included and the 50 of credit, all of it.
    await db.query(`update machine_run set "startedAt" = now() - interval '10 hours' where "machineId" = $1`, [machine.id]);
    assert.equal(await meter.spentOut(ORG), true);
    assert.equal((await beat(p, machine.id, { busy: true })).status, 204);
    let r = await row(machine.id);
    assert.deepEqual([r.state, r.providerId], ["paused", p], "paused, its machine kept");
    assert.equal(fake.held(p).state, "stopping");
    assert.ok((await runs(machine.id))[0].endedAt, "its run ended, so it stops costing");
    // Paused is where it stays: no sweep archives or deletes it, however long.
    fake.set(p, "stopped");
    await db.query(`update cloud_machine set "updatedAt" = now() - interval '30 days' where id = $1`, [machine.id]);
    await cloudMod.sweep(cloud);
    r = await row(machine.id);
    assert.deepEqual([r.state, r.providerId], ["paused", p]);
    assert.ok(fake.held(p), "the provider still has it");
    await assert.rejects(plane.resumeMachine(cloud, USER, machine.id, "http://site"), { code: "no_usage_left" });
    // Credit again: the same machine wakes, on a new run.
    await db.query(`insert into cloud_credit (id, "organizationId", "amountCents", kind, "createdAt") values ($1, $2, 1000, 'topup', now())`, [`${ORG}-more`, ORG]);
    const woken = await plane.resumeMachine(cloud, USER, machine.id, "http://site");
    assert.equal(woken.machine.id, machine.id);
    r = await row(machine.id);
    assert.deepEqual([r.state, r.providerId], ["awake", p]);
    assert.equal((await runs(machine.id)).length, 2);
    fake.set(p, "running");
    await beat(p, machine.id, { busy: true });
    assert.equal((await row(machine.id)).state, "awake");
  });

  test("a bot's machine pauses the same way when its org runs out, and one org's zero pauses no other's", async () => {
    await setPlan({ plan: "bots", included: 100 });
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { kind: "bot", task: "Dray" });
    const p = (await row(machine.id)).providerId;
    fake.set(p, "running");
    // Another org at zero changes nothing here.
    const other = `${ORG}-zero`;
    await db.query(`insert into organization (id, name, slug, "createdAt") values ($1, $1, $1, now())`, [other]);
    assert.equal(await meter.spentOut(other), true);
    await beat(p, machine.id, { busy: true });
    assert.equal((await row(machine.id)).state, "awake");
    await db.query(`delete from organization where id = $1`, [other]);
    // 40 hours at a bot machine's 5c/h is the plan's $1 twice over.
    await db.query(`update machine_run set "startedAt" = now() - interval '40 hours' where "machineId" = $1`, [machine.id]);
    await beat(p, machine.id, { busy: true });
    const r = await row(machine.id);
    assert.deepEqual([r.state, r.kind, r.providerId], ["paused", "bot", p]);
  });

  test("an open run counts to its last heartbeat, and a silent machine is paused and closed there", async () => {
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { repo: REPO });
    const p = (await row(machine.id)).providerId;
    fake.set(p, "running");
    await db.query(`update machine_run set "startedAt" = now() - interval '2 hours', "lastSeenAt" = now() - interval '1 hour' where "machineId" = $1`, [machine.id]);
    const [open] = await runs(machine.id);
    // An hour of beats, then five minutes' grace.
    assert.equal(Math.round(meter.spent([open], 0, Date.now() + 1, Date.now()).seconds / 60), 65);
    await cloudMod.sweep(cloud);
    const [closed] = await runs(machine.id);
    assert.equal(closed.endedAt.getTime(), closed.lastSeenAt.getTime());
    assert.equal((await row(machine.id)).state, "paused");
    assert.equal(fake.held(p).state, "stopping");
    await assert.rejects(
      db.query(`insert into machine_run (id, "organizationId", "machineId", size, "startedAt", "perHourCents") values ($1, $2, $3, '2cpu-4gb', now(), 5), ($4, $2, $3, '2cpu-4gb', now(), 5)`, [
        `${machine.id}-a`,
        ORG,
        machine.id,
        `${machine.id}-b`,
      ]),
      /machine_run_machineId_open_uidx/,
    );
  });

  test("an org admin can delete a member's machine; a plain member can't wake it", async () => {
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { repo: REPO });
    await db.query(`insert into member (id, "organizationId", "userId", role, "createdAt") values ($1, $2, $3, 'member', now())`, [`${ORG}-m2`, ORG, OTHER_USER]);
    try {
      await assert.rejects(plane.resumeMachine(cloud, OTHER_USER, machine.id, "http://site"), { code: "not_found" });
      await db.query(`update member set role = 'admin' where id = $1`, [`${ORG}-m2`]);
      await plane.deleteMachine(cloud, OTHER_USER, machine.id);
      assert.equal((await row(machine.id)).state, "deleted");
    } finally {
      await db.query(`delete from member where id = $1`, [`${ORG}-m2`]);
    }
  });

  test("an org with machine history can't be deleted out from under it", async () => {
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { repo: REPO });
    await assert.rejects(db.query(`delete from organization where id = $1`, [ORG]), /violates foreign key/);
    assert.ok(await row(machine.id));
  });

  test("max concurrent cloud tasks: 3 on the trial, the plan's own on Starter, one more per $2 of credit bought, and Free on bought credit alone", async () => {
    // Free with $5 bought: Cloud opens, and $5 buys two.
    await setPlan({ plan: "free", credit: 500 });
    for (let i = 0; i < 2; i++) await plane.startMachine(cloud, USER, "http://site", { repo: REPO });
    await assert.rejects(plane.startMachine(cloud, USER, "http://site", { repo: REPO }), { code: "machine_cap" });
    await assert.rejects(plane.startMachine(cloud, USER, "http://site", { repo: REPO, size: "8cpu-16gb" }), { code: "size_not_in_plan" });

    await setPlan({ plan: "free", credit: 500, kind: "trial" });
    for (let i = 0; i < 3; i++) await plane.startMachine(cloud, USER, "http://site", { repo: REPO });
    await assert.rejects(plane.startMachine(cloud, USER, "http://site", { repo: REPO }), { code: "machine_cap" });

    await setPlan({ credit: 2400 });
    // Starter's 25, and $24 of credit buys 12 more.
    for (let i = 0; i < 37; i++) await plane.startMachine(cloud, USER, "http://site", { repo: REPO });
    await assert.rejects(plane.startMachine(cloud, USER, "http://site", { repo: REPO }), {
      code: "machine_cap",
      message: "This organization is at its max concurrent cloud tasks (37).",
    });
  });

  test("a failed create takes its run and row back", async () => {
    const { ProviderError } = await import("../src/lib/cloud/provider.ts");
    fake.failNext(new ProviderError(502, "down", "down"));
    await assert.rejects(plane.startMachine(cloud, USER, "http://site", { repo: REPO }));
    assert.equal((await db.query(`select count(*) from machine_run where "organizationId" = $1`, [ORG])).rows[0].count, "0");
    assert.equal((await db.query(`select count(*) from cloud_machine where "organizationId" = $1`, [ORG])).rows[0].count, "0");
  });

  test("a failed wake leaves a run it didn't open alone", async () => {
    // Awake with its run open, the machine stopping before a sweep saw it:
    // the wake finds the run already open, and its failure must not take it.
    const { machine } = await plane.startMachine(cloud, USER, "http://site", { repo: REPO });
    const p = (await row(machine.id)).providerId;
    fake.set(p, "stopping");
    const [before] = await runs(machine.id);
    await assert.rejects(plane.resumeMachine(cloud, USER, machine.id, "http://site"), { code: "not_stopped" });
    const after = await runs(machine.id);
    assert.equal(after.length, 1);
    assert.equal(after[0].id, before.id);
    assert.equal(after[0].endedAt, null);
    await db.query(`delete from machine_run where "machineId" = $1`, [machine.id]);
    await db.query(`delete from cloud_machine where id = $1`, [machine.id]);
  });

  test("Starter takes sizes up to 8 vCPU · 16 GB, Pro every one, the trial up to 4 vCPU · 8 GB", () => {
    const row = (plan) => ({ plan, status: "active", priceCents: 0, includedCents: 0, periodStart: new Date(), periodEnd: new Date() });
    const allowed = (plan) => meter.sizesFor(row(plan)).filter((z) => z.allowed).map((z) => z.id);
    assert.deepEqual(allowed("starter"), ["2cpu-4gb", "4cpu-8gb", "8cpu-16gb"]);
    assert.deepEqual(allowed("pro"), ["2cpu-4gb", "4cpu-8gb", "8cpu-16gb", "16cpu-32gb"]);
    assert.deepEqual(allowed("free"), ["2cpu-4gb", "4cpu-8gb"]);
    assert.deepEqual(meter.sizesFor(row("pro")).map((z) => z.name), ["2 vCPU · 4 GB", "4 vCPU · 8 GB", "8 vCPU · 16 GB", "16 vCPU · 32 GB"]);
  });

  test("days split at UTC midnight", () => {
    const run = { startedAt: new Date("2026-12-01T23:00:00Z"), endedAt: new Date("2026-12-02T01:30:00Z"), lastSeenAt: null, perHourCents: 10 };
    const from = Date.parse("2026-12-01T00:00:00Z");
    assert.deepEqual(meter.days([run], from, from + 3 * 86_400_000, Date.parse("2026-12-03T12:00:00Z")), [
      { day: "2026-12-01", seconds: 3600, cents: 10 },
      { day: "2026-12-02", seconds: 5400, cents: 15 },
    ]);
  });
});
