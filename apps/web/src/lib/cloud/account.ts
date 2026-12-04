import { rollFree, withOrg } from "../billing/ledger.ts";
import { DEFAULT_MACHINE, MACHINES, planById } from "../plans.ts";
import { pool } from "../db.ts";
import { claudeLogin } from "./agent-login.ts";
import { advanceBuild, type App, buildPlan, drop, type Step } from "./base-build.ts";
import { appConfigured, installationView } from "./github-app.ts";
import { isSlug } from "./github.ts";
import { admit, cancelRun, closeBuildRun, days, periodOf, runsIn, sizesFor } from "./meter.ts";
import { type Provider, ProviderError, type Spec } from "./provider.ts";
import { open, seal } from "./vault.ts";

/// Dray Cloud as a signed-in user's orgs see it (#1810): each org's plan,
/// credits, usage, GitHub owners and Cloud projects, and each project's base
/// setup and builds. Settings › Cloud reads and writes it through
/// `/api/app/cloud`. Plain Node, so tests load it without Next.

export type Status = "not_set_up" | "building" | "ready" | "out_of_date" | "failed";
export type { App, Step };

const DEFAULT_CENTS_PER_HOUR = (MACHINES.find((m) => m.isDefault) ?? MACHINES[0]).perHour * 100;

/// Where `pg` hands back `bigint` as text and `count`/`sum` as text too.
const num = (v: unknown) => (v === null || v === undefined ? 0 : Number(v));

const refused = (status: number, code: string, message: string) => new ProviderError(status, code, message);
const notFound = () => refused(404, "not_found", "No such organization.");

/// The orgs `userId` is a member of, oldest membership first.
async function orgsOf(userId: string) {
  const { rows } = await pool.query<{ id: string; name: string; slug: string; role: string }>(
    `select o.id, o.name, o.slug, m.role from member m join organization o on o."id" = m."organizationId"
      where m."userId" = $1 order by m."createdAt"`,
    [userId],
  );
  return rows;
}

/// Throws unless `userId` belongs to `orgId`.
async function member(userId: string, orgId: string) {
  const { rowCount } = await pool.query(`select 1 from member where "userId" = $1 and "organizationId" = $2`, [userId, orgId]);
  if (!rowCount) throw notFound();
}

/// Throws unless the repo's owner is one of `orgId`'s GitHub accounts: what
/// makes a repo the org's to set up and build, as it is to run tasks in.
async function orgRepo(orgId: string, slug: string) {
  const owner = slug.split("/")[0];
  const { rowCount } = await pool.query(`select 1 from org_github_account where "organizationId" = $1 and lower(login) = $2`, [orgId, owner]);
  if (!rowCount) throw refused(403, "not_org_repo", `${owner} isn't one of this organization's GitHub accounts on Dray.`);
}

function readSlug(slug: string): string {
  if (!isSlug(slug)) throw refused(400, "invalid_repo", "That isn't a GitHub repo.");
  return slug.toLowerCase();
}

/// Bound into every seal, so env sealed for one org's repo opens nowhere else.
const bound = (orgId: string, slug: string) => `cloud-env:${orgId}:${slug}`;

type ProjectRow = {
  id: string;
  slug: string;
  branch: string;
  status: Status;
  runtime: string;
  install: string;
  workspace: string | null;
  apps: App[];
  env: string | null;
  envNames: string[];
  builtAt: Date | null;
};

type BuildRow = { id: string; status: string; steps: Step[]; log: string[]; startedAt: Date; endedAt: Date | null };

const PROJECT = `id, slug, branch, status, runtime, install, workspace, apps, env, "envNames", "builtAt"`;
const BUILD = `id, status, steps, log, "startedAt", "endedAt"`;

async function latestBuild(projectId: string): Promise<BuildRow | null> {
  const { rows } = await pool.query<BuildRow>(
    `select ${BUILD} from cloud_base_build where "projectId" = $1 order by "startedAt" desc limit 1`,
    [projectId],
  );
  return rows[0] ?? null;
}

