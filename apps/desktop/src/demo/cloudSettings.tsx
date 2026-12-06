import { mockIPC } from "@tauri-apps/api/mocks";
import React from "react";
import ReactDOM from "react-dom/client";

import { CloudSetupNotice } from "@/components/composer/CloudNotice";
import SettingsPage from "@/components/SettingsPage";
import { TooltipProvider } from "@/components/ui/tooltip";
import DemoThemeBar from "@/demo/ThemeBar";
import { type CloudBuild, type CloudLogEntry, type CloudOrg, type CloudProjectConfig, openCloudProject } from "@/lib/cloudAccount";
import type { Project } from "@/types/events";
import "../App.css";

/// Settings › Cloud through the real page, its site answers faked here (Paper,
/// "Dray Cloud", v2 P1–P5). `?view=` picks the frame: `list` (P1), `setup`
/// (P2), `building` (P3), `failed` (P4), `notice` (P5's composer line);
/// `changed` is a setup someone else edited since the last build, and `names`
/// the project as a member who can't push to its repo sees it (#1856). One
/// variable is saved sensitive in every frame.
/// Every other control works against the fake: Save, Build base, Cancel,
/// Retry, Paste .env, the eye, and Claude's Sign in and out (`&signedout`
/// starts signed out; the code `bad` is refused).

const view = new URLSearchParams(location.search).get("view") ?? "list";
const now = Date.now();
const iso = (msAgo: number) => new Date(now - msAgo).toISOString();
const DAY = 86_400_000;

const start = new Date(now - 15 * DAY);
start.setUTCHours(0, 0, 0, 0);
const HOURS = [0.4, 1.6, 0.9, 2, 1.2, 0.1, 0.2, 2.3, 1.6, 1.2, 2, 0.9, 1.6, 1.2, 2.3, 2.6];

const APPS = [
  { name: "web", path: "apps/web", enabled: true, build: "pnpm --filter web build", test: "pnpm --filter web test" },
  { name: "api", path: "apps/api", enabled: true, build: "pnpm --filter api build", test: "pnpm --filter api test" },
  { name: "docs", path: "apps/docs", enabled: false, build: "pnpm --filter docs build", test: "" },
];

function build(failed: boolean): CloudBuild {
  const steps = [
    { name: "Machine", detail: "4 vCPU · 8 GB", state: "done", ms: 8000 },
    { name: "Clone", detail: "pennant-hq/pennant @ 3f2a91c", state: "done", ms: 4000 },
    { name: "Install", detail: "pnpm install --frozen-lockfile", state: "done", ms: 41000 },
    { name: "Build web", detail: "pnpm --filter web build", state: failed ? "failed" : "running", ms: failed ? 31000 : 23000 },
    { name: "Build api", detail: "pnpm --filter api build", state: "waiting", ms: null },
    { name: "Test", detail: "web · api", state: "waiting", ms: null },
    { name: "Snapshot", detail: null, state: "waiting", ms: null },
  ] as CloudBuild["steps"];
  const log = failed
    ? [
        "✓ Compiled successfully in 14.2s",
        "  Collecting page data ...",
        "Error: Missing env var NEXT_PUBLIC_POSTHOG_HOST",
        "    at env (src/lib/env.ts:12:11)",
        "ELIFECYCLE  Command failed with exit code 1.",
      ]
    : ["▲ Next.js 15.2.1", "  Creating an optimized production build ...", "✓ Compiled successfully in 14.2s", "  Collecting page data ..."];
  return { id: "b1", status: failed ? "failed" : "building", steps, log, startedAt: iso(76_000), endedAt: failed ? iso(0) : null };
}

const configs: Record<string, CloudProjectConfig> = {
  "pennant-hq/pennant": {
    slug: "pennant-hq/pennant",
    access: view === "names" ? "names" : "manage",
    branch: "main",
    status: view === "building" ? "building" : view === "failed" ? "failed" : view === "changed" ? "out_of_date" : "ready",
    runtime: view === "setup" || view === "names" ? "" : "Node 22.19 · pnpm 10.4",
    install: view === "setup" || view === "names" ? "" : "pnpm install --frozen-lockfile",
    workspace: view === "names" ? null : "pnpm workspace",
    apps: view === "setup" || view === "names" ? [] : APPS,
    env: ["DATABASE_URL", "STRIPE_SECRET_KEY", "POSTHOG_KEY"],
    sensitive: ["STRIPE_SECRET_KEY"],
    changed: view === "changed" ? { by: "Robin Okafor", mine: false, at: iso(2 * 3_600_000) } : null,
    build: view === "building" ? build(false) : view === "failed" ? build(true) : null,
  },
};

