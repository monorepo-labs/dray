import { pool } from "../db.ts";
import { appConfigured, installationView } from "./github-app.ts";
import { isSlug } from "./github.ts";
import { ProviderError } from "./provider.ts";
import { planById } from "../plans.ts";
import { open, seal } from "./vault.ts";

/// Dray Cloud as a signed-in user's orgs see it (#1810): each org's plan,
/// credits, usage, GitHub owners and Cloud projects, and each project's base
/// setup and builds. Settings › Cloud reads and writes it through
/// `/api/app/cloud`. Plain Node, so tests load it without Next.

export type Status = "not_set_up" | "building" | "ready" | "failed";
export type App = { name: string; path: string; enabled: boolean; build: string; test: string };
export type Step = { name: string; detail: string | null; state: "done" | "running" | "failed" | "waiting"; ms: number | null };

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
export async function cloudAccount(userId: string, origin: string) {
  const orgs = await orgsOf(userId);
  const ids = orgs.map((o) => o.id);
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
    const usage = plan
      ? (
          await pool.query<{ day: string; seconds: number; cents: number }>(
            `select day, seconds, cents from cloud_usage_day where "organizationId" = $1 and day >= $2 and day < $3 order by day`,
            [org.id, plan.periodStart.toISOString().slice(0, 10), plan.periodEnd.toISOString().slice(0, 10)],
          )
        ).rows
      : [];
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
            centsPerHour: num(plan.centsPerHour),
            periodStart: plan.periodStart.toISOString(),
            periodEnd: plan.periodEnd.toISOString(),
            status: plan.status,
          }
        : null,
      creditsCents: num(credits.rows.find((c) => c.organizationId === org.id)?.cents),
      usage: usage.map((u) => ({ day: u.day, seconds: num(u.seconds), cents: num(u.cents) })),
      projects: rows,
      integration,
      links: { manage: page, credits: page },
    });
  }
  return {
    orgs: out,
    // The Claude login a Cloud machine uses has nowhere to live yet.
    accounts: { github: user.rows[0]?.githubLogin ?? null, claude: null, manage: `${origin}/app/account` },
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
export async function project(userId: string, orgId: string, rawSlug: string) {
  await member(userId, orgId);
  const slug = readSlug(rawSlug);
  const p = await projectRow(orgId, slug);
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
  const fields = [
    text(b.branch, 200) || "main",
    text(b.runtime, 200),
    text(b.install),
    text(b.workspace, 200) || null,
    JSON.stringify(readApps(b.apps ?? [])),
    sealed,
    JSON.stringify(names),
  ];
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
         apps = excluded.apps, env = excluded.env, "envNames" = excluded."envNames", "updatedAt" = now()
       returning id`,
      [crypto.randomUUID(), orgId, slug, ...fields, userId],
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

/// An app as a step names it: `@dray/web` reads as `web`.
const short = (name: string) => name.split("/").pop() || name;

/// The steps a build of `p` will take, all waiting: a machine, the clone,
/// install, each app switched on with a build, the tests, and the snapshot.
export function plannedSteps(slug: string, p: Pick<ProjectRow, "branch" | "install" | "apps">): Step[] {
  const on = p.apps.filter((a) => a.enabled);
  const tested = on.filter((a) => a.test).map((a) => short(a.name));
  return [
    { name: "Machine", detail: null, state: "waiting", ms: null },
    { name: "Clone", detail: `${slug} @ ${p.branch || "main"}`, state: "waiting", ms: null },
    ...(p.install ? [{ name: "Install", detail: p.install, state: "waiting" as const, ms: null }] : []),
    ...on.filter((a) => a.build).map((a) => ({ name: `Build ${short(a.name)}`, detail: a.build, state: "waiting" as const, ms: null })),
    ...(tested.length ? [{ name: "Test", detail: tested.join(" · "), state: "waiting" as const, ms: null }] : []),
    { name: "Snapshot", detail: null, state: "waiting", ms: null },
  ];
}

/// Records a build of the project's base and marks it building. Nothing runs
/// it yet: the runner is its own piece of work, and this is what it picks up.
export async function startBuild(userId: string, orgId: string, rawSlug: string) {
  await member(userId, orgId);
  const slug = readSlug(rawSlug);
  const p = await projectRow(orgId, slug);
  if (!p) throw refused(409, "not_saved", "Save the setup first.");
  if (p.status === "building") return project(userId, orgId, slug);
  await pool.query(
    `insert into cloud_base_build (id, "projectId", status, steps, log, "startedBy", "startedAt") values ($1, $2, 'building', $3, '[]', $4, now())`,
    [crypto.randomUUID(), p.id, JSON.stringify(plannedSteps(slug, p)), userId],
  );
  await pool.query(`update cloud_project set status = 'building', "updatedAt" = now() where id = $1`, [p.id]);
  return project(userId, orgId, slug);
}

/// Cancels a build in flight. The project goes back to what it was before:
/// ready where an earlier base was built, not set up otherwise.
export async function cancelBuild(userId: string, orgId: string, rawSlug: string) {
  await member(userId, orgId);
  const slug = readSlug(rawSlug);
  const p = await projectRow(orgId, slug);
  if (!p || p.status !== "building") return project(userId, orgId, slug);
  await pool.query(`update cloud_base_build set status = 'canceled', "endedAt" = now() where "projectId" = $1 and status = 'building'`, [p.id]);
  await pool.query(`update cloud_project set status = $2, "updatedAt" = now() where id = $1`, [p.id, p.builtAt ? "ready" : "not_set_up"]);
  return project(userId, orgId, slug);
}
