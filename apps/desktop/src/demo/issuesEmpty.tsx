import React, { useState } from "react";
import ReactDOM from "react-dom/client";

import IssuesView from "@/components/IssuesView";
import TrackerSettings from "@/components/trackers/TrackerSettings";
import { TooltipProvider } from "@/components/ui/tooltip";
import DemoThemeBar from "@/demo/ThemeBar";
import { useIntegrations } from "@/hooks/useIntegrations";
import { cn } from "@/lib/utils";
import type {
  IntegrationsView,
  Issue,
  IssueFilters,
  IssueQuery,
  IssueRef,
  NewIssue,
  PluginListing,
  TrackerAccount,
  TrackerField,
  TrackerPlugin,
} from "@/types/events";
import "../App.css";

const LINEAR_ROWS: Issue[] = [
  {
    tracker: "linear",
    id: "uuid-1",
    identifier: "DRA-173",
    title: "App shortcuts dead after the browser view hides with focus inside it",
    url: "https://linear.app/x/issue/DRA-173",
    state: { id: "s1", name: "In Progress", kind: "started", color: "#f2c94c" },
    priority: "medium",
    assignee: { name: "Maya Kowalski", avatar: null },
    author: { name: "Maya Kowalski", avatar: null },
    labels: [],
    team: "DRA",
    project: null,
    createdAt: "2026-09-05T10:30:02Z",
    updatedAt: "2026-09-09T05:51:58Z",
    pullRequests: [143, 144],
    issueType: null,
  },
  {
    tracker: "linear",
    id: "uuid-2",
    identifier: "DRA-80",
    title: "Codex as a second harness, over codex app-server",
    url: "https://linear.app/x/issue/DRA-80",
    state: { id: "s2", name: "Todo", kind: "unstarted", color: "#8a8f98" },
    priority: "high",
    assignee: { name: "Maya Kowalski", avatar: null },
    author: { name: "Maya Kowalski", avatar: null },
    labels: [],
    team: "DRA",
    project: "Integrations",
    createdAt: "2026-08-29T09:00:00Z",
    updatedAt: "2026-09-01T09:00:00Z",
    pullRequests: [54],
    issueType: null,
  },
];

const GITHUB_ROWS: Issue[] = [
  {
    tracker: "github",
    id: "gh-1",
    identifier: "monorepo-labs/dray#248",
    title: "Read GitHub issues beside Linear",
    url: "https://github.com/monorepo-labs/dray/issues/248",
    state: { id: "OPEN", name: "Open", kind: "unstarted", color: "#1a7f37" },
    priority: "none",
    assignee: null,
    author: { name: "maya-k", avatar: null },
    labels: [{ name: "feature", color: "#a2eeef" }],
    team: "monorepo-labs/dray",
    project: null,
    createdAt: "2026-09-22T05:32:40Z",
    updatedAt: "2026-09-22T05:32:40Z",
    pullRequests: [249],
    issueType: { name: "Feature", color: "#0969da" },
  },
  {
    tracker: "github",
    id: "gh-2",
    identifier: "monorepo-labs/dray#108",
    title: "Sidebar rows reorder under the cursor while a turn is running",
    url: "https://github.com/monorepo-labs/dray/issues/108",
    state: { id: "OPEN", name: "Open", kind: "unstarted", color: "#1a7f37" },
    priority: "none",
    assignee: null,
    author: { name: "maya-k", avatar: null },
    labels: [{ name: "bug", color: "#d73a4a" }],
    team: "monorepo-labs/dray",
    project: null,
    createdAt: "2026-09-01T16:56:52Z",
    updatedAt: "2026-09-18T11:00:00Z",
    pullRequests: [],
    issueType: { name: "Bug", color: "#d1242f" },
  },
];

const FILTERS: IssueFilters = {
  teams: [{ id: "acme/website", name: "acme/website" }],
  projects: [
    { id: "WEB", name: "Website" },
    { id: "APP", name: "Mobile app" },
  ],
  labels: [
    { name: "bug", color: "#d73a4a" },
    { name: "feature", color: "#a2eeef" },
  ],
  issueTypes: [
    { name: "Task", color: "#9a6700" },
    { name: "Bug", color: "#d1242f" },
  ],
  teamStates: {},
};

