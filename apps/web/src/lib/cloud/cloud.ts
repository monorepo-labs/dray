import { createHash, createHmac, timingSafeEqual } from "node:crypto";
import { pool } from "../db.ts";
import { appConfigured, GitHubError } from "./github-app.ts";
import { mint, readGrant, RepoRefused } from "./github.ts";
import { closeRun, seen } from "./meter.ts";
import { type Plan, type Provider, ProviderError } from "./provider.ts";
import { archiveKey, presign, type R2, remove } from "./r2.ts";

/// Dray Cloud's control plane, the machine's side: heartbeats, archives and
/// GitHub tokens. One machine per task, owned by the user who started it and
/// billed to the repo's org (`machines.ts` is the user's side). A machine is a
/// `cloud_machine` row whose id outlives the provider's machine under it: a
/// task asleep a day is archived to R2, its machine deleted, and restored on a
/// fresh one at the next message.

/// `DRAY_CLOUD_IMAGE` names another saved image, a staging build of it say.
export const PLAN: Plan = { image: process.env.DRAY_CLOUD_IMAGE || "dray-cloud", port: 7317, idleSeconds: 900 };

/// Idle time before a machine is archived and paused, off the idle report.
export const pauseAfter = () => Number(process.env.DRAY_CLOUD_PAUSE_AFTER) || 600;
/// Idle time before a paused machine is deleted, its tasks kept in R2.
export const deleteAfter = () => Number(process.env.DRAY_CLOUD_DELETE_AFTER) || 86_400;

export type Cloud = { provider: Provider; secret: string; r2: R2 | null };

/// Derived, never stored: each machine's serve token and heartbeat secret
/// come from `DRAY_CLOUD_SECRET` and the row's id, so one machine's token
/// opens no other. Rotating the secret strands every machine.
const derive = (secret: string, what: string) => createHmac("sha256", secret).update(what).digest("hex");
export const serveToken = (c: Cloud, id: string) => derive(c.secret, `serve-token:${id}`);
export const machineSecret = (c: Cloud, id: string) => derive(c.secret, `machine:${id}`);
export const grantKey = (c: Cloud) => derive(c.secret, "github-grant");

function same(a: string, b: string) {
  const hash = (s: string) => createHash("sha256").update(s).digest();
  return timingSafeEqual(hash(a), hash(b));
}

export function bearer(req: Request) {
  const auth = req.headers.get("authorization") ?? "";
  return auth.startsWith("Bearer ") ? auth.slice(7).trim() : "";
}

const error = (status: number, error: string, message?: string) =>
  Response.json(message ? { error, message } : { error }, { status });

export type Row = {
  id: string;
  organizationId: string;
  userId: string | null;
  slug: string;
  size: string;
  state: "awake" | "paused" | "archived" | "deleted";
  providerId: string | null;
  archived: string[] | null;
  idleSince: Date | null;
};

export const ROW = `id, "organizationId", "userId", slug, size, state, "providerId", archived, "idleSince"`;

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

/// Wraps a route a machine calls: the body's `sandbox` names its provider
/// machine, and the bearer must be that machine's own secret.
export function machineRoute(pick: () => Cloud | null, handler: (cloud: Cloud, row: Row, body: Record<string, unknown>) => Promise<Response>) {
  return async (req: Request) => {
    const cloud = pick();
    if (!cloud) return new Response(null, { status: 404 });
    const body = await req.json().catch(() => null);
    if (typeof body?.sandbox !== "string") return error(400, "invalid_body");
    const { rows } = await pool.query<Row>(`select ${ROW} from cloud_machine where "providerId" = $1 and state <> 'deleted'`, [body.sandbox]);
    const row = rows[0];
    if (!row || !same(bearer(req), machineSecret(cloud, row.id))) return error(401, "unauthorized");
    return answer(cloud.provider.name, () => handler(cloud, row, body));
  };
}

/// Pauses a machine whose tasks are archived (`archived`, or null where an
/// archive failed and the machine must be kept), ending its run. Archives of
/// sessions it no longer holds are deleted.
export async function pauseRow(cloud: Cloud, row: Row, archived: string[] | null) {
  const m = row.providerId ? await cloud.provider.get(row.providerId) : null;
  if (m) await cloud.provider.pause(m);
  // Only an awake row: a delete or another pause may have landed meanwhile.
  const { rowCount } = await pool.query(
    `update cloud_machine set state = 'paused', archived = $2, "updatedAt" = now() where id = $1 and state = 'awake'`,
    [row.id, archived === null ? null : JSON.stringify(archived)],
  );
  if (!rowCount) return;
  await closeRun(row.id);
  if (cloud.r2 && archived) {
    for (const s of row.archived ?? []) if (!archived.includes(s)) await remove(cloud.r2, archiveKey(row.id, s)).catch(() => {});
  }
}

