import { mockConvertFileSrc, mockIPC } from "@tauri-apps/api/mocks";
import { lazy, Suspense, useEffect, useState } from "react";
import "streamdown/styles.css";

import { writeLocalStorage } from "@/hooks/useLocalStorage";
import type { AgentAvailability, Bot, BotPreview, Harness, Model, Project, SessionIndexItem, SessionStatus } from "@/types/events";

// The whole app in a frame: Tauri's IPC is mocked, as the demo pages do, and
// the app draws the Christmas scene itself, told that today is a holiday.

const ago = (min: number) => new Date(Date.now() - min * 60_000).toISOString();
const SITE = "/Users/you/code/dray";

const PROJECTS: Project[] = [{ path: SITE, name: "dray", space: null, lastSelected: ago(5) } as Project];

const BOTS: Bot[] = [
  { id: "dev", name: "Developer", path: "/Users/you/.dray/bots/dev", created: ago(9000), avatar: { shape: "round", hue: 250, colour: "blue" } },
  { id: "marketer", name: "Marketer", path: "/Users/you/.dray/bots/marketer", created: ago(9000), avatar: { shape: "cloud", hue: 80, colour: "amber" } },
  { id: "ceo", name: "CEO", path: "/Users/you/.dray/bots/ceo", created: ago(9000), avatar: { shape: "boxy", hue: 295, colour: "purple" } },
];

const item = (n: number, title: string, cwd: string, modified: string, status: SessionStatus = "idle") =>
  ({
    sessionId: `01a1d000-0000-7000-8000-00000000000${n}`,
    harness: "claude_code",
    cwd,
    projectPath: cwd,
    branch: null,
    worktreeName: null,
    worktreeRemoved: false,
    inPlace: false,
    title,
    titleLocked: false,
    model: "opus",
    effort: null,
    permissionMode: "auto",
    fast: false,
    status,
    forkFrom: null,
    threadId: null,
    issues: [],
    parentSessionId: null,
    created: modified,
    modified,
    archived: false,
    pinned: false,
    hidden: false,
    aside: false,
    continueOff: false,
  }) as SessionIndexItem;

const ITEMS = [
  item(1, "Developer", BOTS[0].path, ago(2)),
  item(2, "Marketer", BOTS[1].path, ago(26)),
  item(3, "CEO", BOTS[2].path, ago(64)),
  item(4, "Reconnect after the Mac wakes", SITE, ago(5), "in_progress"),
  item(5, "Faster first paint on the pulls page", SITE, ago(40)),
  item(6, "Add dark mode to the docs", SITE, ago(300)),
];

const PREVIEWS: Record<string, BotPreview> = {
  [ITEMS[0].sessionId]: { text: "Merged both. Nothing else needs you today.", replies: 0 } as BotPreview,
  [ITEMS[1].sessionId]: { text: "The holiday post is scheduled for the 24th.", replies: 0 } as BotPreview,
  [ITEMS[2].sessionId]: { text: "December summary is in your notes.", replies: 0 } as BotPreview,
};

const MODELS = [
  {
    id: "opus",
    label: "Opus 5.6",
    efforts: ["low", "medium", "high", "xhigh", "max"],
    defaultEffort: "high",
    arg: "opus",
    provider: "anthropic",
    acceptsImages: true,
    secondary: false,
    supportsFast: true,
  },
] as Model[];

const AGENTS: [Harness, string][] = [
  ["claude_code", "Claude Code"],
  ["codex", "Codex"],
];

