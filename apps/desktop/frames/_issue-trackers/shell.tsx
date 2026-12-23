import type { ReactNode } from "react";
import { ArrowLeft } from "lucide-react";

import {
  AgentsIcon,
  BoatIcon,
  BoltIcon,
  ChatIcon,
  ClockIcon,
  FolderIcon,
  GlobeIcon,
  InfoIcon,
  IntegrationsIcon,
  MicrophoneIcon,
  PaletteIcon,
  ServersIcon,
  SpacesIcon,
  VaultIcon,
} from "@/components/DrayIcons";
import AppShell from "@/components/layout/AppShell";
import Sidebar, { SettingsButton, SidebarToggle } from "@/components/Sidebar";
import TabButton from "@/components/TabButton";
import { Button } from "@/components/ui/button";
import { TooltipProvider } from "@/components/ui/tooltip";
import type { SessionIndexItem } from "@/types/events";

import { NOW } from "./data";

const noop = () => {};
const later = async () => {};
const NOTHING: ReadonlySet<string> = new Set();

const PROJECT = "/Users/maya/code/storefront";
const TASKS: SessionIndexItem[] = [
  ["t1", "Fix the coupon total at checkout", 12],
  ["t2", "Safari sign-out after a tab restore", 95],
  ["t3", "Move receipts to the new templates", 300],
].map(([id, title, min]) => ({
  sessionId: id,
  harness: "claude_code",
  title,
  cwd: PROJECT,
  projectPath: PROJECT,
  created: new Date(NOW - Number(min) * 60_000).toISOString(),
  modified: new Date(NOW - Number(min) * 60_000).toISOString(),
  status: "idle",
})) as SessionIndexItem[];

function Lights() {
  return (
    <span className="absolute top-3 left-[13px] flex gap-2" aria-hidden>
      {["#ff5f57", "#febc2e", "#28c840"].map((c) => (
        <span key={c} className="size-3 rounded-full" style={{ background: c }} />
      ))}
    </span>
  );
}

function Window({ children }: { children: ReactNode }) {
  return (
    <TooltipProvider>
      <div className="h-[800px] w-full overflow-hidden bg-background text-foreground [&_[data-dev-badge]]:hidden">{children}</div>
    </TooltipProvider>
  );
}

/// Dray's window with the Issues page up, and an opened issue beside it.
export function IssuesWindow({ panel, children }: { panel?: ReactNode; children: ReactNode }) {
  return (
    <Window>
      <AppShell
        tall
        panel={panel}
        panelOpen={!!panel}
        sidebar={
          <Sidebar
            items={TASKS}
            search=""
            onSearchChange={noop}
            searchOpen={false}
            onSearchOpenChange={noop}
            statusBySession={{ t1: "in_progress" }}
            unreadWorking={NOTHING}
            askingSessions={new Set()}
            prFor={() => undefined}
            selectedSessionId={null}
            collapsed={false}
            onSelect={noop}
            groups={[]}
            onDropSession={noop}
            splitLearned
            onNewSession={noop}
            onOpenIssues={noop}
            issuesOpen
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
            projects={[{ path: PROJECT, name: "storefront", space: null, remote: "github.com/pennant/storefront", lastSelected: "2026-12-23T00:00:00Z" }]}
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
          </header>
        }
        footer={null}
      >
        {children}
      </AppShell>
    </Window>
  );
}

const TABS = [
  ["Servers", ServersIcon],
  ["Sandboxes", BoatIcon],
  ["Projects", FolderIcon],
  ["Agents", AgentsIcon],
  ["Vault", VaultIcon],
  ["Transcription", MicrophoneIcon],
  ["Appearance", PaletteIcon],
  ["Spaces", SpacesIcon],
  ["Integrations", IntegrationsIcon],
  ["Browser", GlobeIcon],
  ["Shortcuts", BoltIcon],
  ["Composer", ChatIcon],
  ["Breaks", ClockIcon],
  ["About", InfoIcon],
] as const;

/// Settings on its Integrations tab, in the shell and column `SettingsTabs` draws.
export function SettingsWindow({ children }: { children: ReactNode }) {
  return (
    <Window>
      <AppShell
        tall
        header={
          <header className="relative flex h-(--titlebar-h) items-center px-3">
            <Lights />
            <span className="absolute left-[204px]">
              <Button variant="ghost" size="icon-sm" aria-label="Back">
                <ArrowLeft className="size-4" />
              </Button>
            </span>
          </header>
        }
        sidebar={
          <aside className="flex min-h-0 w-60 shrink-0 flex-col gap-px px-2">
            {TABS.map(([label, Icon]) => (
              <TabButton key={label} active={label === "Integrations"} className="flex h-7 items-center gap-1.5 px-1.5 text-left">
                <Icon className="size-3.5 shrink-0" />
                {label}
              </TabButton>
            ))}
          </aside>
        }
        footer={null}
      >
        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="mx-auto flex w-full max-w-160 flex-col gap-4 px-8 pt-2 pb-16 [&>*]:shrink-0">
            <h1 className="flex h-8 items-center text-lg font-medium tracking-[-0.01em]">Integrations</h1>
            {children}
          </div>
        </div>
      </AppShell>
    </Window>
  );
}

/// Several states of one thing side by side, each under what it is.
export function Board({ children }: { children: ReactNode }) {
  return (
    <TooltipProvider>
      <main className="flex min-h-full flex-wrap items-start gap-10 bg-background p-10 text-foreground">{children}</main>
    </TooltipProvider>
  );
}

export function Shot({ caption, className = "w-100", children }: { caption: string; className?: string; children: ReactNode }) {
  return (
    <div className={`flex flex-col gap-3 ${className}`}>
      <p className="text-ui font-medium text-muted-foreground">{caption}</p>
      {children}
    </div>
  );
}