/// What the list row says of a build: the step it is on, or the one that failed.
function buildSummary(build: BuildRow | null, status: Status) {
  if (!build || (status !== "building" && status !== "failed")) return null;
  const at = build.steps.find((s) => s.state === (status === "failed" ? "failed" : "running"));
  return { step: at?.name ?? null, detail: status === "failed" ? (at?.detail ?? null) : null, startedAt: build.startedAt.toISOString() };
}

/// Everything Settings › Cloud's first page draws, for every org of the user.
/// `provider` moves builds in flight along; `offered` is what it can make,
/// null for any size.
export async function cloudAccount(userId: string, origin: string, provider?: Provider | null, offered: Spec[] | null = null) {
  const orgs = await orgsOf(userId);
  const ids = orgs.map((o) => o.id);
  // A Free month that has ended moves on before its usage is read by it.
  for (const id of ids) await withOrg(id, (db) => rollFree(db, id));
  const building = await pool.query<{ id: string }>(`select id from cloud_project where "organizationId" = any($1) and status = 'building'`, [ids]);
  await advanceBuilding(provider, building.rows.map((r) => r.id));
  const [plans, credits, github, projects, user] = await Promise.all([
    pool.query(`select * from cloud_plan where "organizationId" = any($1)`, [ids]),
    pool.query(`select "organizationId", sum("amountCents") as cents from cloud_credit where "organizationId" = any($1) group by 1`, [ids]),
    pool.query(
      `select o."organizationId", o.login, i."installationId" from org_github_account o
         left join github_installation i on i."githubAccountId" = o."githubAccountId"
        where o."organizationId" = any($1) order by o."createdAt"`,
      [ids],
    ),
    pool.query(`select "organizationId", ${PROJECT} from cloud_project where "organizationId" = any($1) order by "createdAt"`, [ids]),
    pool.query<{ githubLogin: string | null }>(`select "githubLogin" from "user" where id = $1`, [userId]),
  ]);

  const out = [];
  for (const org of orgs) {
    const plan = plans.rows.find((p) => p.organizationId === org.id);
    // Per UTC day this period, off `machine_run`, the one record of usage.
    const period = periodOf(plan ?? null);
    const usage = days(await runsIn(pool, org.id, period.from, period.to), period.from.getTime(), period.to.getTime(), Date.now());
    const owners = github.rows.filter((g) => g.organizationId === org.id);
    const integration = [];
    for (const owner of owners) {
      const installation = owner.installationId === null ? null : num(owner.installationId);
      // GitHub out of reach costs the repo list, never the page.
      const view = installation && appConfigured() ? await installationView(installation).catch(() => null) : null;
      integration.push({ login: owner.login, installed: installation !== null, repos: view?.repos ?? [], url: view?.url ?? null });
    }
    const mine = projects.rows.filter((p) => p.organizationId === org.id) as (ProjectRow & { organizationId: string })[];
    const rows = [];
    for (const p of mine) {
      const build = p.status === "building" || p.status === "failed" ? await latestBuild(p.id) : null;
      rows.push({
        slug: p.slug,
        branch: p.branch,
        status: p.status,
        apps: p.apps.filter((a) => a.enabled).length,
        builtAt: p.builtAt?.toISOString() ?? null,
        build: buildSummary(build, p.status),
      });
    }
    const known = plan ? planById(String(plan.plan).toLowerCase()) : undefined;
    const page = `${origin}/app/${org.slug}/settings`;
    out.push({
      id: org.id,
      name: org.name,
      slug: org.slug,
      github: owners.map((o) => o.login),
      plan: plan
        ? {
            // `lib/plans.ts` wins over the row, so a price change is one edit there.
            name: known?.name ?? plan.plan,
            priceCents: known ? known.price * 100 : num(plan.priceCents),
            includedCents: known ? known.cloud * 100 : num(plan.includedCents),
            tasksAwake: known?.tasksAwake ?? null,
            // Rates are per machine size; the app reckons hours by the default one.
            centsPerHour: DEFAULT_CENTS_PER_HOUR,
            periodStart: plan.periodStart.toISOString(),
            periodEnd: plan.periodEnd.toISOString(),
            status: plan.status,
          }
        : null,
      creditsCents: num(credits.rows.find((c) => c.organizationId === org.id)?.cents),
      // Every size, each allowed where both the plan and the provider take it.
      sizes: sizesFor(plan ?? null, offered),
      usage: usage.map((u) => ({ day: u.day, seconds: num(u.seconds), cents: num(u.cents) })),
      projects: rows,
      integration,
      links: { manage: page, credits: page },
    });
  }
  return {
    orgs: out,
    accounts: { github: user.rows[0]?.githubLogin ?? null, claude: await claudeLogin(userId), manage: `${origin}/app/account` },
  };
}

