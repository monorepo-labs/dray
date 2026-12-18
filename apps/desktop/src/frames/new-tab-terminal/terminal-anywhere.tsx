import { BOT, BOT_NAME, TASKS } from "./_ipc";

import BrowserPane from "@/components/browser/BrowserPane";
import { Sheet } from "@/components/layout/AppShell";
import ViewTabs from "@/components/layout/ViewTabs";
import { setPendingTab } from "@/lib/browser";
import type { SessionIndexItem } from "@/types/events";

export const frame = { id: "5vVYJ", title: "Today", width: 960 };

// A bot's row with two task tabs open, one on another machine, and a new tab
// lit: the real header row and the real browser pane, as the app draws them.
const INDEX = TASKS.map(
  (t) =>
    ({
      sessionId: t.sessionId,
      title: t.title,
      status: t.working ? "in_progress" : "idle",
      projectPath: t.machine === "local" ? "/Users/me/dray" : `dray://${t.machine}/home/me/dray`,
    }) as SessionIndexItem,
);
setPendingTab(BOT, true);

export default function Today() {
  return (
    <div className="flex h-160 flex-col bg-surface-frame text-ui text-foreground">
      <header className="flex h-9 shrink-0 items-stretch px-2">
        <ViewTabs
          sessionId={BOT}
          title={BOT_NAME}
          tab="browser"
          onChange={() => {}}
          tasks={{ items: TASKS, lit: null, onPick: () => {}, onClose: () => {}, onReopen: () => {} }}
        />
      </header>
      <div className="flex min-h-0 flex-1 px-2 pb-2">
        <Sheet className="flex-1" data-main-sheet="">
          <BrowserPane sessionId={BOT} active tasks={INDEX} />
        </Sheet>
      </div>
    </div>
  );
}
