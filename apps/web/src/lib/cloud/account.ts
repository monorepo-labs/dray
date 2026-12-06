import { rollFree, withOrg } from "../billing/ledger.ts";
import { DEFAULT_MACHINE, MACHINES, planById } from "../plans.ts";
import { pool } from "../db.ts";
import { anthropicKey } from "./agent-login.ts";
import { advanceBuild, type App, buildPlan, drop, type Step } from "./base-build.ts";
import { appConfigured, installationView } from "./github-app.ts";
import { isSlug, pushAccess, RepoRefused } from "./github.ts";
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

/// What a member may do with a project. `manage`: read its values, setup and
/// builds, change them, and build. `names`: see that it is there and what
/// its variables are called.
export type Access = "manage" | "names";

const isAdmin = (role: string) => role.split(",").some((r) => r.trim() === "owner" || r.trim() === "admin");

const ACCESS_FRESH = 60_000;
const accessHeld = new Map<string, { access: Access; at: number }>();

/// Who a project's env and setup are open to (#1856): the org's owners and
/// admins, and whoever can push to the repo on GitHub today, the rule a
/// task's machine is held to. Being in the Dray org is not repo access. A
/// read leans on an answer up to a minute old, since the pages poll; `fresh`
/// asks GitHub again, for a reveal, a save or a build. Throws for no member.
async function accessTo(userId: string, orgId: string, slug: string, fresh = false): Promise<Access> {
  const { rows } = await pool.query<{ role: string }>(`select role from member where "userId" = $1 and "organizationId" = $2`, [userId, orgId]);
  if (!rows[0]) throw notFound();
  if (isAdmin(rows[0].role)) return "manage";
  // Without the GitHub App nothing can say who pushes where.
  if (!appConfigured()) return "names";
  const key = `${userId}:${slug}`;
  const held = accessHeld.get(key);
  if (!fresh && held && Date.now() - held.at < ACCESS_FRESH) return held.access;
  const access = await pushAccess(userId, slug).then(
    (): Access => "manage",
    (e): Access => {
      if (e instanceof RepoRefused) return "names";
      throw e;
    },
  );
  if (accessHeld.size > 5000) accessHeld.clear();
  accessHeld.set(key, { access, at: Date.now() });
  return access;
}

/// Throws unless `userId` may read and change the project's values and setup.
/// A refusal is logged as what was tried (`refused`, #1856), from where: the
/// tries that came before a breach are part of its trail.
async function manages(userId: string, orgId: string, slug: string, tried: "reveal" | "edit" | "build" | "cancel build", via?: Via) {
  if ((await accessTo(userId, orgId, slug, true)) === "manage") return;
  const { rows } = await pool.query<{ id: string }>(`select id from cloud_project where "organizationId" = $1 and slug = $2`, [orgId, slug]);
  await audit(pool, { userId, orgId, projectId: rows[0]?.id ?? null, slug, action: "refused", names: [tried], via });
  throw refused(
    403,
    "no_access",
    `Only people who can push to ${slug} on GitHub, and this organization's owners and admins, can see or change its Cloud setup.`,
  );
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
  /// The names marked sensitive; null on a row from before the flag.
  envSensitive: string[] | null;
  builtAt: Date | null;
  changedBy: string | null;
  updatedAt: Date;
};

type BuildRow = { id: string; status: string; steps: Step[]; log: string[]; startedAt: Date; endedAt: Date | null };

const PROJECT = `id, slug, branch, status, runtime, install, workspace, apps, env, "envNames", "envSensitive", "builtAt", "changedBy", "updatedAt"`;
const BUILD = `id, status, steps, log, "startedAt", "endedAt"`;

async function latestBuild(projectId: string): Promise<BuildRow | null> {
  const { rows } = await pool.query<BuildRow>(
    `select ${BUILD} from cloud_base_build where "projectId" = $1 order by "startedAt" desc limit 1`,
    [projectId],
  );
  return rows[0] ?? null;
}

/// What the list row says of a build: the step it is on, or the one that failed.
function buildSummary(build: BuildRow | null, status: Status, detailed: boolean) {
  if (!build || (status !== "building" && status !== "failed")) return null;
  const at = build.steps.find((s) => s.state === (status === "failed" ? "failed" : "running"));
  return { step: at?.name ?? null, detail: detailed && status === "failed" ? (at?.detail ?? null) : null, startedAt: build.startedAt.toISOString() };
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
        // A failed step's detail is its command: part of the setup, which a
        // list for every member doesn't carry. Asking GitHub who pushes
        // where for every row is too much for a list, so it goes by role.
        build: buildSummary(build, p.status, isAdmin(org.role)),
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
    // `claude` was a subscription login Cloud no longer keeps: null, so an
    // app from before the key shows it signed out rather than a login that
    // no machine gets.
    accounts: { github: user.rows[0]?.githubLogin ?? null, anthropic: await anthropicKey(userId), claude: null, manage: `${origin}/app/account` },
  };
}

