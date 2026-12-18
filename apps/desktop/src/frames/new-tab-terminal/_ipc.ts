import { mockIPC } from "@tauri-apps/api/mocks";

// The app's backend as these frames need it: a bot (`bot-dray`) whose task
// "Fix sidebar drag" runs a dev server, two other machines connected, and a
// little browsing history. Everything else answers nothing.
export const BOT = "bot-dray";
export const BOT_NAME = "Dray Bot";
export const MACHINES = ["boat-dray", "linux-box"];
export const TASKS = [
  { sessionId: "task-sidebar-drag", title: "Fix sidebar drag", working: true, machine: "local" },
  { sessionId: "task-island-sound", title: "Island send sound", working: false, machine: "boat-dray" },
];

const server = (id: string) => ({
  id,
  name: id,
  named: false,
  url: `ws://${id}:7317`,
  ssh: null,
  on: true,
  status: "connected",
  stage: null,
  error: null,
  fix: null,
  release: null,
  beta: false,
});

const now = Date.now();
const LISTS: Record<string, unknown> = {
  chromium_status: { state: "ready", version: "140.0.7339.0", sizeBytes: 0 },
  list_servers: MACHINES.map(server),
  machine_name: "MacBook Pro",
  browser_tabs: [],
  browser_history: [
    { url: "http://localhost:1420/", title: "Dray", favicon: "", visits: 4, last: now - 60_000 },
    { url: "https://drayhq.com/docs/terminal", title: "Terminal · Dray docs", favicon: "", visits: 2, last: now - 3_600_000 },
  ],
};

function answer(cmd: string, args: Record<string, unknown>): unknown {
  if (cmd === "list_local_servers") {
    return args.sessionId === TASKS[0].sessionId ? [{ port: 1420, process: "vite", mine: false, share: null }] : [];
  }
  return LISTS[cmd] ?? null;
}

mockIPC(
  (cmd, payload) => {
    const args = (payload ?? {}) as Record<string, unknown>;
    if (cmd === "server_invoke") return answer(args.cmd as string, (args.args ?? {}) as Record<string, unknown>);
    return answer(cmd, args);
  },
  { shouldMockEvents: true },
);
