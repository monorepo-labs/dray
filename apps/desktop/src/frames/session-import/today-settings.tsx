import SettingsPage from "@/components/SettingsPage";
import type { useIntegrations } from "@/hooks/useIntegrations";
import type { Project } from "@/types/events";

export const frame = { id: "ZEhrm", title: "Today · Settings › Projects", width: 1280, height: 800 };

// Frames take no fixtures file, so this one hands Mirror's Tauri stand-in its answers.
const IMPORTS = [
  { path: "/Users/maya/code/pennant", name: "pennant", attached: true, agents: [{ harness: "claude_code", count: 20 }, { harness: "codex", count: 6 }] },
  { path: "/Users/maya/code/ledger-api", name: "ledger-api", attached: false, agents: [{ harness: "claude_code", count: 12 }, { harness: "pi", count: 3 }] },
  { path: "/Users/maya/code/invoice-pdf", name: "invoice-pdf", attached: false, agents: [{ harness: "codex", count: 2 }] },
  { path: "/Users/maya/code/site", name: "site", attached: true, agents: [{ harness: "claude_code", count: 8 }] },
  { path: "/Users/maya/code/dunning", name: "dunning", attached: false, agents: [{ harness: "pi", count: 1 }, { harness: "codex", count: 4 }] },
];
const PROJECTS: Project[] = [
  { path: "/Users/maya/code/pennant", name: "pennant", space: null, remote: "github.com/maya-k/pennant", lastSelected: "2026-12-18T00:00:00Z" },
  { path: "/Users/maya/code/site", name: "site", space: null, remote: "github.com/maya-k/site", lastSelected: "2026-12-16T00:00:00Z" },
];
const w = window as unknown as { __mirrorFixture?: Record<string, unknown> };
w.__mirrorFixture = {
  ...w.__mirrorFixture,
  invoke: {
    import_scan: IMPORTS,
    list_projects: PROJECTS,
    transcription_status: { models: [], installed: [], selectedModel: null, recommended: "", devices: [], selectedDevice: null, downloads: [] },
    sandbox_accounts: [],
    boat_account: { connected: false },
    account_state: { user: { id: "u1", name: "Maya Kowalski", email: "maya@pennant.dev", username: "maya", githubLogin: "maya-k", image: null } },
  },
};

const integrations = {
  integrations: null,
  connected: [],
  busy: false,
  error: null,
  connect: async () => {},
  disconnect: async () => {},
  recheckGithub: async () => {},
} as unknown as ReturnType<typeof useIntegrations>;
const noop = () => {};

export default function TodaySettings() {
  return (
    <div className="relative flex h-200 w-full flex-col overflow-hidden">
      <SettingsPage
        open
        onClose={noop}
        initialTab="projects"
        projects={PROJECTS}
        spaces={[]}
        startNamingSpace={false}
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
        cwd="/Users/maya/code/pennant"
        onOpenChat={noop}
      />
    </div>
  );
}