/// 312 of a plugin's, so its list has a second page and an end.
const MANY: Issue[] = Array.from({ length: 312 }, (_, i) => ({
  ...LINEAR_ROWS[i % 2],
  tracker: "jira",
  id: `jira-${i}`,
  identifier: `jira:WEB-${1312 - i}`,
  url: `https://acme.example/browse/WEB-${1312 - i}`,
  priority: (["high", "medium", "low"] as const)[i % 3],
  team: "WEB",
  project: null,
  pullRequests: [],
}));

const account = (tracker: string, userId: string, orgName = ""): TrackerAccount => ({
  tracker,
  userId,
  userName: "Maya Kowalski",
  orgName,
});

const field = (id: string, label: string, url: string | null = null, secret = false): TrackerField => ({
  id,
  label,
  secret,
  optional: false,
  url,
});

const plugin = (id: string, name: string, fields: TrackerField[], on: TrackerAccount | null): TrackerPlugin => ({
  id,
  name,
  icon: null,
  listed: null,
  maker: { author: "monorepo-labs", source: "https://github.com/monorepo-labs/dray-plugins" },
  account: on,
  fields,
  scopes: ["assigned", "all"],
  commands: ["create", "comment", "priority"],
});

const jira = (on: TrackerAccount | null) =>
  plugin("jira", "Jira", [field("site", "Site"), field("token", "API token", "https://acme.example/tokens", true)], on);
const trello = (on: TrackerAccount | null) =>
  plugin("trello", "Trello", [field("apiKey", "API key", "https://acme.example/key"), field("token", "Token", "https://acme.example/allow?key={apiKey}", true)], on);