function answer(cmd: string, args: Record<string, unknown>): unknown {
  switch (cmd) {
    case "list_projects":
      return PROJECTS;
    case "list_bots":
      return BOTS;
    case "bot_previews":
      return Object.fromEntries(((args.sessionIds as string[]) ?? []).flatMap((id) => (PREVIEWS[id] ? [[id, PREVIEWS[id]]] : [])));
    case "list_session_index_items":
      return ITEMS;
    case "list_models":
      return MODELS;
    case "agent_availability":
      return AGENTS.map(
        ([harness, label]) =>
          ({ harness, label, available: true, reason: "", installCommand: null, docsUrl: null, loginCommand: "", loginHint: null, acp: null }) as AgentAvailability,
      );
    case "list_branches":
      return { current: "main", branches: ["main"], defaultBase: "main", dirty: 0 };
    case "get_session_by_id":
    case "get_session_page": {
      const item = ITEMS.find((i) => i.sessionId === (args.sessionId ?? args.id));
      return item ? { ...item, events: [], olderBefore: null, lite: false } : null;
    }
    case "send_msg":
      return { snapshot: null, queued: null, issues: [] };
    case "list_servers":
    case "list_drafts":
    case "list_slash_commands":
    case "check_agent_updates":
    case "browser_tabs":
    case "list_open_apps":
    case "list_subagents":
    case "open_questions":
      return [];
    case "server_caches":
      return {};
    case "get_integrations":
      return { linear: null, github: null };
    case "set_app_selection":
    case "reconnect_servers":
    case "warm_file_index":
    case "prewarm_session":
    case "drop_prewarm":
    case "cancel_transcription":
    case "terminal_events":
    case "session_index_item":
      return null;
    default:
      throw `frame: nothing stubbed for ${cmd}`;
  }
}

mockConvertFileSrc("macos");
mockIPC(
  async (cmd, args) => {
    const a = (args ?? {}) as { cmd?: string; args?: Record<string, unknown> };
    return cmd === "server_invoke" ? answer(a.cmd!, a.args ?? {}) : answer(cmd, a as Record<string, unknown>);
  },
  { shouldMockEvents: true },
);

// No What's new card over the sidebar.
localStorage.setItem("ade.changelogSeen", JSON.stringify("99.0.0"));

// After the mock: the app's modules reach for Tauri as they load.
const App = lazy(() => import("@/App"));
const Tips = lazy(() => import("@/components/ui/tooltip").then((m) => ({ default: m.TooltipProvider })));

const press = (name: string) =>
  Array.from(document.querySelectorAll<HTMLButtonElement>("button")).find((b) => (b.ariaLabel ?? b.textContent ?? "").startsWith(name))?.click();

/// What the frame opens on: the scene, the snowflake with its tooltip up, or
/// the switch in Settings.
type View = "scene" | "button" | "setting";

/// Dray's own window on the new-task page in the holidays, on or `off`.
/// `alive` has the scene that plays, rests and answers the cursor.
export default function DrayAtChristmas({ view, off = false, alive = false }: { view: View; off?: boolean; alive?: boolean }) {
  // Before `App` is fetched, which reads both as it loads.
  useState(() => {
    writeLocalStorage("dray.pretendHoliday", true);
    writeLocalStorage("dray.holidayMode", !off);
    if (alive) document.documentElement.dataset.holiday = "alive";
  });

  useEffect(() => {
    let tries = 0;
    const id = setInterval(() => {
      if (tries++ > 100) return clearInterval(id);
      const toggle = document.querySelector<HTMLButtonElement>("[data-holiday-toggle]");
      // The app opens on the first bot's chat.
      if (!toggle) return press("New Task");
      if (view === "setting") {
        const tab = Array.from(document.querySelectorAll<HTMLButtonElement>('[role="tab"]')).find((t) => t.textContent === "Appearance");
        if (!tab) return press("Settings");
        tab.click();
      }
      // Focus is what opens a tooltip nobody is pointing at.
      if (view === "button") toggle.focus();
      clearInterval(id);
    }, 80);
    return () => clearInterval(id);
  }, [view]);

  return (
    <div className="h-screen w-screen overflow-hidden bg-background [&_[data-dev-badge]]:hidden">
      <Suspense fallback={null}>
        <Tips>
          <App />
        </Tips>
      </Suspense>
    </div>
  );
}
