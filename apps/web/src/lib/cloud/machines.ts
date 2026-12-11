import { pool } from "../db.ts";
import {
  BOT_DISK_GB,
  type Cloud,
  deleteAfter,
  grantKey,
  machineSecret,
  PLAN,
  ROW,
  type Row,
  same,
  serveToken,
  snapshotOf,
  sweep,
  WAKE_LEAD,
} from "./cloud.ts";
import { appConfigured } from "./github-app.ts";
import { bind, isSlug } from "./github.ts";
import { admit, cancelRun, closeRun, isSize, paidPlan, planOf, type Size, specOf } from "./meter.ts";
import { DEFAULT_MACHINE, machineById } from "../plans.ts";
import { type File, ProviderError } from "./provider.ts";
import { archiveKey, presign, remove } from "./r2.ts";

/// Dray Cloud as a signed-in user drives it: their machines, a new one for a
/// task or a bot, waking one, deleting a settled task's. Every call acts for
/// one user and the org their repo belongs to, or a bot's org.

/// The one size of the machine a user's bots share.
export const BOT_SIZE: Size = "2cpu-4gb";

const refused = (status: number, code: string, message: string) => new ProviderError(status, code, message);
const gone = () => refused(404, "not_found", "Dray Cloud no longer has that machine.");

/// How the app reads a machine. Anything not awake reads as stopped, whether
/// paused or archived: the app wakes both the same way and draws neither.
/// `name` is a bot machine's bot, which the app names its server after.
export type MachineView = { id: string; kind: Row["kind"]; name: string | null; state: string; url: string | null; token: string };

/// A sweep per user at most this often, riding the app's 30s listing; the
/// cron sweeps everyone.
const SWEEP_GAP = 60_000;
const swept = new Map<string, number>();

