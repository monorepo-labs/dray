import { createHash, createHmac, timingSafeEqual } from "node:crypto";
import { pool } from "../db.ts";
import { appConfigured, GitHubError } from "./github-app.ts";
import { bind, isSlug, mint, readGrant, RepoRefused } from "./github.ts";
import { closeRun, paidPlan, planOf, seen, spentOut } from "./meter.ts";
import { type Machine, type Plan, type Provider, ProviderError } from "./provider.ts";
import { archiveKey, type R2, remove } from "./r2.ts";

/// Dray Cloud's control plane, the machine's side: heartbeats, disks and
/// GitHub tokens. One machine per task, owned by the user who started it and
/// billed to the repo's org (`machines.ts` is the user's side), or a bot's
/// own. A machine is a `cloud_machine` row whose id outlives the provider's
/// machine under it: a task idle a day is snapshotted, its machine deleted,
/// and made again from the snapshot at the next message. A bot's only pauses,
/// since its reply can't wait on a machine being made.

/// `DRAY_CLOUD_IMAGE` names another saved image, a staging build of it say.
export const PLAN: Plan = { image: process.env.DRAY_CLOUD_IMAGE || "dray-cloud", port: 7317, idleSeconds: 900 };

/// Idle time before a machine is archived and paused, off the idle report.
export const pauseAfter = () => Number(process.env.DRAY_CLOUD_PAUSE_AFTER) || 600;

/// The idle a heartbeat's machine is paused after: its own `pauseAfter`
/// where shorter, which a machine woken only to be looked at asks for (five
/// minutes, from Settings › Agents). Never longer than ours.
export function pauseLimit(idle: unknown): number {
  const asked = Number((idle as { pauseAfter?: unknown } | undefined)?.pauseAfter);
  return asked > 0 ? Math.min(asked, pauseAfter()) : pauseAfter();
}
/// Idle time before a paused task's machine is snapshotted and deleted.
export const deleteAfter = () => Number(process.env.DRAY_CLOUD_DELETE_AFTER) || 86_400;

export type Cloud = { provider: Provider; secret: string; r2: R2 | null };

/// Derived, never stored: each machine's serve token and heartbeat secret
/// come from `DRAY_CLOUD_SECRET` and the row's id, so one machine's token
/// opens no other. Rotating the secret strands every machine.
const derive = (secret: string, what: string) => createHmac("sha256", secret).update(what).digest("hex");
export const serveToken = (c: Cloud, id: string) => derive(c.secret, `serve-token:${id}`);
export const machineSecret = (c: Cloud, id: string) => derive(c.secret, `machine:${id}`);
export const grantKey = (c: Cloud) => derive(c.secret, "github-grant");

export function same(a: string, b: string) {
  const hash = (s: string) => createHash("sha256").update(s).digest();
  return timingSafeEqual(hash(a), hash(b));
}

export function bearer(req: Request) {
  const auth = req.headers.get("authorization") ?? "";
  return auth.startsWith("Bearer ") ? auth.slice(7).trim() : "";
}

const error = (status: number, error: string, message?: string) =>
  Response.json(message ? { error, message } : { error }, { status });

/// What a task keeps once its machine goes: the provider's snapshot of its
/// disk, by name, `ready` once it can be made from; or, from before
/// snapshots, the session ids archived in R2.
export type Kept = { snapshot: string; ready?: boolean; asked?: number } | string[] | null;

export type Row = {
  id: string;
  organizationId: string;
  userId: string | null;
  kind: "task" | "bot";
  slug: string;
  size: string;
  state: "awake" | "paused" | "archived" | "deleted";
  providerId: string | null;
  archived: Kept;
  idleSince: Date | null;
};

export const ROW = `id, "organizationId", "userId", kind, slug, size, state, "providerId", archived, "idleSince"`;

/// How early a paused bot is woken for its routine: the wake cron's minute
/// and a resume's few seconds. A bot whose routine is nearer stays awake.
export const WAKE_LEAD = 120;

const dateOf = (v: unknown) => {
  const t = typeof v === "string" ? Date.parse(v) : NaN;
  return Number.isNaN(t) ? null : new Date(t);
};

export const snapshotOf = (kept: Kept) => (kept && !Array.isArray(kept) ? kept : null);
/// A task whose machine can go: its disk is in a ready snapshot, or its
/// sessions in R2.
export const restorable = (kept: Kept) => (Array.isArray(kept) ? kept.length > 0 : !!snapshotOf(kept)?.ready);
/// The snapshot a task's machine is saved under. One per task: a later one
/// replaces it.
export const snapshotName = (id: string) => `dray-task-${id}`;