const LISTINGS: PluginListing[] = ["jira", "trello", "asana", "clickup", "shortcut"].map((name, i) => ({
  name,
  title: name[0].toUpperCase() + name.slice(1),
  description: "",
  kind: "issues",
  author: "monorepo-labs",
  repo: "monorepo-labs/dray-plugins",
  commit: "0".repeat(40),
  path: name,
  version: "1.0.0",
  icon: `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="7" fill="hsl(${i * 70} 70% 60%)"/></svg>`)}`,
  archive: "",
  sha256: "",
  installs: [1240, 640, 318, 1, 0][i],
}));

const LINEAR = account("linear", "u1", "Acme");
const GITHUB = account("github", "maya-k");
const GITLAB = account("gitlab", "maya.k");
const JIRA = account("jira", "u2", "acme.example");

const view = (over: Partial<IntegrationsView>): IntegrationsView => ({
  linear: null,
  github: null,
  gitlab: null,
  gitlabReading: false,
  off: [],
  on: [],
  plugins: [],
  ...over,
});

type Case = { id: string; title: string; note: string; start: IntegrationsView; fails?: boolean };

const CASES: Case[] = [
  { id: "nothing", title: "Nothing connected", note: "GitHub and GitLab are signed in here, so they say Use.", start: view({ github: GITHUB, gitlab: GITLAB }) },
  { id: "signed-out", title: "Nothing signed in", note: "Connect asks for each one's own sign-in.", start: view({ gitlabReading: true }) },
  { id: "linear", title: "Linear alone", note: "A reader from before the update.", start: view({ linear: LINEAR }) },
  { id: "jira", title: "Jira, 312 issues", note: "Loads 100 at a time.", start: view({ linear: LINEAR, github: GITHUB, on: ["github"], plugins: [jira(JIRA), trello(null)] }) },
  { id: "gone", title: "GitHub signed out since", note: "Still in the dropdown, to be mended.", start: view({ on: ["github"], linear: LINEAR }) },
  { id: "refused", title: "Writes and pages fail", note: "Filing one and reading further are both refused.", start: view({ plugins: [jira(JIRA)] }), fails: true },
];

let at = CASES[0];
let now = at.start;
let made = 0;
const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

const connected = (id: string, on: TrackerAccount | null) => {
  now = { ...now, plugins: now.plugins.map((p) => (p.id === id ? { ...p, account: on } : p)) };
  return now;
};

async function answer(cmd: string, args: Record<string, unknown>): Promise<unknown> {
  switch (cmd) {
    case "plugin:opener|open_url":
      console.log("demo: would open", args.url);
      return null;
    case "get_integrations":
    case "recheck_gh":
      return cmd === "recheck_gh" ? false : now;
    case "plugin_listings":
      return LISTINGS;
    case "plugin_add": {
      await wait(600);
      const id = (args.source as string).split("@")[0];
      now = { ...now, plugins: [...now.plugins, id === "trello" ? trello(null) : { ...jira(null), id, name: LISTINGS.find((l) => l.name === id)!.title }] };
      return null;
    }
    case "set_issue_tracker":
      now = { ...now, on: args.on ? [...now.on, args.tracker as string] : now.on.filter((t) => t !== args.tracker) };
      return now;
    case "connect_linear":
    case "connect_tracker": {
      await wait(600);
      const fields = (args.fields as Record<string, string>) ?? { token: args.key };
      if (fields.token === "bad") throw "That token was refused. Make a new one and paste it whole.";
      if (cmd === "connect_linear") return (now = { ...now, linear: LINEAR });
      return connected(args.id as string, account(args.id as string, "u2", "acme.example"));
    }
    case "disconnect_linear":
      return (now = { ...now, linear: null });
    case "disconnect_tracker":
      return connected(args.id as string, null);
    case "list_issue_filters":
      return args.tracker === "linear" ? { ...FILTERS, labels: [], issueTypes: [] } : FILTERS;
    case "list_issues_page": {
      const { tracker, settled } = args.query as IssueQuery;
      const rows = settled ? [] : tracker === "linear" ? LINEAR_ROWS : tracker === "github" ? GITHUB_ROWS : MANY;
      const from = Number(args.after ?? 0);
      if (from) await wait(600);
      if (from && at.fails) throw { kind: "other", detail: "Jira: Too many requests. Try again in 30 seconds." };
      return { issues: rows.slice(from, from + 100), next: from + 100 < rows.length ? String(from + 100) : null, missing: [] };
    }
    case "create_issue": {
      await wait(800);
      if (at.fails) throw { kind: "offline", detail: "" };
      const { title } = args.issue as NewIssue;
      const row = { ...MANY[0], tracker: args.tracker as string, id: `made-${++made}`, identifier: `jira:WEB-${1312 + made}`, title };
      MANY.unshift(row);
      return row;
    }
    default:
      throw new Error(`demo: nothing stubbed for ${cmd}`);
  }
}

/// `invoke` rejects outside Tauri, so every read and write is answered here.
/// Stubbed *outside* the component, so nothing in `src/` carries a demo seam.
(window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {
  invoke: (cmd: string, args: Record<string, unknown>) =>
    cmd === "server_invoke" ? answer(args.cmd as string, args.args as Record<string, unknown>) : answer(cmd, args),
  transformCallback: () => 0,
};

/// The Issues page and Settings' trackers side by side, over one fake server:
/// what each way of being connected draws, and what every step answers.
function Demo() {
  const [picked, setPicked] = useState(CASES[0]);
  return (
    <TooltipProvider>
      <div className="flex h-screen bg-background text-foreground">
        <div className="flex w-72 shrink-0 flex-col gap-2 overflow-y-auto border-r border-border p-4">
          <DemoThemeBar />
          {CASES.map((c) => (
            <button
              key={c.id}
              type="button"
              onClick={() => {
                at = c;
                now = c.start;
                setPicked(c);
              }}
              className={cn(
                "cursor-pointer rounded-lg px-3 py-2 text-left transition-colors",
                picked.id === c.id ? "bg-sidebar-accent" : "hover:bg-sidebar-accent/50",
              )}
            >
              <span className="block text-ui font-medium">{c.title}</span>
              <span className="block text-xs text-muted-foreground">{c.note}</span>
            </button>
          ))}
          <p className="px-3 pt-2 text-xs text-muted-foreground">The token "bad" is refused.</p>
        </div>
        <Pages key={picked.id} />
      </div>
    </TooltipProvider>
  );
}

function Pages() {
  const integrations = useIntegrations(true);
  const [issue, setIssue] = useState<IssueRef | null>(null);
  return (
    <>
      <div className="flex min-w-0 flex-1 flex-col">
        <IssuesView active integrations={integrations} onAddTracker={() => {}} picked={issue} onPick={setIssue} />
      </div>
      <div className="flex w-[460px] shrink-0 flex-col gap-4 overflow-y-auto border-l border-border p-4">
        <TrackerSettings integrations={integrations} />
      </div>
    </>
  );
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Demo />
  </React.StrictMode>,
);
