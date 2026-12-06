import { useEffect, useSyncExternalStore } from "react";

import { channel } from "@/lib/channel";
import { type CloudSize, githubSlug, setCloudAllowed } from "@/lib/cloud";
import { invoke, listen, LOCAL } from "@/lib/transport";
import type { Project } from "@/types/events";

/// Dray Cloud as the reader's account sees it (Settings › Cloud): each org's
/// plan, credits and Cloud projects, from the site's `/api/app/cloud` through
/// the local server's sign-in (`cloud_api`), and a project's base setup.

export type CloudPlan = {
  name: string;
  priceCents: number;
  /// Cloud spend the plan includes each period.
  includedCents: number;
  /// Tasks whose machines may be awake at once, from the site's plan table.
  tasksAwake?: number | null;
  centsPerHour: number;
  periodStart: string;
  periodEnd: string;
  status: "active" | "past_due" | "canceled";
};

export type UsageDay = { day: string; seconds: number; cents: number };

export type BaseStatus = "not_set_up" | "building" | "ready" | "out_of_date" | "failed";

export type CloudProjectSummary = {
  /// `owner/name` on GitHub.
  slug: string;
  branch: string;
  status: BaseStatus;
  /// Apps switched on.
  apps: number;
  builtAt: string | null;
  /// The newest build, while one runs or after one failed.
  build: { step: string | null; detail: string | null; startedAt: string } | null;
};

/// A machine size as the org sees it: `allowed` where its plan and Dray
/// Cloud's provider both take it.
export type CloudMachineSize = { id: CloudSize; name: string; vcpu: number; memoryGb: number; allowed: boolean };

export type CloudOrg = {
  id: string;
  name: string;
  slug: string;
  /// The reader owns or administers the org, so its log is theirs to read.
  /// Absent from a site before the log.
  admin?: boolean;
  /// GitHub owners linked to the org: a repo under one of them runs here.
  github: string[];
  plan: CloudPlan | null;
  creditsCents: number;
  /// Absent from a site older than sizes.
  sizes?: CloudMachineSize[];
  usage: UsageDay[];
  projects: CloudProjectSummary[];
  /// The site's own pages for the plan and for credits.
  links: { manage: string; credits: string };
  /// The Dray GitHub App on each of the org's GitHub owners.
  integration: { login: string; installed: boolean; repos: string[]; url: string | null }[];
};

/// The accounts a Cloud machine works as: the reader's GitHub login, and the
/// Claude login its agents run on. A setup-token reads no profile, so the
/// Claude one names no email or plan.
export type CloudAccounts = {
  github: string | null;
  claude: { hint: string | null; createdAt: string; expiresAt: string | null } | null;
  manage: string;
};

export type CloudApp = { name: string; path: string; enabled: boolean; build: string; test: string };

/// A project's base setup as saved. Env values never come with it; `reveal`
/// reads them one project at a time.
export type CloudProjectConfig = {
  slug: string;
  /// What the reader may see of it (#1856): all of it where they can push to
  /// the repo on GitHub or run the org, else `names`, which comes with no
  /// command, path or build output. Absent from a site before the rule.
  access?: "manage" | "names";
  branch: string;
  status: BaseStatus;
  runtime: string;
  install: string;
  workspace: string | null;
  apps: CloudApp[];
  env: string[];
  /// The names in `env` saved as sensitive: never shown again, to anyone.
  sensitive?: string[];
  /// Who changed the setup the next build would run, since the last one.
  changed?: { by: string; mine: boolean; at: string } | null;
  build: CloudBuild | null;
};

/// One line of an org's Cloud log (#1856): who did what to which project,
/// when, and the app and machine it came from. Never an env value.
export type CloudLogEntry = {
  id: string;
  at: string;
  /// `add`, `replace`, `remove`, `sensitive`, `reveal` (and `set`, from before
  /// add and replace were told apart) for env vars; `setup`; `build`.
  action: string;
  /// The variables, or the setup fields that changed; none for a build.
  names: string[];
  slug: string;
  who: string;
  email: string;
  /// `desktop`, `ios`, `android`, `cli`, or `web` for a browser on the site.
  /// Null, like the three after it, on a line from before they were kept.
  app: string | null;
  machine: string | null;
  ip: string | null;
  location: string | null;
};

