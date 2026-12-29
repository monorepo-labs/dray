// The running app around the feed: Dray's real shell and sidebar, with Feed
// added at the top of the strip.
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";

import AppShell from "@/components/layout/AppShell";
import Sidebar, { SettingsButton, SidebarToggle } from "@/components/Sidebar";
import { Button } from "@/components/ui/button";
import { Kbd, KbdGroup } from "@/components/ui/kbd";
import { TooltipProvider } from "@/components/ui/tooltip";
import type { BotEntry } from "@/lib/bots";
import { cn } from "@/lib/utils";
import type { SessionIndexItem } from "@/types/events";

import { BOTS, type BotId } from "./data";

const noop = () => {};
const later = async () => {};
const NOTHING: ReadonlySet<string> = new Set();
const PROJECT = "/Users/me/code/pennant";
const ago = (min: number) => new Date(Date.now() - min * 60_000).toISOString();
export const chatOf = (id: BotId) => `chat-${id}`;

const bots: BotEntry[] = (Object.keys(BOTS) as BotId[]).map((id, i) => {
  const { name, avatar, preview, ago: min } = BOTS[id];
  const path = `/Users/me/.dray/bots/${id}`;
  return {
    bot: { id, name, path, created: ago(9000 + i), avatar },
    session: { sessionId: chatOf(id), harness: "claude_code", title: name, cwd: path, projectPath: path, created: ago(9000 + i), modified: ago(min), status: "idle" } as SessionIndexItem,
    preview: { text: preview, replies: 0 },
  };
});

const tasks = (
  [
    ["signin-test", "Fix the flaky sign-in test", 6],
    ["upgrade", "Upgrade to Postgres 18", 3],
    ["footer", "Fix the invoice PDF footer", 140],
  ] as const
).map(
  ([sessionId, title, min]) =>
    ({ sessionId, harness: "claude_code", title, cwd: PROJECT, projectPath: PROJECT, created: ago(min + 60), modified: ago(min), status: "idle" }) as SessionIndexItem,
);

/// A post with a heart knocked out, in the strip's own filled style.
export function FeedIcon({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 16 16" fill="currentColor" aria-hidden className={className}>
      <path
        fillRule="evenodd"
        d="M5.25 1.5h5.5A3.75 3.75 0 0 1 14.5 5.25v3.5a3.75 3.75 0 0 1-3.75 3.75H8.6l-2.75 2.2a.7.7 0 0 1-1.1-.55V12.5A3.75 3.75 0 0 1 1.5 8.75v-3.5A3.75 3.75 0 0 1 5.25 1.5ZM8 5.1C7.3 3.95 4.9 4 4.9 6.05c0 1.7 1.9 2.95 3.1 3.85 1.2-.9 3.1-2.15 3.1-3.85C11.1 4 8.7 3.95 8 5.1Z"
      />
    </svg>
  );
}

/// The strip's row. Yellow is the app's "this is for you", so the number of
/// posts waiting wears it; with none, the row shows its keys as the others do.
export function FeedRow({ on, waiting, className }: { on?: boolean; waiting: number; className?: string }) {
  return (
    <Button
      variant="ghost"
      size="sm"
      data-active={on || undefined}
      className={cn(
        "w-full justify-start px-1.5 text-ui text-sidebar-foreground/80 hover:bg-sidebar-accent/50 hover:text-sidebar-foreground/80 dark:hover:bg-sidebar-accent/50 [&_svg]:opacity-80 [&_svg:not([class*='size-'])]:size-4",
        "data-[active]:bg-sidebar-accent data-[active]:text-sidebar-accent-foreground",
        className,
      )}
    >
      <FeedIcon />
      Feed
      {waiting > 0 ? (
        <span className="ml-auto pr-1 font-medium text-accent-command tabular-nums" aria-label={`${waiting} waiting for you`}>
          {waiting}
        </span>
      ) : (
        <KbdGroup className="ml-auto">
          <Kbd>⌘</Kbd>
          <Kbd>J</Kbd>
        </KbdGroup>
      )}
    </Button>
  );
}

/// The three window buttons, which macOS draws over the real app.
function Lights() {
  return (
    <span className="absolute top-3 left-[13px] flex gap-2" aria-hidden>
      {["#ff5f57", "#febc2e", "#28c840"].map((c) => (
        <span key={c} className="size-3 rounded-full" style={{ background: c }} />
      ))}
    </span>
  );
}

export default function Shell({
  on,
  waiting,
  asking = [],
  tabs,
  footer = null,
  children,
}: {
  /// What the main sheet holds: the feed, or one bot's chat.
  on: "feed" | BotId;
  waiting: number;
  /// Whose question or prompt is still open: a bot, or a task by id.
  asking?: string[];
  /// The titlebar's tabs, where the sheet is a chat.
  tabs?: ReactNode;
  footer?: ReactNode;
  children: ReactNode;
}) {
  const root = useRef<HTMLDivElement>(null);
  const [strip, setStrip] = useState<Element | null>(null);
  useLayoutEffect(() => setStrip(root.current?.querySelector("[data-rail-keep]") ?? null), []);

  return (
    <TooltipProvider>
      <div ref={root} className="h-[900px] w-[1440px] overflow-hidden bg-background text-foreground [&_[data-dev-badge]]:hidden">
        <AppShell
          tall={on === "feed"}
          sidebar={
            <Sidebar
              items={tasks}
              bots={bots}
              onOpenBot={noop}
              onNewBot={noop}
              onEditBot={noop}
              onDeleteBot={noop}
              search=""
              onSearchChange={noop}
              searchOpen={false}
              onSearchOpenChange={noop}
              statusBySession={{ upgrade: "in_progress" }}
              unreadWorking={NOTHING}
              askingSessions={new Set(asking.map((id) => (id in BOTS ? chatOf(id as BotId) : id)))}
              prFor={() => undefined}
              selectedSessionId={on === "feed" ? null : chatOf(on)}
              collapsed={false}
              onSelect={noop}
              groups={[]}
              onDropSession={noop}
              splitLearned
              onNewSession={noop}
              onOpenIssues={noop}
              issuesOpen={false}
              onOpenPulls={noop}
              pullsOpen={false}
              drafts={[]}
              draftsShown={false}
              onToggleDrafts={noop}
              openDraftId={null}
              onOpenDraft={noop}
              onDeleteDraft={noop}
              onSetFlags={later}
              onFork={later}
              onDelete={later}
              onDetach={later}
              onMarkUnread={noop}
              archivedShown={false}
              archivedRequested={false}
              onToggleArchived={noop}
              projects={[{ path: PROJECT, name: "pennant", space: null, remote: "github.com/acme/pennant", lastSelected: "2026-12-23T00:00:00Z" }]}
              space={null}
              spaces={[]}
              onSpaceChange={noop}
              projectFilter={null}
              onProjectFilterChange={noop}
              onStepProjectFilter={noop}
              onNewSessionInProject={noop}
              updateStatus={null}
              updateBlocked={false}
              updateManual="idle"
              onInstallUpdate={noop}
              onOpenSettings={noop}
            />
          }
          header={
            <header className="relative flex h-(--titlebar-h) items-center px-3 pl-(--traffic-lights-w)">
              <Lights />
              <SidebarToggle onToggle={noop} />
              <span className="absolute left-[202px]">
                <SettingsButton onOpen={noop} />
              </span>
              {tabs}
            </header>
          }
          footer={footer}
        >
          {children}
        </AppShell>
        {strip && createPortal(<FeedRow on={on === "feed"} waiting={waiting} className="order-first" />, strip)}
      </div>
    </TooltipProvider>
  );
}
