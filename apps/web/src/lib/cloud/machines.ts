import { pool } from "../db.ts";
import { type Cloud, deleteAfter, grantKey, machineSecret, PLAN, ROW, type Row, serveToken, sweep } from "./cloud.ts";
import { appConfigured } from "./github-app.ts";
import { bind, isSlug } from "./github.ts";
import { admit, cancelRun, closeRun, isSize, type Size, specOf } from "./meter.ts";
import { DEFAULT_MACHINE, machineById } from "../plans.ts";
import { type File, ProviderError } from "./provider.ts";
import { archiveKey, presign, remove } from "./r2.ts";

/// Dray Cloud as a signed-in user drives it: their machines, a new one for a
/// task, waking one, deleting a settled task's. Every call acts for one user
/// and the org their repo belongs to.

const refused = (status: number, code: string, message: string) => new ProviderError(status, code, message);
const gone = () => refused(404, "not_found", "Dray Cloud no longer has that machine.");

/// How the app reads a machine. Anything not awake reads as stopped, whether
/// paused or archived: the app wakes both the same way and draws neither.
export type MachineView = { id: string; state: string; url: string | null; token: string };

/// A sweep per user at most this often, riding the app's 30s listing; the
/// cron sweeps everyone.
const SWEEP_GAP = 60_000;
const swept = new Map<string, number>();

export async function listMachines(cloud: Cloud, userId: string): Promise<{ machines: MachineView[] }> {
  if (Date.now() - (swept.get(userId) ?? 0) > SWEEP_GAP) {
    swept.set(userId, Date.now());
    await sweep(cloud, userId).catch((e) => console.error(`cloud sweep for ${userId}:`, e));
  }
  const { rows } = await pool.query<Row>(`select ${ROW} from cloud_machine where "userId" = $1 and state <> 'deleted' order by "createdAt"`, [userId]);
  const listed = rows.some((r) => r.providerId) ? new Map((await cloud.provider.list()).map((m) => [m.id, m])) : new Map();
  return {
    machines: rows.map((r) => {
      const m = r.providerId ? listed.get(r.providerId) : undefined;
      const state = r.state === "awake" ? (m?.state ?? "starting") : "stopped";
      return { id: r.id, state, url: m?.url ?? null, token: serveToken(cloud, r.id) };
    }),
  };
}

/// The org that runs `slug` for `userId`: one of their orgs on a plan whose
/// GitHub owners hold the repo, or that holds the project. Two ask which,
/// unless `org` names one of them.
async function orgFor(userId: string, slug: string, org: unknown): Promise<string> {
  const owner = slug.split("/")[0].toLowerCase();
  const { rows } = await pool.query<{ id: string }>(
    `select distinct o.id from member m join organization o on o.id = m."organizationId"
      where m."userId" = $1 and (
        exists (select 1 from org_github_account g where g."organizationId" = o.id and lower(g.login) = $2)
        or exists (select 1 from cloud_project p where p."organizationId" = o.id and p.slug = $3))`,
    [userId, owner, slug.toLowerCase()],
  );
  const ids = rows.map((r) => r.id);
  if (typeof org === "string" && ids.includes(org)) return org;
  if (ids.length === 1) return ids[0];
  if (!ids.length) throw refused(403, "no_org", `None of your organizations runs ${slug} on Cloud.`);
  throw refused(409, "choose_org", `${slug} belongs to more than one of your organizations. Pick one in Settings › Cloud.`);
}

/// The project's built base, where its org has one.
async function baseImage(orgId: string, slug: string): Promise<string | undefined> {
  const { rows } = await pool.query<{ snapshot: string | null }>(
    `select snapshot from cloud_project where "organizationId" = $1 and slug = $2 and status = 'ready'`,
    [orgId, slug.toLowerCase()],
  );
  return rows[0]?.snapshot ?? undefined;
}

/// Where a machine heartbeats back to. A local site is out of a machine's
/// reach, so `DRAY_CLOUD_PUBLIC_URL` names a tunnel in front of it.
const callback = (origin: string) => `${(process.env.DRAY_CLOUD_PUBLIC_URL || origin).replace(/\/$/, "")}/api/cloud`;

/// The files a new provider machine starts with, in the order written: the
/// restore first, since dray-serve starts once the other two exist.
async function filesFor(cloud: Cloud, row: { id: string; slug: string }, actor: string, origin: string, restore: string[]) {
  const github = appConfigured() ? await bind(actor, row.slug, grantKey(cloud)) : undefined;
  const files: File[] = [];
  if (restore.length && cloud.r2) {
    const r2 = cloud.r2;
    const sessions = restore.map((id) => ({ id, url: presign(r2, "GET", archiveKey(row.id, id), 6 * 3600) }));
    files.push({ path: ".dray/cloud-restore.json", content: JSON.stringify({ sessions }) });
  }
  files.push(
    { path: ".dray/serve-token", content: serveToken(cloud, row.id) },
    {
      path: ".dray/cloud.json",
      content: JSON.stringify({
        url: callback(origin),
        secret: machineSecret(cloud, row.id),
        ...(github && { github: { grant: github.grant, author: github.author } }),
      }),
    },
  );
  return { files, tag: github?.nonce };
}

const unavailable = (size: Size) =>
  refused(409, "size_unavailable", `${machineById(size)?.name ?? size} machines aren't available on Dray Cloud yet.`);

/// A size the provider can't make here is the reader's to change, not a failure.
async function checkOffered(cloud: Cloud, size: Size) {
  const offered = (await cloud.provider.sizes?.()) ?? null;
  const spec = specOf(size);
  if (offered && !offered.some((o) => o.vcpus === spec.vcpus && o.memMiB === spec.memMiB)) throw unavailable(size);
}

