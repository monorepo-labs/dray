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
  centsPerHour: number;
  periodStart: string;
  periodEnd: string;
  status: "active" | "past_due" | "canceled";
};

export type UsageDay = { day: string; seconds: number; cents: number };

export type BaseStatus = "not_set_up" | "building" | "ready" | "failed";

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
/// Claude login, which has nowhere to live yet.
export type CloudAccounts = { github: string | null; claude: { plan: string; email: string } | null; manage: string };

export type CloudApp = { name: string; path: string; enabled: boolean; build: string; test: string };

/// A project's base setup as saved. Env values never come with it; `reveal`
/// reads them one project at a time.
export type CloudProjectConfig = {
  slug: string;
  branch: string;
  status: BaseStatus;
  runtime: string;
  install: string;
  workspace: string | null;
  apps: CloudApp[];
  env: string[];
  build: CloudBuild | null;
};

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
export type EnvEdit = { name: string; value: string | null };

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

export const cloudApi = {
  account: () => call<{ orgs: CloudOrg[]; accounts: CloudAccounts }>("GET", ""),
  project: (org: string, slug: string) => call<CloudProjectConfig>("GET", projectPath(org, slug)),
  reveal: (org: string, slug: string) => call<{ env: Record<string, string> }>("GET", `${projectPath(org, slug)}/env`),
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

export function orgForRepo(orgs: CloudOrg[], slug: string, chosen?: string | null): OrgPick {
  const owner = slug.split("/")[0]?.toLowerCase();
  const key = slug.toLowerCase();
  const matches = orgs.filter(
    (o) => o.github.some((login) => login.toLowerCase() === owner) || o.projects.some((p) => p.slug.toLowerCase() === key),
  );
  if (matches.length === 0) return { kind: "none" };
  if (matches.length === 1) return { kind: "org", org: matches[0] };
  const picked = matches.find((o) => o.id === chosen);
  return picked ? { kind: "org", org: picked } : { kind: "ask", orgs: matches };
}

/// Cloud can run there: one org, on a paid plan that is not canceled or
/// holding credit, as the site's own start check reads it. Free runs on
/// credit alone. A repo in two orgs waits on the reader's pick.
export const cloudOpen = (pick: OrgPick): boolean => pick.kind === "org" && orgRunsCloud(pick.org);

/// An org that can run Cloud at all: a paid plan not canceled, or credit.
export const orgRunsCloud = ({ plan, creditsCents }: CloudOrg): boolean =>
  (!!plan && plan.status !== "canceled" && plan.priceCents > 0) || creditsCents > 0;

const CHOSEN = "dray.cloudOrg.";

/// The org the reader picked for a repo two of their orgs claim.
export const chosenOrg = (slug: string): string | null => localStorage.getItem(CHOSEN + slug.toLowerCase());

export function chooseOrg(slug: string, org: string) {
  localStorage.setItem(CHOSEN + slug.toLowerCase(), org);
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
/// to its org and the project has no ready base.
export function needsSetup(orgs: CloudOrg[] | null, slug: string | null): CloudOrg | null {
  if (!orgs || !slug) return null;
  const pick = orgForRepo(orgs, slug, chosenOrg(slug));
  if (!cloudOpen(pick) || pick.kind !== "org") return null;
  const project = pick.org.projects.find((p) => p.slug.toLowerCase() === slug.toLowerCase());
  return project?.status === "ready" ? null : pick.org;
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
      env: (saved?.env ?? []).map((name) => ({ name, value: null })),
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

export function openCloudProject(slug: string) {
  route = slug;
}

export function takeCloudRoute(): string | null {
  const next = route;
  route = null;
  return next;
}