async function projectRow(orgId: string, slug: string): Promise<ProjectRow | null> {
  const { rows } = await pool.query<ProjectRow>(`select ${PROJECT} from cloud_project where "organizationId" = $1 and slug = $2`, [orgId, slug]);
  return rows[0] ?? null;
}

/// Who changed the setup the next build will run, for the Build button: the
/// commands are someone else's until read. Null once a base holds this
/// setup, and where nobody is on record.
export type Changed = { by: string; mine: boolean; at: string } | null;

async function changedOf(p: ProjectRow | null, userId: string): Promise<Changed> {
  if (!p || p.status === "ready" || !p.changedBy) return null;
  const { rows } = await pool.query<{ name: string }>(`select name from "user" where id = $1`, [p.changedBy]);
  return rows[0] ? { by: rows[0].name, mine: p.changedBy === userId, at: p.updatedAt.toISOString() } : null;
}

/// A project as `access` may see it. `names` gets what it is called, where
/// it stands and its variables' names: no command, no path, no build output.
function view(slug: string, p: ProjectRow | null, build: BuildRow | null, access: Access, changed: Changed) {
  const manage = access === "manage";
  const env = p?.envNames ?? [];
  return {
    slug,
    access,
    branch: p?.branch ?? "",
    status: p?.status ?? "not_set_up",
    runtime: manage ? (p?.runtime ?? "") : "",
    install: manage ? (p?.install ?? "") : "",
    workspace: manage ? (p?.workspace ?? null) : null,
    apps: manage ? (p?.apps ?? []) : [],
    env,
    sensitive: (p?.envSensitive ?? []).filter((name) => env.includes(name)),
    changed: manage ? changed : null,
    build: build && {
      id: build.id,
      status: build.status,
      // A step's detail is its command.
      steps: manage ? build.steps : build.steps.map((s) => ({ ...s, detail: null })),
      log: manage ? build.log : [],
      startedAt: build.startedAt.toISOString(),
      endedAt: build.endedAt?.toISOString() ?? null,
    },
  };
}

/// A project's setup and its newest build, as much of them as the reader may
/// see. A repo with no row yet answers as not set up, so the page can open
/// on it.
export async function project(userId: string, orgId: string, rawSlug: string, provider?: Provider | null) {
  await member(userId, orgId);
  const slug = readSlug(rawSlug);
  const access = await accessTo(userId, orgId, slug);
  let p = await projectRow(orgId, slug);
  if (p?.status === "building" && provider) {
    await advanceBuilding(provider, [p.id]);
    p = await projectRow(orgId, slug);
  }
  return view(slug, p, p ? await latestBuild(p.id) : null, access, await changedOf(p, userId));
}

/// The env values, opened, on asking. Never a sensitive one: once saved,
/// that is read by a build's machine and by nobody (#1856), so `sensitive`
/// names what was left out.
export async function revealEnv(
  userId: string,
  orgId: string,
  rawSlug: string,
  via?: Via,
): Promise<{ env: Record<string, string>; sensitive: string[] }> {
  await member(userId, orgId);
  const slug = readSlug(rawSlug);
  await manages(userId, orgId, slug, "reveal", via);
  const p = await projectRow(orgId, slug);
  const all: Record<string, string> = p?.env ? JSON.parse(open(p.env, bound(orgId, slug))) : {};
  const hidden = new Set(p?.envSensitive ?? []);
  const env = Object.fromEntries(Object.entries(all).filter(([name]) => !hidden.has(name)));
  // Logged before any value leaves: a reveal the log can't hold doesn't happen.
  if (p && Object.keys(env).length) await audit(pool, { userId, orgId, projectId: p.id, slug, action: "reveal", names: Object.keys(env), via });
  return { env, sensitive: Object.keys(all).filter((name) => hidden.has(name)) };
}

type Db = { query: typeof pool.query };

/// Where a signed-in call came from, for the log: the app and the machine
/// its sign-in named, or `web` for a browser on the site, and the caller's
/// address and rough place. Absent only where no request is behind the call.
export type Via = { app: string; machine: string | null; ip: string | null; location: string | null };