const LOG_APP: Record<string, string> = { desktop: "Desktop", ios: "iPhone", android: "Android", cli: "CLI", web: "drayhq.com" };

/// A log line as Settings › Cloud words it: what was done, and where from.
/// Three names at most, the rest counted, so a pasted `.env` stays one line.
export function logLine(e: CloudLogEntry): { did: string; from: string } {
  const names = e.names.slice(0, 3).join(", ") + (e.names.length > 3 ? ` +${e.names.length - 3}` : "");
  const did =
    e.action === "add"
      ? `added ${names}`
      : e.action === "replace"
        ? `replaced ${names}`
        : e.action === "remove"
          ? `removed ${names}`
          : e.action === "sensitive"
            ? `marked ${names} sensitive`
            : e.action === "reveal"
              ? `revealed ${names}`
              : e.action === "set"
                ? `set ${names}`
                : e.action === "setup"
                  ? `changed ${names}`
                  : e.action === "build"
                    ? "started a build"
                    : [e.action, names].filter(Boolean).join(" ");
  const project = e.slug.split("/")[1] ?? e.slug;
  const from = [project, e.machine, e.app && (LOG_APP[e.app] ?? e.app), e.location].filter(Boolean).join(" · ");
  return { did, from };
}

/// Whether the reader gets the setup itself, or only what its variables are called.
export const namesOnly = (config: CloudProjectConfig): boolean => config.access === "names";

export type StepState = "done" | "running" | "failed" | "waiting";
export type BuildStep = { name: string; detail: string | null; state: StepState; ms: number | null };
export type CloudBuild = {
  id: string;
  status: "building" | "ready" | "failed" | "canceled";
  steps: BuildStep[];
  log: string[];
  startedAt: string;
  endedAt: string | null;
};

/// What `detect_cloud_setup` reads off a checkout.
export type DetectedSetup = {
  runtime: string | null;
  install: string | null;
  workspace: string | null;
  apps: { name: string; path: string; build: string | null; test: string | null }[];
};

/// One env var on the setup page: `value` null keeps what is saved.
/// `sensitive` only ever turns on: the site keeps a saved one sensitive
/// whatever a later save says, until the variable is removed.
export type EnvEdit = { name: string; value: string | null; sensitive?: boolean };

export type ProjectSave = {
  branch: string;
  runtime: string;
  install: string;
  workspace: string | null;
  apps: CloudApp[];
  env: EnvEdit[];
};

const call = <T>(method: string, path: string, body?: unknown) =>
  invoke<T>("cloud_api", { method, path, body: body ?? null }, LOCAL);

const projectPath = (org: string, slug: string) => `orgs/${org}/projects/${slug}`;

/// Signing Cloud in to Claude: the local server runs `claude setup-token`,
/// answers its link, and takes the code back. The token stays on the server.
export const claudeLogin = {
  start: () => invoke<{ url: string }>("cloud_claude_login_start", {}, LOCAL),
  finish: (code: string) => invoke<null>("cloud_claude_login_finish", { code }, LOCAL),
  cancel: () => invoke<null>("cloud_claude_login_cancel", {}, LOCAL),
  signOut: () => invoke<null>("cloud_claude_sign_out", {}, LOCAL),
};

export const cloudApi = {
  account: () => call<{ orgs: CloudOrg[]; accounts: CloudAccounts }>("GET", ""),
  project: (org: string, slug: string) => call<CloudProjectConfig>("GET", projectPath(org, slug)),
  /// The org's log, newest first, for its owners and admins: a page from
  /// `from`, the offset the page before answered as `next`. In the path,
  /// since `cloud_api` passes no query.
  log: (org: string, from: number | null) =>
    call<{ entries: CloudLogEntry[]; next: number | null }>("GET", `orgs/${org}/log${from === null ? "" : `/${from}`}`),
  /// Every value but a sensitive one's, which no one is shown.
  reveal: (org: string, slug: string) => call<{ env: Record<string, string>; sensitive?: string[] }>("GET", `${projectPath(org, slug)}/env`),
  save: (org: string, slug: string, body: ProjectSave) => call<CloudProjectConfig>("PUT", projectPath(org, slug), body),
  build: (org: string, slug: string) => call<CloudProjectConfig>("POST", `${projectPath(org, slug)}/build`),
  cancel: (org: string, slug: string) => call<CloudProjectConfig>("DELETE", `${projectPath(org, slug)}/build`),
  detect: (path: string, server = LOCAL) => invoke<DetectedSetup>("detect_cloud_setup", { path }, server),
};