async function projectRow(orgId: string, slug: string): Promise<ProjectRow | null> {
  const { rows } = await pool.query<ProjectRow>(`select ${PROJECT} from cloud_project where "organizationId" = $1 and slug = $2`, [orgId, slug]);
  return rows[0] ?? null;
}

function view(slug: string, p: ProjectRow | null, build: BuildRow | null) {
  return {
    slug,
    branch: p?.branch ?? "",
    status: p?.status ?? "not_set_up",
    runtime: p?.runtime ?? "",
    install: p?.install ?? "",
    workspace: p?.workspace ?? null,
    apps: p?.apps ?? [],
    env: p?.envNames ?? [],
    build: build && {
      id: build.id,
      status: build.status,
      steps: build.steps,
      log: build.log,
      startedAt: build.startedAt.toISOString(),
      endedAt: build.endedAt?.toISOString() ?? null,
    },
  };
}

/// A project's setup and its newest build. A repo with no row yet answers
/// as not set up, so the page can open on it.
export async function project(userId: string, orgId: string, rawSlug: string, provider?: Provider | null) {
  await member(userId, orgId);
  const slug = readSlug(rawSlug);
  let p = await projectRow(orgId, slug);
  if (p?.status === "building" && provider) {
    await advanceBuilding(provider, [p.id]);
    p = await projectRow(orgId, slug);
  }
  return view(slug, p, p ? await latestBuild(p.id) : null);
}

/// The env values, opened. Only for a member, and only on asking.
export async function revealEnv(userId: string, orgId: string, rawSlug: string): Promise<{ env: Record<string, string> }> {
  await member(userId, orgId);
  const slug = readSlug(rawSlug);
  const p = await projectRow(orgId, slug);
  const env: Record<string, string> = p?.env ? JSON.parse(open(p.env, bound(orgId, slug))) : {};
  // Logged before any value leaves: a reveal the log can't hold doesn't happen.
  if (p && Object.keys(env).length) await audit(pool, { userId, orgId, projectId: p.id, slug, action: "reveal", names: Object.keys(env) });
  return { env };
}

type Db = { query: typeof pool.query };

/// One line of `cloud_env_audit`: names only, never a value.
async function audit(
  db: Db,
  a: { userId: string; orgId: string; projectId: string | null; slug: string; action: "reveal" | "set" | "remove"; names: string[] },
) {
  if (!a.names.length) return;
  await db.query(
    `insert into cloud_env_audit (id, "organizationId", "projectId", slug, "userId", actor, action, names, "createdAt")
     select $1, $2, $3, $4, $5, coalesce(u.email, $5), $6, $7, now() from (select 1) one left join "user" u on u.id = $5`,
    [crypto.randomUUID(), a.orgId, a.projectId, a.slug, a.userId, a.action, JSON.stringify([...a.names].sort())],
  );
}

/// JSON with every object's keys sorted, since Postgres hands `jsonb` back in
/// its own key order.
const canonical = (v: unknown): string =>
  JSON.stringify(v, (_k, x) =>
    x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => a.localeCompare(b))) : x,
  );

const NAME = /^[A-Za-z_][A-Za-z0-9_]{0,127}$/;
const text = (v: unknown, max = 2000) => (typeof v === "string" ? v.trim().slice(0, max) : "");

function readApps(v: unknown): App[] {
  if (!Array.isArray(v)) throw refused(400, "invalid_apps", "Apps must be a list.");
  return v.slice(0, 100).map((a) => ({
    name: text(a?.name, 200),
    path: text(a?.path, 500) || ".",
    enabled: a?.enabled !== false,
    build: text(a?.build),
    test: text(a?.test),
  }));
}