/// What the log holds: an env var added, replaced, removed, marked sensitive
/// or revealed; the setup's commands changed; a build started; and any of
/// those refused, named by what was tried.
type Act = "add" | "replace" | "remove" | "sensitive" | "reveal" | "setup" | "build" | "refused";

/// One line of `cloud_env_audit` (#1856): who, what, which names and from
/// where. Never an env value; `detail` is a setup field's before and after,
/// or a build's id. A build has no names and is logged all the same.
async function audit(
  db: Db,
  a: { userId: string; orgId: string; projectId: string | null; slug: string; action: Act; names: string[]; via?: Via; detail?: unknown },
) {
  if (!a.names.length && a.action !== "build") return;
  await db.query(
    `insert into cloud_env_audit (id, "organizationId", "projectId", slug, "userId", actor, action, names, app, machine, ip, location, detail, "createdAt")
     select $1, $2, $3, $4, $5, coalesce(u.email, $5), $6, $7, $8, $9, $10, $11, $12, now() from (select 1) one left join "user" u on u.id = $5`,
    [
      crypto.randomUUID(), a.orgId, a.projectId, a.slug, a.userId, a.action, JSON.stringify([...a.names].sort()),
      a.via?.app ?? null, a.via?.machine ?? null, a.via?.ip ?? null, a.via?.location ?? null,
      a.detail === undefined ? null : JSON.stringify(a.detail),
    ],
  );
}

type Setup = Pick<ProjectRow, "branch" | "runtime" | "install" | "workspace" | "apps">;

/// The setup fields a save changed, each `[before, after]`, named as the log
/// shows them: `install`, `web build`. A command is what a build runs, so
/// what it was and became is kept; an app is named for its commands and for
/// being switched on or off, since off is a build that doesn't run.
export function setupChanges(was: Setup | null, now: Setup): Record<string, [string | null, string | null]> {
  const out: Record<string, [string | null, string | null]> = {};
  const cut = (v: string | null | undefined) => (v ? v.slice(0, 500) : null);
  const note = (name: string, from: string | null | undefined, to: string | null | undefined) => {
    if ((from ?? "") !== (to ?? "")) out[name] = [cut(from), cut(to)];
  };
  note("branch", was?.branch, now.branch);
  note("runtime", was?.runtime, now.runtime);
  note("install", was?.install, now.install);
  note("workspace", was?.workspace, now.workspace);
  const before = new Map((was?.apps ?? []).map((a) => [a.path, a]));
  const after = new Map(now.apps.map((a) => [a.path, a]));
  for (const path of new Set([...before.keys(), ...after.keys()])) {
    const [b, a] = [before.get(path), after.get(path)];
    const label = a?.name || b?.name || path;
    note(`${label} build`, b?.build, a?.build);
    note(`${label} test`, b?.test, a?.test);
    if (a && b && a.enabled !== b.enabled) out[`${label} ${a.enabled ? "on" : "off"}`] = [String(b.enabled), String(a.enabled)];
  }
  return out;
}

const LOG_PAGE = 50;