/// Which org a repo's Cloud task runs under. The repo's owner names it: an
/// org linking that GitHub owner, or already holding the project. Only a
/// repo two orgs claim is asked about, and an answer given before stands.
export type OrgPick =
  | { kind: "none" }
  | { kind: "org"; org: CloudOrg }
  | { kind: "ask"; orgs: CloudOrg[] };

/// Every org of the reader's that claims `slug`: one linking its GitHub
/// owner, or already holding the project.
export function claimingOrgs(orgs: CloudOrg[], slug: string): CloudOrg[] {
  const owner = slug.split("/")[0]?.toLowerCase();
  const key = slug.toLowerCase();
  return orgs.filter(
    (o) => o.github.some((login) => login.toLowerCase() === owner) || o.projects.some((p) => p.slug.toLowerCase() === key),
  );
}

export function orgForRepo(orgs: CloudOrg[], slug: string, chosen?: string | null): OrgPick {
  const matches = claimingOrgs(orgs, slug);
  if (matches.length === 0) return { kind: "none" };
  if (matches.length === 1) return { kind: "org", org: matches[0] };
  const picked = matches.find((o) => o.id === chosen);
  return picked ? { kind: "org", org: picked } : { kind: "ask", orgs: matches };
}

/// The org is on a paid plan that is not canceled. Free is a plan row too,
/// once the org passed the card check or bought credits, and includes nothing.
export const paidPlan = (org: CloudOrg): boolean =>
  !!org.plan && org.plan.priceCents > 0 && org.plan.status !== "canceled";

/// The org can run Cloud: a paid plan, or credit to spend, which a Free org
/// has from its trial or a top-up.
export const hasPlan = (org: CloudOrg): boolean => paidPlan(org) || org.creditsCents > 0;

/// Cloud can run there: one org, and that org on a paid plan or holding
/// credit. A repo in two orgs waits on the reader's pick.
export const cloudOpen = (pick: OrgPick): boolean => pick.kind === "org" && hasPlan(pick.org);

/// Hours left to run: the plan's this period, or on credit alone what the
/// balance buys. Null with no rate to count by.
export function hoursLeft(org: CloudOrg): number | null {
  const plan = org.plan;
  if (!plan?.centsPerHour || !hasPlan(org)) return null;
  if (!paidPlan(org)) return Math.floor(org.creditsCents / plan.centsPerHour);
  const used = org.usage.reduce((sum, d) => sum + d.seconds, 0) / 3600;
  return Math.max(0, Math.round(plan.includedCents / plan.centsPerHour - used));
}

/// "Starter · 138 h", or "Free · 50 h" on credit, as the org lists say it.
export function planLine(org: CloudOrg): string {
  if (!hasPlan(org)) return "No plan";
  const left = hoursLeft(org);
  const name = org.plan?.name ?? dollars(org.creditsCents);
  return [name, left !== null && `${left.toLocaleString("en-US")} h`].filter(Boolean).join(" · ");
}

const PAGE_ORG = "dray.cloudPageOrg";

/// The org Settings › Cloud shows: the one last picked there, else the
/// first on a plan, else the first.
export function pageOrg(orgs: CloudOrg[], picked = localStorage.getItem(PAGE_ORG)): CloudOrg | null {
  return orgs.find((o) => o.id === picked) ?? orgs.find(hasPlan) ?? orgs[0] ?? null;
}

export function pickPageOrg(id: string) {
  localStorage.setItem(PAGE_ORG, id);
  state = { ...state };
  changed.emit();
}

const CHOSEN = "dray.cloudOrg.";

/// The org the reader picked for a repo two of their orgs claim.
export const chosenOrg = (slug: string): string | null => localStorage.getItem(CHOSEN + slug.toLowerCase());