/// Every minute from a machine: its idle report and the sessions it holds.
/// Busy, or idle under `pauseAfter`, keeps it awake. Past that the answer
/// asks it to archive each session to its own presigned URL; with nothing to
/// archive, or no R2, it is paused at once.
export async function heartbeat(cloud: Cloud, row: Row, body: Record<string, unknown>) {
  if (typeof body.busy !== "boolean") return error(400, "invalid_body");
  if (row.state !== "awake") return new Response(null, { status: 204 });
  const idle = body.idle as { idleSeconds?: unknown } | undefined;
  const idleSeconds = body.busy ? 0 : Math.max(0, Number(idle?.idleSeconds) || 0);
  const since = body.busy ? null : new Date(Date.now() - idleSeconds * 1000);
  await pool.query(`update cloud_machine set "idleSince" = $2, "updatedAt" = now() where id = $1`, [row.id, since]);
  await seen(row.id);
  const m = row.providerId ? await cloud.provider.get(row.providerId) : null;
  if (!m) return new Response(null, { status: 204 });
  if (body.busy || idleSeconds < pauseAfter()) {
    if (m.state === "running" || m.state === "starting") await cloud.provider.keepAwake(m);
    return new Response(null, { status: 204 });
  }
  const sessions = (Array.isArray(body.sessions) ? body.sessions : []).filter(sessionShaped);
  if (!sessions.length) {
    await pauseRow(cloud, row, []);
    return new Response(null, { status: 204 });
  }
  if (!cloud.r2) {
    await pauseRow(cloud, row, null);
    return new Response(null, { status: 204 });
  }
  const r2 = cloud.r2;
  return Response.json({ archive: Object.fromEntries(sessions.map((s) => [s, presign(r2, "PUT", archiveKey(row.id, s))])) });
}

/// A machine's archives are up. Paused unless it woke meanwhile: its report
/// says so, and the next idle spell archives again.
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

/// The Claude login of the user a machine's grant names, for that machine's
/// agents to hold in memory. Same checks as a GitHub token: only a machine up
/// under the grant's tag. 404 where the user has signed Cloud into no Claude.
export async function claudeToken(cloud: Cloud, req: Request) {
  const grant = readGrant(bearer(req), grantKey(cloud));
  if (!grant) return error(401, "unauthorized");
  const m = await cloud.provider.tagged(grant.n);
  if (m?.state !== "starting" && m?.state !== "running") return error(401, "unauthorized");
  // Loaded here, so the plane's tests run without Postgres.
  const { claudeTokenFor } = await import("./agent-login.ts");
  const token = await claudeTokenFor(grant.u);
  return token ? Response.json({ token }) : error(404, "not_signed_in", "Sign Cloud in to Claude in Settings › Cloud.");
}

/// A machine awake this long with no heartbeat is broken or lost: paused,
/// its run closed at the last beat.
const SILENT = 15 * 60;

/// Brings rows in line with the provider, for one user's machines or all:
/// a machine the provider stopped on its own, or one silent past `SILENT`,
/// ends its run at its last heartbeat; one gone ends its task; and one paused
/// past `deleteAfter` with its tasks in R2 is deleted.
export async function sweep(cloud: Cloud, userId?: string) {
  const { rows } = await pool.query<Row & { lastSeenAt: Date | null }>(
    `select ${ROW.split(", ").map((c) => `c.${c}`).join(", ")}, r."lastSeenAt"
       from cloud_machine c left join machine_run r on r."machineId" = c.id and r."endedAt" is null
      where c.state in ('awake', 'paused') and c."providerId" is not null ${userId ? `and c."userId" = $1` : ""}`,
    userId ? [userId] : [],
  );
  if (!rows.length) return;
  const listed = new Map((await cloud.provider.list()).map((m) => [m.id, m]));
  const now = Date.now();
  for (const row of rows) {
    const m = listed.get(row.providerId!);
    if (!m) {
      console.error(`cloud ${row.id}: ${row.providerId} is gone from ${cloud.provider.name}`);
      await pool.query(`update cloud_machine set state = $2, "providerId" = null, "updatedAt" = now() where id = $1 and state = $3`, [
        row.id,
        row.archived ? "archived" : "deleted",
        row.state,
      ]);
      await closeRun(row.id, true);
      continue;
    }
    if (row.state === "awake") {
      const stopped = m.state === "stopped" || m.state === "stopping" || m.state === "error";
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
    if (row.archived && idleFor >= deleteAfter()) {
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