/// Saves a project's setup. Env comes as `[{name, value}]`, where a null
/// value keeps what was saved under that name and a name left out is
/// dropped. A build in flight keeps its status.
export async function saveProject(userId: string, orgId: string, rawSlug: string, body: unknown) {
  await member(userId, orgId);
  const slug = readSlug(rawSlug);
  await orgRepo(orgId, slug);
  const b = (body ?? {}) as Record<string, unknown>;
  const edits = Array.isArray(b.env) ? b.env : [];
  const p = await projectRow(orgId, slug);
  const before: Record<string, string> = p?.env ? JSON.parse(open(p.env, bound(orgId, slug))) : {};
  const env: Record<string, string> = {};
  for (const e of edits.slice(0, 200)) {
    const name = text(e?.name, 128);
    if (!NAME.test(name)) throw refused(400, "invalid_env", `${name || "A blank name"} isn't a variable name.`);
    if (e.value === null || e.value === undefined) {
      if (name in before) env[name] = before[name];
    } else if (typeof e.value === "string") {
      env[name] = e.value;
    }
  }
  const names = Object.keys(env);
  const sealed = names.length ? seal(JSON.stringify(env), bound(orgId, slug)) : null;
  const setup = {
    branch: text(b.branch, 200) || "main",
    runtime: text(b.runtime, 200),
    install: text(b.install),
    workspace: text(b.workspace, 200) || null,
    apps: readApps(b.apps ?? []),
  };
  // Only a real change moves `updatedAt`, since a base built before it is
  // what that compares against; env by value, its seal differing every time.
  const changed =
    !p ||
    canonical([p.branch, p.runtime, p.install, p.workspace, p.apps, before]) !==
      canonical([setup.branch, setup.runtime, setup.install, setup.workspace, setup.apps, env]);
  // A name given a value was set; a saved name left out was removed.
  const set = edits.filter((e) => typeof e?.value === "string").map((e) => text(e.name, 128));
  const removed = Object.keys(before).filter((name) => !(name in env));
  const client = await pool.connect();
  try {
    await client.query("begin");
    const { rows } = await client.query<{ id: string }>(
      `insert into cloud_project (id, "organizationId", slug, branch, status, runtime, install, workspace, apps, env, "envNames", "createdBy", "createdAt", "updatedAt")
       values ($1, $2, $3, $4, 'not_set_up', $5, $6, $7, $8, $9, $10, $11, now(), now())
       on conflict ("organizationId", slug) do update set
         branch = excluded.branch, runtime = excluded.runtime, install = excluded.install, workspace = excluded.workspace,
         apps = excluded.apps, env = excluded.env, "envNames" = excluded."envNames",
         "updatedAt" = case when $12 then now() else cloud_project."updatedAt" end,
         status = case when $12 and cloud_project.status = 'ready' then 'out_of_date' else cloud_project.status end
       returning id`,
      [
        crypto.randomUUID(), orgId, slug, setup.branch, setup.runtime, setup.install, setup.workspace,
        JSON.stringify(setup.apps), sealed, JSON.stringify(names), userId, changed,
      ],
    );
    const projectId = rows[0].id;
    await audit(client, { userId, orgId, projectId, slug, action: "set", names: [...new Set(set)] });
    await audit(client, { userId, orgId, projectId, slug, action: "remove", names: removed });
    await client.query("commit");
  } catch (e) {
    await client.query("rollback").catch(() => {});
    throw e;
  } finally {
    client.release();
  }
  return project(userId, orgId, slug);
}

/// The steps a build of `p` will take, all waiting: a machine, the clone,
/// the runtime, install, each app switched on with a build, the tests, and
/// the snapshot.
export function plannedSteps(slug: string, p: Pick<ProjectRow, "branch" | "runtime" | "install" | "apps">): Step[] {
  return buildPlan(slug, p).map((s) => s.step);
}