export function chooseOrg(slug: string, org: string) {
  localStorage.setItem(CHOSEN + slug.toLowerCase(), org);
  // A new snapshot, or subscribers keep the old one and draw the old pick.
  state = { ...state };
  changed.emit();
}

/// An org's Cloud projects: its saved ones, then every attached project
/// whose repo it owns and has no base for yet, shown as not set up.
export function projectRows(org: CloudOrg, orgs: CloudOrg[], local: Project[]): CloudProjectSummary[] {
  const rows = [...org.projects];
  const have = new Set(rows.map((p) => p.slug.toLowerCase()));
  for (const project of local) {
    const slug = githubSlug(project.remote);
    if (!slug || have.has(slug.toLowerCase())) continue;
    const pick = orgForRepo(orgs, slug, chosenOrg(slug));
    const here = pick.kind === "org" ? pick.org.id === org.id : pick.kind === "ask" && pick.orgs.includes(org);
    if (!here) continue;
    have.add(slug.toLowerCase());
    rows.push({ slug, branch: "", status: "not_set_up", apps: 0, builtAt: null, build: null });
  }
  return rows;
}

/// A new task in this project would start on an unbuilt base: Cloud is open
/// to its org and the project has no base. One out of date still starts it.
export function needsSetup(orgs: CloudOrg[] | null, slug: string | null): CloudOrg | null {
  if (!orgs || !slug) return null;
  const pick = orgForRepo(orgs, slug, chosenOrg(slug));
  if (!cloudOpen(pick) || pick.kind !== "org") return null;
  const project = pick.org.projects.find((p) => p.slug.toLowerCase() === slug.toLowerCase());
  return project?.status === "ready" || project?.status === "out_of_date" ? null : pick.org;
}

/// `KEY=value` lines out of a pasted `.env`: comments, `export ` and one
/// pair of matching quotes dropped. Later lines win.
export function parseDotenv(text: string): EnvEdit[] {
  const out = new Map<string, string>();
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim().replace(/^export\s+/, "");
    if (!line || line.startsWith("#")) continue;
    const eq = line.indexOf("=");
    if (eq < 1) continue;
    const name = line.slice(0, eq).trim();
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) continue;
    let value = line.slice(eq + 1).trim();
    const quote = value[0];
    if ((quote === '"' || quote === "'") && value.endsWith(quote) && value.length > 1) {
      value = value.slice(1, -1);
    } else {
      value = value.replace(/\s+#.*$/, "");
    }
    out.set(name, value);
  }
  return [...out].map(([name, value]) => ({ name, value }));
}

/// The setup page's starting point: what is saved, with whatever the
/// checkout says filling what nothing saved yet. Which fields were filled
/// from the checkout is returned beside it, to mark them Detected.
export function withDetected(
  saved: CloudProjectConfig | null,
  found: DetectedSetup | null,
): { setup: ProjectSave; detected: Set<string> } {
  const detected = new Set<string>();
  const pick = (key: string, mine: string | undefined, theirs: string | null | undefined) => {
    if (mine) return mine;
    if (theirs) detected.add(key);
    return theirs ?? "";
  };
  const apps: CloudApp[] = (saved?.apps ?? []).map((a) => ({ ...a }));
  for (const app of found?.apps ?? []) {
    const have = apps.find((a) => a.path === app.path);
    if (have) {
      have.build = pick(`${app.path}:build`, have.build, app.build);
      have.test = pick(`${app.path}:test`, have.test, app.test);
    } else {
      if (app.build) detected.add(`${app.path}:build`);
      if (app.test) detected.add(`${app.path}:test`);
      apps.push({ name: app.name, path: app.path, enabled: !!(app.build || app.test), build: app.build ?? "", test: app.test ?? "" });
    }
  }
  return {
    setup: {
      branch: saved?.branch ?? "",
      runtime: pick("runtime", saved?.runtime, found?.runtime),
      install: pick("install", saved?.install, found?.install),
      workspace: saved?.workspace ?? found?.workspace ?? null,
      apps,
      env: (saved?.env ?? []).map((name) => ({ name, value: null, ...(saved?.sensitive?.includes(name) && { sensitive: true }) })),
    },
    detected,
  };
}