function sizeRefused(size: Size) {
  return (e: unknown): never => {
    if (e instanceof ProviderError && e.code === "spec_not_allowed") throw unavailable(size);
    throw e;
  };
}

/// A new machine for one task: `{repo, org?, size?, task?}`. Billed to the
/// repo's org from the moment it is asked for, and refused where that org has
/// nothing left or as many machines awake as it may. The row comes first and
/// goes last: it is the only record of a provider machine.
export async function startMachine(cloud: Cloud, userId: string, origin: string, body: unknown) {
  const b = (body ?? {}) as Record<string, unknown>;
  if (!isSlug(b.repo)) throw refused(400, "invalid_repo", "That isn't a GitHub repo.");
  if (b.size !== undefined && b.size !== null && !isSize(b.size)) throw refused(400, "invalid_size", "That isn't a machine size.");
  const size: Size = isSize(b.size) ? b.size : DEFAULT_MACHINE.id;
  const task = typeof b.task === "string" ? b.task.slice(0, 200) : null;
  const orgId = await orgFor(userId, b.repo, b.org);
  await checkOffered(cloud, size);
  const id = crypto.randomUUID();
  await pool.query(
    `insert into cloud_machine (id, "organizationId", "userId", slug, size, state, "createdAt", "updatedAt")
     values ($1, $2, $3, $4, $5, 'awake', now(), now())`,
    [id, orgId, userId, b.repo, size],
  );
  let run: string | null = null;
  let made: Awaited<ReturnType<typeof cloud.provider.create>> | null = null;
  try {
    run = await admit(orgId, { machineId: id, userId, size, task });
    const { files, tag } = await filesFor(cloud, { id, slug: b.repo }, userId, origin, []);
    made = await cloud.provider.create(files, tag, { image: await baseImage(orgId, b.repo), spec: specOf(size) }).catch(sizeRefused(size));
    await pool.query(`update cloud_machine set "providerId" = $2, "updatedAt" = now() where id = $1`, [id, made.id]);
    return { machine: { id, state: made.state, url: made.url, token: serveToken(cloud, id) } };
  } catch (e) {
    if (made) {
      const m = made;
      await cloud.provider.delete(m).catch((err) => console.error(`cloud ${id}: could not delete ${m.id} after a failed start`, err));
    }
    if (run) await cancelRun(run);
    await pool.query(`delete from cloud_machine where id = $1`, [id]);
    throw e;
  }
}

/// A machine `userId` may act on: one they started, or any in an org they own
/// or administer, so a removed member's machines can still be stopped.
async function ownRow(userId: string, id: string, deleted = false): Promise<Row | null> {
  const { rows } = await pool.query<Row>(
    `select ${ROW.split(", ").map((c) => `c.${c}`).join(", ")} from cloud_machine c
      where c.id = $1 and ($3 or c.state <> 'deleted') and (c."userId" = $2 or exists (
        select 1 from member m where m."organizationId" = c."organizationId" and m."userId" = $2 and m.role in ('owner', 'admin')))`,
    [id, userId, deleted],
  );
  return rows[0] ?? null;
}

/// Wakes a task's machine for its next message: resumes a paused one, or
/// restores an archived task onto a new machine. A wake is a new run, so it
/// passes the same checks a start does.
export async function resumeMachine(cloud: Cloud, userId: string, id: string, origin: string) {
  const row = await ownRow(userId, id);
  if (!row) throw gone();
  const view = (m: { state: string; url: string | null }) => ({ machine: { id, state: m.state, url: m.url, token: serveToken(cloud, id) } });
  let m = row.providerId ? await cloud.provider.get(row.providerId) : null;
  if (row.state === "awake" && m && (m.state === "running" || m.state === "starting")) return view(m);
  if (!m && !row.archived?.length) {
    await pool.query(`update cloud_machine set state = 'deleted', "providerId" = null, "updatedAt" = now() where id = $1`, [id]);
    await closeRun(id, true);
    throw gone();
  }
  const run = await admit(row.organizationId, { machineId: id, userId: row.userId ?? userId, size: isSize(row.size) ? row.size : DEFAULT_MACHINE.id, task: null });
  try {
    if (m) {
      if (m.state !== "running" && m.state !== "starting") m = await cloud.provider.resume(m);
    } else {
      const { files, tag } = await filesFor(cloud, row, row.userId ?? userId, origin, row.archived ?? []);
      const size = isSize(row.size) ? row.size : DEFAULT_MACHINE.id;
      m = await cloud.provider
        .create(files, tag, { image: await baseImage(row.organizationId, row.slug), spec: specOf(size) })
        .catch(sizeRefused(size));
    }
    // The archive stays in R2 until the next pause writes over it.
    await pool.query(`update cloud_machine set state = 'awake', "providerId" = $2, "idleSince" = null, "updatedAt" = now() where id = $1`, [
      id,
      m.id,
    ]);
    return view(m);
  } catch (e) {
    await cancelRun(run);
    throw e;
  }
}

/// Deletes a settled task's machine and its archives for good. The row stays,
/// marked deleted, as its runs' record. One already gone answers the same, so
/// the app can ask again after a failure.
export async function deleteMachine(cloud: Cloud, userId: string, id: string) {
  const row = await ownRow(userId, id, true);
  if (!row || row.state === "deleted") return {};
  const m = row.providerId ? await cloud.provider.get(row.providerId) : null;
  if (m) await cloud.provider.delete(m);
  await pool.query(`update cloud_machine set state = 'deleted', "providerId" = null, archived = null, "updatedAt" = now() where id = $1`, [id]);
  await closeRun(id);
  if (cloud.r2) for (const s of row.archived ?? []) await remove(cloud.r2, archiveKey(id, s)).catch(() => {});
  return {};
}

export { deleteAfter, PLAN };