/// A session id as dray-serve mints them: it lands in an R2 key.
export const sessionShaped = (s: unknown): s is string => typeof s === "string" && /^[A-Za-z0-9_-]{1,64}$/.test(s);

/// Turns a failure into its answer: a refusal keeps 400, 402, 403, 404, 409
/// and 429, which say what the reader can change (a bad repo or size, no
/// plan, no org, a size past the plan, a gone machine, the cap); GitHub's
/// refusal is a 409 with its sentence; anything else is a 502.
export async function answer(name: string, work: () => Promise<Response>): Promise<Response> {
  try {
    return await work();
  } catch (e) {
    if (e instanceof RepoRefused) return error(409, "github", e.message);
    if (e instanceof GitHubError) {
      console.error(`github ${e.status}: ${e.message}`);
      return error(502, "github_unavailable", e.message);
    }
    if (!(e instanceof ProviderError)) throw e;
    console.error(`${name} ${e.status} ${e.code}: ${e.message}`);
    const status = [400, 402, 403, 404, 409, 429].includes(e.status) ? e.status : 502;
    return error(status, e.code, e.message);
  }
}

/// The row of the provider machine `sandbox`, where the bearer is its own secret.
async function machineRow(cloud: Cloud, req: Request, sandbox: string) {
  const { rows } = await pool.query<Row>(`select ${ROW} from cloud_machine where "providerId" = $1 and state <> 'deleted'`, [sandbox]);
  const row = rows[0];
  return row && same(bearer(req), machineSecret(cloud, row.id)) ? row : null;
}

/// Wraps a route a machine calls: the body's `sandbox` names its provider
/// machine, and the bearer must be that machine's own secret.
export function machineRoute(pick: () => Cloud | null, handler: (cloud: Cloud, row: Row, body: Record<string, unknown>) => Promise<Response>) {
  return async (req: Request) => {
    const cloud = pick();
    if (!cloud) return new Response(null, { status: 404 });
    const body = await req.json().catch(() => null);
    if (typeof body?.sandbox !== "string") return error(400, "invalid_body");
    const row = await machineRow(cloud, req, body.sandbox);
    if (!row) return error(401, "unauthorized");
    return answer(cloud.provider.name, () => handler(cloud, row, body));
  };
}

/// Pauses a machine, ending its run. `archived` is what an R2 archive left,
/// where a machine from before snapshots was asked for one; null keeps the
/// machine. Archives of sessions it no longer holds are deleted.
export async function pauseRow(cloud: Cloud, row: Row, archived: string[] | null = null) {
  const m = row.providerId ? await cloud.provider.get(row.providerId) : null;
  if (m) await cloud.provider.pause(m);
  // Only an awake row: a delete or another pause may have landed meanwhile.
  const { rowCount } = await pool.query(
    `update cloud_machine set state = 'paused', archived = $2, "updatedAt" = now() where id = $1 and state = 'awake'`,
    [row.id, archived === null ? null : JSON.stringify(archived)],
  );
  if (!rowCount) return;
  await closeRun(row.id);
  if (cloud.r2 && archived && Array.isArray(row.archived)) {
    for (const s of row.archived) if (!archived.includes(s)) await remove(cloud.r2, archiveKey(row.id, s)).catch(() => {});
  }
}

/// A disk this full is grown.
const DISK_FULL = 0.9;
/// The disk of the machine a user's bots share, from the start.
export const BOT_DISK_GB = 20;
/// The most a task's disk grows to: Instabox Pro's per-machine cap.
const maxTaskDisk = () => Number(process.env.DRAY_CLOUD_MAX_DISK_GB) || 200;
/// A grow asked for, by row, so a heartbeat a minute apart asks once.
const grown = new Map<string, number>();
const GROW_GAP = 10 * 60_000;

/// The size a disk this full grows to, or null where it is at its most: a
/// bot machine's one size (one made smaller before it grows to it), or a
/// task's half again, in whole 5 GB, up to the cap.
export function grownDisk(kind: Row["kind"], totalGb: number): number | null {
  if (kind === "bot") return totalGb + 0.5 < BOT_DISK_GB ? BOT_DISK_GB : null;
  const next = Math.min(maxTaskDisk(), Math.ceil((totalGb * 1.5) / 5) * 5);
  return next > totalGb + 0.5 ? next : null;
}

