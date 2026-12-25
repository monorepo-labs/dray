// Settings rows holding more than they have room for, and writes that fail, on
// the real page with every call answered here (#2665): two long organization
// names in Add server, a question over a long server name, a rename refused, a
// long repo in "Base from GitHub", and a Cloud Bot made whose chat won't start.
// `?tab=servers|sandboxes|cloud` opens on one.

import { mockIPC } from "@tauri-apps/api/mocks";
import ReactDOM from "react-dom/client";

import SettingsPage from "@/components/SettingsPage";
import { TooltipProvider } from "@/components/ui/tooltip";
import DemoThemeBar from "@/demo/ThemeBar";
import { useIntegrations } from "@/hooks/useIntegrations";
import type { Bot, LinkState, ServerInfo } from "@/types/events";
import "../App.css";

const LONG_REPO = "pennant-hq-platform-engineering/internal-developer-tooling-monorepo-for-every-single-service";

const server = (over: Partial<ServerInfo>): ServerInfo =>
  ({
    id: "x",
    name: "x",
    named: true,
    url: "ws://127.0.0.1:1",
    ssh: null,
    on: true,
    status: "connected",
    stage: null,
    error: null,
    fix: null,
    release: "0.36.1",
    beta: false,
    latest: null,
    app: false,
    transcription: false,
    ...over,
  }) as ServerInfo;

const servers = [
  server({ id: "box", name: "build-box-in-the-frankfurt-data-centre-rack-4", url: "wss://quiet-otter.relay.drayhq.com" }),
  server({ id: "vps", name: "build-server", url: "wss://quiet-otter.relay.drayhq.com" }),
  server({ id: "cloudy", name: "Cloud", cloud: true, cloudBot: true, kind: "boat" } as Partial<ServerInfo>),
];

const linkedTo = (id: string, name: string, slug: string): LinkState => ({
  linked: { serverName: slug, org: { id, name, slug }, site: "https://drayhq.com" },
  pending: null,
  error: null,
});
const links: Record<string, LinkState> = {
  vps: linkedTo("o1", "Pennant Platform Engineering International", "pennant"),
  box: linkedTo("o2", "Acme Labs Research and Development Division", "acme"),
};

const signedIn = { who: "octocat", plan: null, at: new Date().toISOString() };

let bots: Bot[] = [];

mockIPC(
  async (cmd, raw) => {
    const outer = (raw ?? {}) as { server?: string; cmd?: string; args?: Record<string, unknown> };
    const at = cmd === "server_invoke" ? (outer.server ?? "local") : "local";
    const name = cmd === "server_invoke" ? outer.cmd! : cmd;
    const args = (cmd === "server_invoke" ? outer.args : raw) as Record<string, unknown>;
    await new Promise((r) => setTimeout(r, 60));
    switch (name) {
      case "list_servers":
        return servers;
      case "local_server":
        return server({ id: "local", name: "This machine" });
      case "rename_server":
        throw `another server is already called ${String(args.name)}`;
      case "org_link_state":
        return links[at] ?? { linked: null, pending: null, error: null };
      case "get_remote_access":
        return { on: true, tailscale: false, address: "wss://quiet-otter.relay.drayhq.com", error: null, need: null };
      case "sandbox_accounts":
        return at === "local"
          ? [{ id: "boat", provider: "boat", account: { connected: true, login: "octocat", org: null, error: null } }]
          : [];
      case "boat_account":
        return { connected: at === "local", login: "octocat", org: null, error: null };
      case "boat_sign_ins":
        return { claude: signedIn, github: signedIn, codex: null, grok: null, fx: null, pi: null, omp: null, opencode: null, antigravity: null, added: [], acp: {} };
      case "boat_bases":
        return [
          {
            repo: LONG_REPO,
            status: "ready",
            setup: { branch: "main", runtime: "Node 22", install: "pnpm install", workspace: null, apps: [], env: [] },
            steps: [],
            sandbox: null,
            snapshot: "snap",
            kept: null,
            keptAt: null,
            builtAt: new Date().toISOString(),
            error: null,
            dray: null,
            agents: null,
            job: null,
            auto: null,
            autoFrom: null,
            failedApps: [],
            cancelledAt: null,
            size: null,
          },
        ];
      case "boat_home":
        return { dray: null, agents: null, exists: true, updating: false, error: null };
      case "boat_github_repos":
        return [LONG_REPO, "octocat/api", ...Array.from({ length: 12 }, (_, i) => `octocat/service-${i}`)].map((slug) => ({ slug, description: null, path: null }));
      case "cloud_info":
        return { on: true, listed: true, error: null };
      case "cloud_api":
        return {
          payments: true,
          priceCents: 1200,
          includedHours: 100,
          centsPerHour: 10,
          creditDollars: [5, 10],
          org: { id: "o1", name: "Pennant", slug: "pennant" },
          plan: { name: "Bots", status: "active", periodEnd: new Date().toISOString(), ends: false },
          hours: { used: 3, included: 100, extra: 0 },
          machine: { id: "m" },
        };
      case "agent_accounts":
        return [{ harness: "claude_code", label: "Claude Code", installed: true, accounts: [{ state: "logged_in", label: "octocat", detail: null }], providers: [] }];
      case "get_integrations":
        return { linear: null, github: { tracker: "github", userId: "octocat", userName: "octocat", orgName: "" }, gitlab: null, gitlabReading: false, off: [], on: ["github"], plugins: [] };
      case "list_bots":
        if (at === "cloudy") return bots;
        return at === "local" ? [{ id: "b1", name: "Release Ops", path: "/home/you/.dray/bots/b1", cwd: "/home/you/.dray/bots/b1" }] : [];
      case "create_bot":
        console.info("a bot made");
        bots = [{ id: "b2", name: "Cloud Bot", path: "/home/dray/bots/b2" } as unknown as Bot];
        return bots[0];
      case "start_bot":
        throw "Claude Code could not start: the sign-in on this machine has expired";
      case "transcription_status":
        return { downloads: [], installed: [], devices: [] };
      default:
        return name.startsWith("list_") || name.endsWith("_listings") || name === "sandbox_plugins" || name === "acp_agents" || name === "server_unfinished" ? [] : null;
    }
  },
  { shouldMockEvents: true },
);

const noop = () => {};
const tab = new URLSearchParams(location.search).get("tab") ?? "servers";

function Demo() {
  const integrations = useIntegrations(true);
  return (
    <TooltipProvider>
      <div className="flex h-screen flex-col">
        <div className="min-h-0 flex-1">
          <SettingsPage
            open
            onClose={noop}
            initialTab={tab as "servers"}
            projects={[]}
            spaces={[]}
            onSetProjectSpace={noop}
            onSetProjectRunsOn={noop}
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
            integrations={integrations}
            updateStatus={null}
            updateManual="idle"
            updateBlocked={false}
            onCheckUpdates={noop}
            onInstallUpdate={noop}
            updateChannel="stable"
            onUpdateChannelChange={noop}
            cwd="/home/you/code/dray"
            onOpenChat={noop}
          />
        </div>
        <DemoThemeBar />
      </div>
    </TooltipProvider>
  );
}

ReactDOM.createRoot(document.getElementById("root")!).render(<Demo />);