export async function listMachines(cloud: Cloud, userId: string): Promise<{ machines: MachineView[] }> {
  if (Date.now() - (swept.get(userId) ?? 0) > SWEEP_GAP) {
    swept.set(userId, Date.now());
    await sweep(cloud, userId).catch((e) => console.error(`cloud sweep for ${userId}:`, e));
  }
  const { rows } = await pool.query<Row>(
    `select ${ROW} from cloud_machine where "userId" = $1 and state <> 'deleted' order by "createdAt"`,
    [userId],
  );
  const listed = rows.some((r) => r.providerId) ? new Map((await cloud.provider.list()).map((m) => [m.id, m])) : new Map();
  return {
    machines: rows.map((r) => {
      const m = r.providerId ? listed.get(r.providerId) : undefined;
      const state = r.state === "awake" ? (m?.state ?? "starting") : "stopped";
      // One machine holds all a user's bots, so it is named for none of them.
      const name = r.kind === "bot" ? "Cloud" : null;
      return { id: r.id, kind: r.kind, name, state, url: m?.url ?? null, token: serveToken(cloud, r.id) };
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

/// The org a user's Cloud for bots bills: the oldest one they own. Every
/// account starts owning one, so this is their own unless they deleted it.
export async function botOrg(userId: string): Promise<{ id: string; slug: string; name: string } | null> {
  const { rows } = await pool.query<{ id: string; slug: string; name: string }>(
    `select o.id, o.slug, o.name from member m join organization o on o.id = m."organizationId"
      where m."userId" = $1 and m.role = 'owner' order by o."createdAt", o.id limit 1`,
    [userId],
  );
  return rows[0] ?? null;
}

/// The one bot machine a user's bots share, deleted ones aside.
export async function botMachineOf(userId: string): Promise<Row | null> {
  const { rows } = await pool.query<Row>(
    `select ${ROW} from cloud_machine where "userId" = $1 and kind = 'bot' and state <> 'deleted' order by "createdAt" limit 1`,
    [userId],
  );
  return rows[0] ?? null;
}

/// Runs `work` holding the user's bot-machine lock, so two New bots at once
/// make one machine. A session lock on its own connection: the work makes a
/// provider machine, which outlasts any one query.
async function botLocked<T>(userId: string, work: () => Promise<T>): Promise<T> {
  const client = await pool.connect();
  const key = `cloud-bot:${userId}`;
  try {
    await client.query("select pg_advisory_lock(hashtext($1))", [key]);
    return await work();
  } finally {
    await client.query("select pg_advisory_unlock(hashtext($1))", [key]).catch(() => {});
    client.release();
  }
}

/// Whom a bot machine's commits name: the user, by GitHub's noreply address,
/// where they have GitHub linked. Its tokens are asked per repo, so none is
/// bound at create.
async function botAuthor(userId: string) {
  const { rows } = await pool.query<{ accountId: string; githubLogin: string | null }>(
    `select a."accountId", u."githubLogin" from "account" a join "user" u on u.id = a."userId"
      where a."userId" = $1 and a."providerId" = 'github' order by a."createdAt" limit 1`,
    [userId],
  );
  const r = rows[0];
  return r?.githubLogin ? { name: r.githubLogin, email: `${r.accountId}+${r.githubLogin}@users.noreply.github.com` } : null;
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
async function filesFor(
  cloud: Cloud,
  row: { id: string; slug: string; kind: Row["kind"] },
  actor: string,
  origin: string,
  restore: string[],
) {
  const task = row.kind === "task";
  const github = task && appConfigured() ? await bind(actor, row.slug, grantKey(cloud)) : undefined;
  const author = !task && appConfigured() ? await botAuthor(actor) : null;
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
        kind: row.kind,
        // What a phone wakes it by (`resumeByToken`): the row outlives the provider's machine.
        machine: row.id,
        ...(github && { github: { grant: github.grant, author: github.author } }),
        // A bot's machine asks a token per repo, so carries no grant.
        ...(author && { github: { author } }),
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

/// A new machine: `{repo, org?, size?, task?}` for one task, billed to the
/// repo's org, or `{kind: "bot"}` for the one machine a user's bots share
/// ([`botMachine`]). Refused where the org has nothing left or its max
/// concurrent cloud tasks reached. The row comes first and goes last: it is
/// the only record of a provider machine.
export async function startMachine(cloud: Cloud, userId: string, origin: string, body: unknown) {
  const b = (body ?? {}) as Record<string, unknown>;
  if (b.kind === "bot") return botMachine(cloud, userId, origin);
  if (!isSlug(b.repo)) throw refused(400, "invalid_repo", "That isn't a GitHub repo.");
  if (b.size !== undefined && b.size !== null && !isSize(b.size)) throw refused(400, "invalid_size", "That isn't a machine size.");
  const size: Size = isSize(b.size) ? b.size : DEFAULT_MACHINE.id;
  const task = typeof b.task === "string" ? b.task.slice(0, 200) : null;
  const slug = b.repo;
  const orgId = await orgFor(userId, slug, b.org);
  return makeMachine(cloud, userId, origin, { orgId, kind: "task", slug, size, task });
}

/// The machine a user's bots share, 2 vCPU · 4 GB on a 20 GB disk, billed to
/// the oldest org they own, which must be on a plan: Cloud for bots is
/// bought, never run on credit alone. Made the first time; after that woken
/// where paused and answered as it is.
export async function botMachine(cloud: Cloud, userId: string, origin: string) {
  return botLocked(userId, async () => {
    const held = await botMachineOf(userId);
    if (held) return resumeRow(cloud, held, userId, origin);
    const org = await botOrg(userId);
    if (!org) throw refused(403, "no_org", "You own no organization to bill Cloud to.");
    if (!paidPlan(await planOf(pool, org.id))) throw refused(402, "no_plan", "Subscribe to Cloud for bots first.");
    return makeMachine(cloud, userId, origin, { orgId: org.id, kind: "bot", slug: "", size: BOT_SIZE, task: null });
  });
}

async function makeMachine(
  cloud: Cloud,
  userId: string,
  origin: string,
  { orgId, kind, slug, size, task }: { orgId: string; kind: Row["kind"]; slug: string; size: Size; task: string | null },
) {
  await checkOffered(cloud, size);
  const id = crypto.randomUUID();
  await pool.query(
    `insert into cloud_machine (id, "organizationId", "userId", kind, slug, size, state, "createdAt", "updatedAt")
     values ($1, $2, $3, $4, $5, $6, 'awake', now(), now())`,
    [id, orgId, userId, kind, slug, size],
  );
  let run: Awaited<ReturnType<typeof admit>> | null = null;
  let made: Awaited<ReturnType<typeof cloud.provider.create>> | null = null;
  try {
    run = await admit(orgId, { machineId: id, userId, size, task });
    const { files, tag } = await filesFor(cloud, { id, slug, kind }, userId, origin, []);
    const image = kind === "task" ? await baseImage(orgId, slug) : undefined;
    const diskGiB = kind === "bot" ? BOT_DISK_GB : undefined;
    made = await cloud.provider.create(files, tag, { image, spec: specOf(size), diskGiB }).catch(sizeRefused(size));
    await pool.query(`update cloud_machine set "providerId" = $2, "updatedAt" = now() where id = $1`, [id, made.id]);
    return { machine: { id, state: made.state, url: made.url, token: serveToken(cloud, id) } };
  } catch (e) {
    if (made) {
      const m = made;
      await cloud.provider.delete(m).catch((err) => console.error(`cloud ${id}: could not delete ${m.id} after a failed start`, err));
    }
    if (run?.opened) await cancelRun(run.id);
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

/// Wakes a machine for its next message: resumes a paused one, or makes an
/// archived task's again, from its snapshot (or, from before snapshots, its
/// R2 archive). A wake is a new run, so it passes the same checks a start
/// does. A snapshot still saving when the machine wakes is dropped: the
/// machine itself carries on.
export async function resumeMachine(cloud: Cloud, userId: string, id: string, origin: string) {
  const row = await ownRow(userId, id);
  if (!row) throw gone();
  return resumeRow(cloud, row, userId, origin);
}

/// [`resumeMachine`] for a row already read; `userId` is who woke it, billed
/// where its starter has left.
async function resumeRow(cloud: Cloud, row: Row, userId: string, origin: string) {
  const id = row.id;
  const view = (m: { state: string; url: string | null }) => ({ machine: { id, state: m.state, url: m.url, token: serveToken(cloud, id) } });
  let m = row.providerId ? await cloud.provider.get(row.providerId) : null;
  if (row.state === "awake" && m && (m.state === "running" || m.state === "starting")) return view(m);
  const kept = snapshotOf(row.archived);
  const legacy = Array.isArray(row.archived) ? row.archived : [];
  if (!m && !kept?.ready && !legacy.length) {
    await pool.query(`update cloud_machine set state = 'deleted', "providerId" = null, "updatedAt" = now() where id = $1`, [id]);
    await closeRun(id, true);
    throw gone();
  }
  const run = await admit(row.organizationId, { machineId: id, userId: row.userId ?? userId, size: isSize(row.size) ? row.size : DEFAULT_MACHINE.id, task: null });
  try {
    let keep = row.archived;
    if (m) {
      if (m.state !== "running" && m.state !== "starting") m = await cloud.provider.resume(m);
      if (kept && cloud.provider.deleteSnapshot) {
        await cloud.provider.deleteSnapshot(kept.snapshot).catch((e) => console.error(`cloud ${id}: snapshot not dropped:`, e));
        keep = null;
      }
    } else {
      // From its snapshot, the disk is the task's as it was; the snapshot goes
      // once the new machine beats. Else its R2 archive is restored onto the
      // image, as before snapshots.
      const { files, tag } = await filesFor(cloud, row, row.userId ?? userId, origin, kept ? [] : legacy);
      const size = isSize(row.size) ? row.size : DEFAULT_MACHINE.id;
      const image = kept ? kept.snapshot : await baseImage(row.organizationId, row.slug);
      m = await cloud.provider.create(files, tag, { image, spec: specOf(size) }).catch(sizeRefused(size));
    }
    await pool.query(
      `update cloud_machine set state = 'awake', "providerId" = $2, archived = $3, "idleSince" = null, "wakeAt" = null, "updatedAt" = now() where id = $1`,
      [id, m.id, keep === null ? null : JSON.stringify(keep)],
    );
    return view(m);
  } catch (e) {
    if (run.opened) await cancelRun(run.id);
    throw e;
  }
}

/// Wakes a machine for a client holding only its serve token: a phone paired
/// to it, which has no Dray sign-in to ask with, sending a message while it
/// sleeps. The token already runs anything on the machine, so waking it gives
/// nothing more; the wake is billed to whoever made it, as a routine's is.
/// The machine's welcome names it by `machine`, this row's id, which an archive
/// and its restore keep; a `cloud.json` from before that names only `sandbox`,
/// the provider's id, which an archive clears.
export async function resumeByToken(cloud: Cloud, token: string, by: { machine?: unknown; sandbox?: unknown }, origin: string) {
  if (!token) throw gone();
  const { rows } =
    typeof by.machine === "string"
      ? await pool.query<Row>(`select ${ROW} from cloud_machine where id = $1 and state <> 'deleted'`, [by.machine])
      : typeof by.sandbox === "string"
        ? await pool.query<Row>(`select ${ROW} from cloud_machine where "providerId" = $1 and state <> 'deleted'`, [by.sandbox])
        : { rows: [] };
  const row = rows[0];
  if (!row || !same(token, serveToken(cloud, row.id)) || !row.userId) throw gone();
  const { machine } = await resumeRow(cloud, row, row.userId, origin);
  return { state: machine.state };
}

/// Wakes every paused bot whose next routine is under [`WAKE_LEAD`] away, so
/// it runs on time; run each minute by Vercel's cron. A wake the org can't
/// pay for, or no longer allows, is given up until the bot's next heartbeat
/// names a routine again; anything else is tried at the next minute.
export async function wakeDue(cloud: Cloud, origin: string) {
  const { rows } = await pool.query<Row>(
    `select ${ROW} from cloud_machine
      where kind = 'bot' and state = 'paused' and "wakeAt" <= now() + make_interval(secs => $1)`,
    [WAKE_LEAD],
  );
  const giveUp = (id: string) => pool.query(`update cloud_machine set "wakeAt" = null where id = $1 and state = 'paused'`, [id]);
  for (const row of rows) {
    // Its maker left the org: the next message wakes it, as whoever sends it.
    if (!row.userId) {
      await giveUp(row.id);
      continue;
    }
    try {
      await resumeRow(cloud, row, row.userId, origin);
    } catch (e) {
      console.error(`cloud ${row.id}: not woken for its routine:`, e);
      if (e instanceof ProviderError && [402, 403, 404].includes(e.status)) await giveUp(row.id);
    }
  }
}

/// Deletes a settled task's machine, its snapshot and any R2 archive for good.
/// The row stays, marked deleted, as its runs' record. One already gone
/// answers the same, so the app can ask again after a failure.
export async function deleteMachine(cloud: Cloud, userId: string, id: string) {
  const row = await ownRow(userId, id, true);
  if (!row || row.state === "deleted") return {};
  const m = row.providerId ? await cloud.provider.get(row.providerId) : null;
  if (m) await cloud.provider.delete(m);
  await pool.query(`update cloud_machine set state = 'deleted', "providerId" = null, archived = null, "updatedAt" = now() where id = $1`, [id]);
  await closeRun(id);
  const kept = snapshotOf(row.archived);
  if (kept && cloud.provider.deleteSnapshot) await cloud.provider.deleteSnapshot(kept.snapshot).catch(() => {});
  if (cloud.r2 && Array.isArray(row.archived)) for (const s of row.archived) await remove(cloud.r2, archiveKey(id, s)).catch(() => {});
  return {};
}

export { deleteAfter, PLAN };