/// Grows a machine's disk past `DISK_FULL`, off the heartbeat's report.
/// Failures are said and left: a plan that sizes no disk refuses every time.
async function growDisk(cloud: Cloud, row: Row, m: Machine, disk: unknown) {
  const d = disk as { usedBytes?: unknown; totalBytes?: unknown } | null;
  const used = Number(d?.usedBytes);
  const total = Number(d?.totalBytes);
  if (!cloud.provider.resizeDisk || !(total > 0) || !(used >= 0) || used / total < DISK_FULL) return;
  if (Date.now() - (grown.get(row.id) ?? 0) < GROW_GAP) return;
  const target = grownDisk(row.kind, total / 2 ** 30);
  if (!target) return;
  grown.set(row.id, Date.now());
  await cloud.provider
    .resizeDisk(m, target)
    .then(() => console.log(`cloud ${row.id}: disk grown to ${target} GB`))
    .catch((e) => console.error(`cloud ${row.id}: disk not grown to ${target} GB: ${e instanceof Error ? e.message : e}`));
}

/// Every minute from a machine: its idle report, its disk and the sessions it
/// holds. Busy, or idle under `pauseAfter`, keeps it awake; past that it is
/// paused, a task's and a bot's alike, and so is any machine of an org with
/// nothing left to spend. A disk past 90% is grown. The first
/// beat from a machine made from a task's snapshot deletes the snapshot.
export async function heartbeat(cloud: Cloud, row: Row, body: Record<string, unknown>) {
  if (typeof body.busy !== "boolean") return error(400, "invalid_body");
  if (row.state !== "awake") return new Response(null, { status: 204 });
  const idle = body.idle as { idleSeconds?: unknown } | undefined;
  const idleSeconds = body.busy ? 0 : Math.max(0, Number(idle?.idleSeconds) || 0);
  const since = body.busy ? null : new Date(Date.now() - idleSeconds * 1000);
  const wakeAt = row.kind === "bot" ? dateOf(body.nextRoutineAt) : null;
  await pool.query(`update cloud_machine set "idleSince" = $2, "wakeAt" = $3, "updatedAt" = now() where id = $1`, [row.id, since, wakeAt]);
  await seen(row.id);
  // Nothing left to spend: paused whatever it is doing and never deleted, so
  // the next message wakes it once the org has a plan or credit to cover it.
  // Here, since `admit` only ever looks at a start or a wake.
  if (await spentOut(row.organizationId)) {
    await pauseRow(cloud, row);
    return new Response(null, { status: 204 });
  }
  const m = row.providerId ? await cloud.provider.get(row.providerId) : null;
  if (!m) return new Response(null, { status: 204 });
  const kept = snapshotOf(row.archived);
  if (kept?.ready && cloud.provider.deleteSnapshot) {
    await cloud.provider.deleteSnapshot(kept.snapshot);
    await pool.query(`update cloud_machine set archived = null where id = $1`, [row.id]);
  }
  await growDisk(cloud, row, m, body.disk);
  const routineSoon = !!wakeAt && wakeAt.getTime() - Date.now() < WAKE_LEAD * 1000;
  if (body.busy || idleSeconds < pauseLimit(body.idle) || routineSoon) {
    if (m.state === "running" || m.state === "starting") await cloud.provider.keepAwake(m);
    return new Response(null, { status: 204 });
  }
  await pauseRow(cloud, row);
  return new Response(null, { status: 204 });
}

/// A machine's R2 archives are up, from a build that still archives when the
/// heartbeat asks; nothing asks any more, but one mid-archive still lands.
/// Paused unless it woke meanwhile.
export async function archived(cloud: Cloud, row: Row, body: Record<string, unknown>) {
  if (row.state !== "awake") return new Response(null, { status: 204 });
  const idle = body.idle as { idle?: unknown } | undefined;
  if (idle?.idle === false) return new Response(null, { status: 204 });
  const done = (Array.isArray(body.archived) ? body.archived : []).filter(sessionShaped);
  const failed = Array.isArray(body.failed) ? body.failed : [];
  for (const f of failed) console.error(`cloud ${row.id}: archive failed: ${JSON.stringify(f).slice(0, 500)}`);
  await pauseRow(cloud, row, failed.length ? null : done);
  return new Response(null, { status: 204 });
}