const org: CloudOrg = {
  id: "org_pennant",
  name: "Pennant",
  slug: "pennant-hq",
  admin: true,
  github: ["pennant-hq"],
  plan: {
    name: "Starter",
    priceCents: 2000,
    includedCents: 2000,
    centsPerHour: 10,
    periodStart: start.toISOString(),
    periodEnd: new Date(start.getTime() + 30 * DAY).toISOString(),
    status: "active",
  },
  creditsCents: 0,
  usage: HOURS.map((h, i) => ({ day: new Date(start.getTime() + i * DAY).toISOString().slice(0, 10), seconds: h * 3600 * 2, cents: Math.round(h * 2 * 10) })),
  projects: [
    { slug: "pennant-hq/pennant", branch: "main", status: "ready", apps: 3, builtAt: iso(2 * 3600_000), build: null },
    { slug: "pennant-hq/pennant-api", branch: "main", status: "building", apps: 1, builtAt: null, build: { step: "Install", detail: null, startedAt: iso(192_000) } },
    { slug: "pennant-hq/marketing-site", branch: "main", status: "failed", apps: 1, builtAt: null, build: { step: "Build", detail: "pnpm build", startedAt: iso(600_000) } },
  ],
  links: { manage: "https://drayhq.com/app/pennant-hq/settings", credits: "https://drayhq.com/app/pennant-hq/settings" },
  integration: [{ login: "pennant-hq", installed: true, repos: ["pennant-hq/pennant", "pennant-hq/pennant-api", "pennant-hq/marketing-site"], url: "https://github.com/organizations/pennant-hq/settings/installations/1" }],
};

/// A second org on Pro, for the org picker beside the title.
const HOUR = 3_600_000;
const robin = { who: "Robin Okafor", email: "robin@pennant.example", app: "desktop", machine: "Robin's MacBook Pro", ip: "203.0.113.9", location: "Lagos, NG" };
const alex = { who: "Alex Rivera", email: "alex@pennant.example", app: "desktop", machine: "alex-studio", ip: "198.51.100.24", location: "Lisbon, PT" };
const phone = { ...alex, app: "ios", machine: "Alex's iPhone" };
const site = { who: "Sam Whitfield", email: "sam@pennant.example", app: "web", machine: null, ip: "192.0.2.61", location: "Austin, US" };
const line = (msAgo: number, who: Omit<CloudLogEntry, "id" | "at" | "action" | "names" | "slug">, action: string, names: string[], slug = "pennant-hq/pennant") => ({
  ...who,
  at: iso(msAgo),
  action,
  names,
  slug,
});
/// The org's log (#1856): every kind of line, from a desktop, a phone and the site.
const LOG: CloudLogEntry[] = [
  line(4 * 60_000, robin, "build", []),
  line(6 * 60_000, robin, "setup", ["install", "web build"]),
  line(6 * 60_000, robin, "replace", ["DATABASE_URL"]),
  line(2 * HOUR, alex, "reveal", ["DATABASE_URL", "POSTHOG_KEY"]),
  line(5 * HOUR, phone, "build", [], "pennant-hq/pennant-docs"),
  line(26 * HOUR, site, "sensitive", ["STRIPE_SECRET_KEY"]),
  line(26 * HOUR, site, "add", ["STRIPE_SECRET_KEY", "STRIPE_WEBHOOK_SECRET", "POSTHOG_KEY", "SENTRY_DSN", "RESEND_KEY"]),
  line(2 * DAY, alex, "remove", ["LEGACY_API_TOKEN"]),
  line(3 * DAY, robin, "setup", ["runtime", "api test"], "pennant-hq/pennant-docs"),
  line(3 * DAY, alex, "build", []),
  line(4 * DAY, alex, "setup", ["branch", "install", "runtime", "web build", "web test"]),
  line(4 * DAY, alex, "add", ["DATABASE_URL"]),
].map((e, i) => ({ ...e, id: `log-${i}` }));

const acme: CloudOrg = {
  ...org,
  // A plain member here: no Activity section.
  admin: false,
  id: "org_acme",
  name: "Acme Labs",
  slug: "acme-labs",
  github: ["acme-labs"],
  plan: { ...org.plan!, name: "Pro", priceCents: 10000, includedCents: 12000 },
  usage: [],
  projects: [],
  integration: [],
};

const projects: Project[] = [
  { path: "/home/alex/pennant", name: "pennant", space: null, lastSelected: "", remote: "github.com/pennant-hq/pennant" },
  { path: "/home/alex/pennant-docs", name: "pennant-docs", space: null, lastSelected: "", remote: "github.com/pennant-hq/pennant-docs" },
] as Project[];

const CLAUDE = { hint: "x9Qa", createdAt: "2026-11-20T10:00:00Z", expiresAt: "2027-11-20T10:00:00Z" };
let claude: typeof CLAUDE | null = new URLSearchParams(location.search).has("signedout") ? null : CLAUDE;

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