/// `m:ss` for a step's or a build's time, `h:mm:ss` past an hour.
export function clock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const s = String(total % 60).padStart(2, "0");
  const m = Math.floor(total / 60);
  return m >= 60 ? `${Math.floor(m / 60)}:${String(m % 60).padStart(2, "0")}:${s}` : `${m}:${s}`;
}

export const dollars = (cents: number) => `$${(cents / 100).toFixed(2)}`;

/// The plan's price as the Plan row says it: "$20 a month".
export const price = (cents: number) => `$${cents % 100 ? (cents / 100).toFixed(2) : cents / 100} a month`;

/// How long ago, at the one unit that matters: "now", "12 m", "2 h", "3 d".
export function ago(iso: string, now = Date.now()): string {
  const minutes = Math.floor((now - Date.parse(iso)) / 60_000);
  if (minutes < 1) return "now";
  if (minutes < 60) return `${minutes} m ago`;
  if (minutes < 60 * 24) return `${Math.floor(minutes / 60)} h ago`;
  return `${Math.floor(minutes / 1440)} d ago`;
}

/// One bar per day of the plan's period, `null` for a day still to come.
export function usageBars(plan: CloudPlan, usage: UsageDay[], now = Date.now()): (number | null)[] {
  const start = Date.parse(plan.periodStart);
  const end = Date.parse(plan.periodEnd);
  const days = Math.max(1, Math.round((end - start) / 86_400_000));
  const byDay = new Map(usage.map((u) => [u.day.slice(0, 10), u.seconds]));
  return Array.from({ length: days }, (_, i) => {
    const at = start + i * 86_400_000;
    if (at > now) return null;
    return byDay.get(new Date(at).toISOString().slice(0, 10)) ?? 0;
  });
}

/// The account's Cloud state, read once and again on demand. `error` is
/// `signed_out` while the app holds no sign-in.
type State = { orgs: CloudOrg[] | null; accounts: CloudAccounts | null; error: string | null; loading: boolean };
let state: State = { orgs: null, accounts: null, error: null, loading: false };
const changed = channel<void>();

export function refreshCloudAccount(): Promise<void> {
  state = { ...state, loading: true };
  changed.emit();
  return cloudApi.account().then(
    ({ orgs, accounts }) => {
      state = { orgs, accounts, error: null, loading: false };
      setCloudAllowed(
        (slug) => cloudOpen(orgForRepo(orgs, slug, chosenOrg(slug))),
        (slug) => {
          const pick = orgForRepo(orgs, slug, chosenOrg(slug));
          return pick.kind === "org" ? pick.org.id : null;
        },
        (slug) => {
          const pick = orgForRepo(orgs, slug, chosenOrg(slug));
          return pick.kind === "org" && pick.org.sizes ? pick.org.sizes.filter((z) => z.allowed).map((z) => z.id) : null;
        },
      );
      changed.emit();
    },
    (e) => {
      state = { ...state, error: String(e), loading: false };
      changed.emit();
    },
  );
}

let started = false;

/// Reads the account on the first subscriber that wants it, so a launch that
/// never looks at Cloud never asks the site. A sign-in or sign-out reads it
/// again, or the page would keep the answer from before.
export function useCloudAccount(wanted = true): State {
  useEffect(() => {
    if (wanted && !started) {
      started = true;
      void refreshCloudAccount();
      void listen("account_changed", ({ server }) => {
        if (server === LOCAL) void refreshCloudAccount();
      });
    }
  }, [wanted]);
  return useSyncExternalStore(changed.subscribe, () => state);
}

/// A project Settings › Cloud should open on, set by the composer's Set up.
let route: string | null = null;

/// Opens `slug` under `orgId`, the org that runs it: the page's org follows,
/// or a reader in several orgs would set the repo up under whichever the page
/// last showed while the composer keeps asking for it under this one.
export function openCloudProject(slug: string, orgId?: string) {
  if (orgId) pickPageOrg(orgId);
  route = slug;
}

export function takeCloudRoute(): string | null {
  const next = route;
  route = null;
  return next;
}