/// Trades a machine's grant for a token on its one repo. Only a machine up
/// under the grant's tag may: a stopped or deleted one's grant is dead.
export async function githubToken(cloud: Cloud, req: Request) {
  if (!appConfigured()) return new Response(null, { status: 404 });
  const grant = readGrant(bearer(req), grantKey(cloud));
  if (!grant) return error(401, "unauthorized");
  const alive = async (tag: string) => {
    const m = await cloud.provider.tagged(tag);
    return m?.state === "starting" || m?.state === "running";
  };
  return Response.json(await mint(grant, alive));
}

/// A token on one repo for a bot's machine, which no one repo owns: asked per
/// repo, and only for a repo whose owner is one of the bot's org's GitHub
/// accounts, with the Dray GitHub App on it and the bot's user able to push.
/// Tokens are an hour long and never stored, as a task's are.
export async function botGithubToken(cloud: Cloud, row: Row, body: Record<string, unknown>) {
  if (!appConfigured()) return new Response(null, { status: 404 });
  if (row.kind !== "bot") return error(409, "not_a_bot", "This machine has its own repo's token.");
  if (!isSlug(body.repo)) return error(400, "invalid_repo");
  const repo = body.repo;
  const owner = repo.split("/")[0].toLowerCase();
  const { rowCount } = await pool.query(`select 1 from org_github_account where "organizationId" = $1 and lower(login) = $2`, [
    row.organizationId,
    owner,
  ]);
  if (!rowCount) throw new RepoRefused(`${repo.split("/")[0]} isn't one of this organization's GitHub accounts on Dray.`);
  if (!row.userId) throw new RepoRefused("The person who made this bot has left its organization.");
  const key = grantKey(cloud);
  const grant = readGrant((await bind(row.userId, repo, key)).grant, key)!;
  return Response.json(await mint(grant, async () => row.state === "awake"));
}

/// Days a bot machine outlives the paid plan it ran on: a failed renewal
/// ends a subscription at once, and the user gets a week to pay again.
const BOT_GRACE_DAYS = 7;

/// Whether an org's bot machine is to go: it had a paid plan, and that plan
/// ended more than [`BOT_GRACE_DAYS`] ago. An org that never paid keeps its
/// machine, which ran on credit before Cloud for bots needed a plan: it only
/// pauses when the credit runs out.
async function botPlanLapsed(orgId: string): Promise<boolean> {
  if (paidPlan(await planOf(pool, orgId))) return false;
  const { rows } = await pool.query<{ ended: Date | null }>(
    `select max("periodEnd") as ended from cloud_period where "organizationId" = $1 and plan <> 'free'`,
    [orgId],
  );
  const ended = rows[0]?.ended;
  return !!ended && Date.now() - ended.getTime() > BOT_GRACE_DAYS * 86_400_000;
}

/// Deletes a bot machine whose plan has lapsed. Claimed first, so a wake
/// landing meanwhile finds it deleted rather than resuming a machine about
/// to go; put back if the provider refuses, for the next sweep.
async function dropBotMachine(cloud: Cloud, row: Row, m: Machine | undefined) {
  const { rowCount } = await pool.query(
    `update cloud_machine set state = 'deleted', "providerId" = null, "updatedAt" = now() where id = $1 and state = $2`,
    [row.id, row.state],
  );
  if (!rowCount) return;
  await closeRun(row.id);
  if (!m) return;
  await cloud.provider.delete(m).then(
    () => console.log(`cloud ${row.id}: bot machine deleted, its plan ended`),
    async (e) => {
      console.error(`cloud ${row.id}: bot machine not deleted:`, e);
      await pool.query(`update cloud_machine set state = $2, "providerId" = $3 where id = $1 and state = 'deleted'`, [row.id, row.state, m.id]);
    },
  );
}

/// A machine awake this long with no heartbeat is broken or lost: paused,
/// its run closed at the last beat.
const SILENT = 15 * 60;
/// How long after a wake a provider's "paused" is taken for lag, not a stop.
const WAKING = 120;