mockIPC(async (cmd, args) => {
  const call = cmd === "server_invoke" ? (args as { cmd: string; args: Record<string, unknown> }) : { cmd, args: args as Record<string, unknown> };
  if (call.cmd === "detect_cloud_setup") {
    return {
      runtime: "Node 22.19 · pnpm 10.4",
      install: "pnpm install --frozen-lockfile",
      workspace: "pnpm workspace",
      apps: APPS.map(({ name, path, build, test }) => ({ name, path, build, test: test || null })),
      // P2 has docs switched off, which the reader did: detection turns every app on.
    };
  }
  if (call.cmd.startsWith("list_")) return [];
  // Claude's row: signed in until Sign out, and a sign-in that takes any code but "bad".
  if (call.cmd === "cloud_claude_login_start") return (await wait(400), { url: "https://claude.com/cai/oauth/authorize?code=true" });
  if (call.cmd === "cloud_claude_login_cancel") return null;
  if (call.cmd === "cloud_claude_sign_out") return ((claude = null), null);
  if (call.cmd === "cloud_claude_login_finish") {
    await wait(600);
    if ((call.args as { code: string }).code === "bad") throw "OAuth error: Invalid code";
    claude = CLAUDE;
    return null;
  }
  if (call.cmd === "transcription_status") return { downloads: [], installed: [], devices: [] };
  if (call.cmd !== "cloud_api") return null;
  const { method, path } = call.args as { method: string; path: string; body: unknown };
  await wait(150);
  if (path === "") return { orgs: [org, acme], accounts: { github: "alex-rivera", claude, manage: "https://drayhq.com/app/account" } };
  // The log, paged as the site pages it: by an offset in the path.
  const logAt = path.match(/^orgs\/[^/]+\/log(?:\/(\d+))?$/);
  if (logAt) {
    const from = Number(logAt[1] ?? 0);
    return { entries: LOG.slice(from, from + 10), next: from + 10 < LOG.length ? from + 10 : null };
  }
  const slug = path.split("/").slice(3, 5).join("/");
  const config = (configs[slug] ??= {
    slug,
    branch: "main",
    status: "not_set_up",
    runtime: "",
    install: "",
    workspace: null,
    apps: [],
    env: [],
    build: null,
  });
  // As the site answers: a sensitive value is in no reveal, only named.
  if (path.endsWith("/env")) {
    const all: Record<string, string> = { DATABASE_URL: "postgres://pennant:…@db.internal/pennant", STRIPE_SECRET_KEY: "sk_live_…", POSTHOG_KEY: "phc_…" };
    const hidden = config.sensitive ?? [];
    return { env: Object.fromEntries(Object.entries(all).filter(([name]) => !hidden.includes(name))), sensitive: hidden };
  }
  if (path.endsWith("/build")) {
    if (method === "DELETE") Object.assign(config, { status: "not_set_up", build: null });
    else Object.assign(config, { status: "building", build: { ...build(false), startedAt: new Date().toISOString() } });
    return structuredClone(config);
  }
  if (method === "PUT") {
    const body = call.args.body as { apps: CloudProjectConfig["apps"]; env: { name: string; sensitive?: boolean }[]; runtime: string; install: string };
    // Sensitive only ever turns on, as the site has it.
    const sensitive = body.env.filter((e) => e.sensitive || config.sensitive?.includes(e.name)).map((e) => e.name);
    Object.assign(config, { apps: body.apps, env: body.env.map((e) => e.name), sensitive, runtime: body.runtime, install: body.install });
  }
  // A copy, as the site's JSON always is: the same object back reads to React as nothing changed.
  return structuredClone(config);
});

if (["setup", "building", "failed", "changed", "names"].includes(view)) openCloudProject("pennant-hq/pennant");

function Notice() {
  return (
    <div className="flex h-screen items-center justify-center bg-background">
      <div className="w-[768px]">
        <CloudSetupNotice project="pennant-docs" onStartAnyway={() => {}} onSetUp={() => {}} />
      </div>
    </div>
  );
}

const noop = () => {};

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <TooltipProvider>
      {view === "notice" ? (
        <Notice />
      ) : (
        <SettingsPage
          open
          onClose={noop}
          initialTab="cloud"
          projects={projects}
          spaces={[]}
          onSetProjectSpace={noop}
          onRemoveProject={noop}
          onCreateSpace={noop}
          onRenameSpace={noop}
          onRemoveSpace={noop}
          onMoveSpace={noop}
          onMoveProject={noop}
          autoHidePanel={false}
          onAutoHidePanelChange={noop}
          panelSide="right"
          onPanelSideChange={noop}
          integrations={{} as never}
          updateStatus={null}
          updateManual={null as never}
          updateBlocked={false}
          onCheckUpdates={noop}
          onInstallUpdate={noop}
          updateChannel={"stable" as never}
          onUpdateChannelChange={noop}
          cwd=""
        />
      )}
      <DemoThemeBar />
    </TooltipProvider>
  </React.StrictMode>,
);