/// Records a build of the project's base and marks it building; the answer
/// names the build, which the caller moves on with `advanceBuild`.
export async function startBuild(userId: string, orgId: string, rawSlug: string, provider: Provider | null) {
  await member(userId, orgId);
  const slug = readSlug(rawSlug);
  await orgRepo(orgId, slug);
  if (!provider) throw refused(503, "no_provider", "Cloud has no machines to build on here.");
  const p = await projectRow(orgId, slug);
  if (!p) throw refused(409, "not_saved", "Save the setup first.");
  if (p.status === "building") return { project: await project(userId, orgId, slug), buildId: null };
  const buildId = crypto.randomUUID();
  // A build's machine costs what a task's does, so it passes the same door:
  // a plan or credit, something left to spend, and one of the org's
  // concurrent slots. It is the image's own size, billed as the default one.
  const run = await admit(orgId, { buildId, userId, size: DEFAULT_MACHINE.id, task: `Base build: ${slug}` });
  // One statement, so two Build presses at once make one build: the project
  // moves to building only where it was not, and the build row rides that.
  // `updatedAt` stays: it says when the setup last changed, which a finished
  // build compares with its own start.
  const { rowCount } = await pool
    .query(
      `with claimed as (update cloud_project set status = 'building' where id = $2 and status <> 'building' returning id)
       insert into cloud_base_build (id, "projectId", status, steps, log, "startedBy", "startedAt")
       select $1, id, 'building', $3, '[]', $4, now() from claimed`,
      [buildId, p.id, JSON.stringify(plannedSteps(slug, p)), userId],
    )
    .catch(async (e) => {
      await cancelRun(run.id);
      throw e;
    });
  if (!rowCount) {
    // Another press claimed the project first: its build has its own run.
    await cancelRun(run.id);
    return { project: await project(userId, orgId, slug), buildId: null };
  }
  await advanceBuild(provider, buildId);
  return { project: await project(userId, orgId, slug), buildId };
}

/// Moves every build in flight among `projectIds` on, so a read shows where
/// each one is. Throttled per build, since the pages poll.
const lastAdvanced = new Map<string, number>();
async function advanceBuilding(provider: Provider | null | undefined, projectIds: string[]) {
  if (!provider || projectIds.length === 0) return;
  const { rows } = await pool.query<{ id: string }>(
    `select id from cloud_base_build where "projectId" = any($1) and status = 'building'`,
    [projectIds],
  );
  await Promise.all(
    rows.map(async ({ id }) => {
      if (Date.now() - (lastAdvanced.get(id) ?? 0) < 1500) return;
      lastAdvanced.set(id, Date.now());
      // A provider out of reach costs this read's progress, never the page.
      await advanceBuild(provider, id).catch((e) => console.error(`base build ${id}`, e));
    }),
  );
}

/// Moves every build in flight on, whoever's: the sweep cron's, so a build
/// nobody is watching still times out, gives its machine back and stops
/// holding a run open against its org.
export async function advanceBuilds(provider: Provider | null) {
  if (!provider) return;
  const { rows } = await pool.query<{ id: string }>(`select id from cloud_base_build where status = 'building'`);
  for (const { id } of rows) await advanceBuild(provider, id).catch((e) => console.error(`base build ${id}`, e));
}

/// Cancels a build in flight and deletes its machine. The project goes back
/// to what it was before: its earlier base where there is one, ready or out
/// of date by whether the setup changed since, and not set up otherwise.
export async function cancelBuild(userId: string, orgId: string, rawSlug: string, provider: Provider | null) {
  await member(userId, orgId);
  const slug = readSlug(rawSlug);
  const p = await projectRow(orgId, slug);
  if (!p || p.status !== "building") return project(userId, orgId, slug);
  const { rows } = await pool.query<{ id: string; providerMachineId: string | null }>(
    `update cloud_base_build set status = 'canceled', "endedAt" = now() where "projectId" = $1 and status = 'building'
     returning id, "providerMachineId"`,
    [p.id],
  );
  for (const r of rows) await closeBuildRun(pool, r.id);
  await pool.query(
    `update cloud_project set status = case when "builtAt" is null then 'not_set_up' when "updatedAt" > "builtAt" then 'out_of_date' else 'ready' end
      where id = $1`,
    [p.id],
  );
  if (provider) for (const r of rows) await drop(provider, r.providerMachineId);
  return project(userId, orgId, slug);
}