/// Brings rows in line with the provider, for one user's machines or all:
/// a machine the provider stopped on its own, or one silent past `SILENT`,
/// ends its run at its last heartbeat; one gone ends its task. A task's
/// machine paused past `deleteAfter` is snapshotted, and deleted once the
/// snapshot is ready. A bot's is never snapshotted or deleted for idleness,
/// only a week after the paid plan it ran on ended ([`botPlanLapsed`]): a
/// canceled plan ends at the close of the paid period.
export async function sweep(cloud: Cloud, userId?: string) {
  const { rows } = await pool.query<Row & { lastSeenAt: Date | null; wokeAt: Date | null }>(
    `select ${ROW.split(", ").map((c) => `c.${c}`).join(", ")}, r."lastSeenAt", r."startedAt" as "wokeAt"
       from cloud_machine c left join machine_run r on r."machineId" = c.id and r."endedAt" is null
      where c.state in ('awake', 'paused') and c."providerId" is not null ${userId ? `and c."userId" = $1` : ""}`,
    userId ? [userId] : [],
  );
  if (!rows.length) return;
  const listed = new Map((await cloud.provider.list()).map((m) => [m.id, m]));
  const now = Date.now();
  const lapsed = new Map<string, boolean>();
  for (const row of rows) {
    const m = listed.get(row.providerId!);
    if (row.kind === "bot") {
      if (!lapsed.has(row.organizationId)) lapsed.set(row.organizationId, await botPlanLapsed(row.organizationId));
      if (lapsed.get(row.organizationId)) {
        await dropBotMachine(cloud, row, m);
        continue;
      }
    }
    if (!m) {
      console.error(`cloud ${row.id}: ${row.providerId} is gone from ${cloud.provider.name}`);
      await pool.query(`update cloud_machine set state = $2, "providerId" = null, "updatedAt" = now() where id = $1 and state = $3`, [
        row.id,
        restorable(row.archived) ? "archived" : "deleted",
        row.state,
      ]);
      await closeRun(row.id, true);
      continue;
    }
    if (row.state === "awake") {
      // Just woken, the provider's list can still say paused for a moment.
      const waking = !!row.wokeAt && now - row.wokeAt.getTime() < WAKING * 1000;
      const stopped = !waking && (m.state === "stopped" || m.state === "stopping" || m.state === "error");
      const silent = row.lastSeenAt && (now - row.lastSeenAt.getTime()) / 1000 > SILENT;
      if (stopped || silent) {
        // Written first and only over the awake row this read: a delete or a
        // pause landing meanwhile wins, and a machine deleting reads stopping.
        const { rowCount } = await pool.query(
          `update cloud_machine set state = 'paused', archived = null, "updatedAt" = now() where id = $1 and state = 'awake'`,
          [row.id],
        );
        if (!rowCount) continue;
        if (!stopped) await cloud.provider.pause(m);
        await closeRun(row.id, true);
      }
      continue;
    }
    const idleFor = row.idleSince ? (now - row.idleSince.getTime()) / 1000 : 0;
    if (row.kind === "bot" || idleFor < deleteAfter()) continue;
    const kept = snapshotOf(row.archived);
    const { snapshot, snapshotState } = cloud.provider;
    if (!Array.isArray(row.archived) && !kept?.ready) {
      // A provider with no snapshots keeps the machine paused.
      if (!snapshot || !snapshotState) continue;
      const name = snapshotName(row.id);
      const state = kept ? await snapshotState.call(cloud.provider, name) : null;
      if (state === "saving") continue;
      if (state !== "ready") {
        // None yet, or the last failed: save one, and look again next sweep.
        // Claimed over what this sweep read, so two sweeps at once save one.
        const { rowCount } = await pool.query(
          `update cloud_machine set archived = $2 where id = $1 and state = 'paused' and archived is not distinct from $3::jsonb`,
          [row.id, JSON.stringify({ snapshot: name, asked: now }), row.archived === null ? null : JSON.stringify(row.archived)],
        );
        if (!rowCount) continue;
        if (state === "failed") console.error(`cloud ${row.id}: snapshot ${name} failed; saving again`);
        await snapshot.call(cloud.provider, m, name).catch((e) => console.error(`cloud ${row.id}: snapshot ${name} not saved:`, e));
        continue;
      }
      await pool.query(`update cloud_machine set archived = $2 where id = $1 and state = 'paused'`, [row.id, JSON.stringify({ snapshot: name, ready: true })]);
      row.archived = { snapshot: name, ready: true };
    }
    if (restorable(row.archived)) {
      const { rowCount } = await pool.query(
        `update cloud_machine set state = 'archived', "providerId" = null, "updatedAt" = now() where id = $1 and state = 'paused' and "providerId" = $2`,
        [row.id, row.providerId],
      );
      if (!rowCount) continue;
      // Claimed first, so a wake landing now finds it archived and restores
      // rather than resuming a machine about to go; put back if the delete fails.
      await cloud.provider.delete(m).catch(async (e) => {
        await pool.query(`update cloud_machine set state = 'paused', "providerId" = $2 where id = $1 and state = 'archived'`, [row.id, row.providerId]);
        throw e;
      });
    }
  }
}