/// The org's Cloud log, newest first, a page from `from`: for its owners and
/// admins alone. `next` is where the page after starts, null at the end.
export async function auditLog(userId: string, orgId: string, from = 0) {
  const role = await pool.query<{ role: string }>(`select role from member where "userId" = $1 and "organizationId" = $2`, [userId, orgId]);
  if (!role.rows[0]) throw notFound();
  if (!isAdmin(role.rows[0].role)) throw refused(403, "not_admin", "Only an owner or admin of the organization can read its Cloud log.");
  const offset = Math.max(0, Math.floor(from) || 0);
  const { rows } = await pool.query<{
    id: string; createdAt: Date; action: string; names: string[]; slug: string; actor: string; name: string | null;
    app: string | null; machine: string | null; ip: string | null; location: string | null; detail: unknown;
  }>(
    `select a.id, a."createdAt", a.action, a.names, a.slug, a.actor, u.name, a.app, a.machine, a.ip, a.location, a.detail
       from cloud_env_audit a left join "user" u on u.id = a."userId"
      where a."organizationId" = $1 order by a."createdAt" desc, a.id desc limit $2 offset $3`,
    [orgId, LOG_PAGE + 1, offset],
  );
  return {
    entries: rows.slice(0, LOG_PAGE).map((r) => ({
      id: r.id,
      at: r.createdAt.toISOString(),
      action: r.action,
      names: r.names,
      slug: r.slug,
      // The name they go by now, else the email they had then.
      who: r.name ?? r.actor,
      email: r.actor,
      app: r.app,
      machine: r.machine,
      ip: r.ip,
      location: r.location,
      detail: r.detail ?? null,
    })),
    next: rows.length > LOG_PAGE ? offset + LOG_PAGE : null,
  };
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

/// Saves a project's setup. Env comes as `[{name, value, sensitive?}]`, where
/// a null value keeps what was saved under that name and a name left out is
/// dropped. `sensitive` only ever turns on: a variable marked so stays so
/// until it is removed, whatever a later save says, so no save can bring a
/// hidden value back into reach of the eye. A build in flight keeps its status.
export async function saveProject(userId: string, orgId: string, rawSlug: string, body: unknown, via?: Via) {
  await member(userId, orgId);
  const slug = readSlug(rawSlug);
  await manages(userId, orgId, slug, "edit", via);
  await orgRepo(orgId, slug);
  const b = (body ?? {}) as Record<string, unknown>;
  const edits = Array.isArray(b.env) ? b.env : [];
  const p = await projectRow(orgId, slug);
  const before: Record<string, string> = p?.env ? JSON.parse(open(p.env, bound(orgId, slug))) : {};
  const wasSensitive = new Set(p?.envSensitive ?? []);
  const env: Record<string, string> = {};
  const sensitive = new Set<string>();
  for (const e of edits.slice(0, 200)) {
    const name = text(e?.name, 128);
    if (!NAME.test(name)) throw refused(400, "invalid_env", `${name || "A blank name"} isn't a variable name.`);
    if (e.value === null || e.value === undefined) {
      if (name in before) env[name] = before[name];
    } else if (typeof e.value === "string") {
      env[name] = e.value;
    }
    if (name in env && (e.sensitive === true || (name in before && wasSensitive.has(name)))) sensitive.add(name);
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
  // For the log: what this save did to each variable and to the commands.
  const added = names.filter((name) => !(name in before));
  const replaced = names.filter((name) => name in before && before[name] !== env[name]);
  const removed = Object.keys(before).filter((name) => !(name in env));
  const marked = [...sensitive].filter((name) => !wasSensitive.has(name));
  const fields = setupChanges(p, setup);
  const client = await pool.connect();
  try {
    await client.query("begin");
    const { rows } = await client.query<{ id: string }>(
      `insert into cloud_project (id, "organizationId", slug, branch, status, runtime, install, workspace, apps, env, "envNames", "envSensitive", "createdBy", "changedBy", "createdAt", "updatedAt")
       values ($1, $2, $3, $4, 'not_set_up', $5, $6, $7, $8, $9, $10, $13, $11, $11, now(), now())
       on conflict ("organizationId", slug) do update set
         branch = excluded.branch, runtime = excluded.runtime, install = excluded.install, workspace = excluded.workspace,
         apps = excluded.apps, env = excluded.env, "envNames" = excluded."envNames", "envSensitive" = excluded."envSensitive",
         "updatedAt" = case when $12 then now() else cloud_project."updatedAt" end,
         "changedBy" = case when $12 then $11 else cloud_project."changedBy" end,
         status = case when $12 and cloud_project.status = 'ready' then 'out_of_date' else cloud_project.status end
       returning id`,
      [
        crypto.randomUUID(), orgId, slug, setup.branch, setup.runtime, setup.install, setup.workspace,
        JSON.stringify(setup.apps), sealed, JSON.stringify(names), userId, changed, JSON.stringify([...sensitive]),
      ],
    );
    const projectId = rows[0].id;
    const line = { userId, orgId, projectId, slug, via };
    await audit(client, { ...line, action: "add", names: added });
    await audit(client, { ...line, action: "replace", names: replaced });
    await audit(client, { ...line, action: "remove", names: removed });
    await audit(client, { ...line, action: "sensitive", names: marked });
    await audit(client, { ...line, action: "setup", names: Object.keys(fields), detail: fields });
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
export async function startBuild(userId: string, orgId: string, rawSlug: string, provider: Provider | null, via?: Via) {
  await member(userId, orgId);
  const slug = readSlug(rawSlug);
  await manages(userId, orgId, slug, "build", via);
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
  await audit(pool, { userId, orgId, projectId: p.id, slug, action: "build", names: [], via, detail: { build: buildId } });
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
export async function cancelBuild(userId: string, orgId: string, rawSlug: string, provider: Provider | null, via?: Via) {
  await member(userId, orgId);
  const slug = readSlug(rawSlug);
  await manages(userId, orgId, slug, "cancel build", via);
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
