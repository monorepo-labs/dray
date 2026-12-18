import { ArrowLeft, Check } from "lucide-react";
import { useState, type ReactNode } from "react";

import AgentIcon from "@/components/AgentIcon";
import {
  AgentsIcon,
  BoatIcon,
  BoltIcon,
  ChangelogIcon,
  ChatIcon,
  ClockIcon,
  CloudIcon,
  DownloadIcon,
  FlaskIcon,
  FolderIcon,
  GlobeIcon,
  InfoIcon,
  IntegrationsIcon,
  LaptopIcon,
  MicrophoneIcon,
  PaletteIcon,
  ServersIcon,
  SpacesIcon,
  ToggleIcon,
  VaultIcon,
} from "@/components/DrayIcons";
import AppShell from "@/components/layout/AppShell";
import WindowControls from "@/components/layout/WindowControls";
import AccountCard from "@/components/settings/AccountCard";
import { KindIcon } from "@/components/settings/ServerIcons";
import { CardRow, IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import TabButton from "@/components/TabButton";
import { Button } from "@/components/ui/button";
import type { Harness, ServerKind } from "@/types/events";

export const frame = { id: "Jo2Rj", title: "Settings › Import · machine list + onto", width: 1280, height: 800, of: "frame:session-import/today-settings", status: "final" };

type Project = { name: string; agents: { harness: Harness; count: number }[] };
type Machine = { id: string; name: string; kind: ServerKind | null; projects: Project[] };
const MACHINES: Machine[] = [
  {
    id: "local",
    name: "This Mac",
    kind: null,
    projects: [
      { name: "pennant", agents: [{ harness: "claude_code", count: 20 }, { harness: "codex", count: 6 }] },
      { name: "site", agents: [{ harness: "claude_code", count: 8 }] },
      { name: "invoice-pdf", agents: [{ harness: "codex", count: 2 }] },
    ],
  },
  {
    id: "vps",
    name: "vps-fdc50c31",
    kind: "linux",
    projects: [
      { name: "ledger-api", agents: [{ harness: "claude_code", count: 12 }, { harness: "pi", count: 3 }] },
      { name: "dunning", agents: [{ harness: "pi", count: 1 }, { harness: "codex", count: 4 }] },
      { name: "pennant", agents: [{ harness: "claude_code", count: 5 }] },
    ],
  },
  {
    id: "boat",
    name: "boat-dray",
    kind: "boat",
    projects: [
      { name: "site", agents: [{ harness: "claude_code", count: 3 }] },
      { name: "relay", agents: [{ harness: "claude_code", count: 4 }, { harness: "codex", count: 2 }] },
    ],
  },
];
const w = window as unknown as { __mirrorFixture?: Record<string, unknown> };
w.__mirrorFixture = {
  ...w.__mirrorFixture,
  invoke: { account_state: { user: { id: "u1", name: "Maya Kowalski", email: "maya@pennant.dev", username: "maya", githubLogin: "maya-k", image: null } } },
};

const sessionsOf = (p: Project) => p.agents.reduce((n, a) => n + a.count, 0);
const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const machineIcon = (m: Machine) => (m.kind ? <KindIcon kind={m.kind} /> : <LaptopIcon />);

const TABS = [
  { id: "servers", label: "Servers", icon: <ServersIcon className="size-3.5 shrink-0" /> },
  { id: "sandboxes", label: "Sandboxes", icon: <BoatIcon className="size-3.5 shrink-0" /> },
  { id: "projects", label: "Projects", icon: <FolderIcon className="size-3.5 shrink-0" /> },
  { id: "import", label: "Import", icon: <DownloadIcon className="size-3.5 shrink-0" /> },
  { id: "accounts", label: "Agents", icon: <AgentsIcon className="size-3.5 shrink-0" /> },
  { id: "cloud", label: "Cloud", icon: <CloudIcon className="size-3.5 shrink-0" /> },
  { id: "secrets", label: "Vault", icon: <VaultIcon className="size-3.5 shrink-0" /> },
  { id: "transcription", label: "Transcription", icon: <MicrophoneIcon className="size-3.5 shrink-0" /> },
  { id: "appearance", label: "Appearance", icon: <PaletteIcon className="size-3.5 shrink-0" /> },
  { id: "spaces", label: "Spaces", icon: <SpacesIcon className="size-3.5 shrink-0" /> },
  { id: "integrations", label: "Integrations", icon: <IntegrationsIcon className="size-3.5 shrink-0" /> },
  { id: "browser", label: "Browser", icon: <GlobeIcon className="size-3.5 shrink-0" /> },
  { id: "shortcuts", label: "Shortcuts", icon: <BoltIcon className="size-3.5 shrink-0" /> },
  { id: "island", label: "Island", icon: <ToggleIcon className="size-3.5 shrink-0" /> },
  { id: "labs", label: "Labs", icon: <FlaskIcon className="size-3.5 shrink-0" /> },
  { id: "composer", label: "Composer", icon: <ChatIcon className="size-3.5 shrink-0" /> },
  { id: "breaks", label: "Breaks", icon: <ClockIcon className="size-3.5 shrink-0" /> },
  { id: "changelog", label: "Changelog", icon: <ChangelogIcon className="size-3.5 shrink-0" /> },
  { id: "about", label: "About", icon: <InfoIcon className="size-3.5 shrink-0" /> },
];

/// Settings' own shell, as SettingsTabs draws it, with Import after Projects.
function Shell({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
  return (
    <AppShell
      tall
      header={
        <header className="relative flex h-(--titlebar-h) items-center justify-end px-3">
          <div className="absolute top-1/2 right-[calc(100%-15rem+0.5rem)] -translate-y-1/2">
            <Button variant="ghost" size="icon-sm" aria-label="Back" className="opacity-80">
              <ArrowLeft className="size-4" />
            </Button>
          </div>
          <WindowControls padded />
        </header>
      }
      sidebar={
        <aside className="flex min-h-0 w-60 shrink-0 flex-col overflow-y-auto px-2">
          <AccountCard />
          <div role="tablist" className="flex flex-col gap-px">
            {TABS.map(({ id, label, icon }) => (
              <TabButton key={id} role="tab" active={id === "import"} className="flex h-7 cursor-pointer items-center gap-1.5 px-1.5 text-left">
                {icon}
                {label}
              </TabButton>
            ))}
          </div>
        </aside>
      }
      footer={null}
    >
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex w-full max-w-160 flex-col gap-4 px-8 pt-2 pb-16 [&>*]:shrink-0">
          <div className="flex h-8 items-center gap-2">
            <h1 className="text-lg font-medium tracking-[-0.01em]">{title}</h1>
            {action}
          </div>
          {children}
        </div>
      </div>
    </AppShell>
  );
}


/// What a row's pick looks like without a switch: a filled check, or an empty ring.
function Pick({ on }: { on: boolean }) {
  return on ? (
    <span className="flex size-4 items-center justify-center rounded-full bg-foreground text-background">
      <Check className="size-2.5" strokeWidth={3.5} />
    </span>
  ) : (
    <span className="size-4 rounded-full shadow-[inset_0_0_0_1.5px_var(--input)]" />
  );
}

function MachineList({ picked, onPick, counts = true }: { picked: string; onPick: (id: string) => void; counts?: boolean }) {
  return (
    <SettingsCard>
      {MACHINES.map((m) => (
        <div key={m.id} role="radio" aria-checked={m.id === picked} onClick={() => onPick(m.id)} className="cursor-pointer">
          <CardRow
            icon={<IconTile dim={m.id !== picked}>{machineIcon(m)}</IconTile>}
            title={m.name}
            detail={counts ? `${plural(m.projects.length, "project")} · ${plural(m.projects.reduce((n, p) => n + sessionsOf(p), 0), "session")}` : undefined}
            dim={m.id !== picked}
          >
            <Pick on={m.id === picked} />
          </CardRow>
        </div>
      ))}
    </SettingsCard>
  );
}

function ProjectList({ machine, picked, onToggle }: { machine: Machine; picked: Set<string>; onToggle: (name: string) => void }) {
  return (
    <SettingsCard>
      {machine.projects.map((p) => (
        <div key={p.name} role="checkbox" aria-checked={picked.has(p.name)} onClick={() => onToggle(p.name)} className="cursor-pointer">
          <CardRow
            icon={<IconTile dim={!picked.has(p.name)}><FolderIcon /></IconTile>}
            title={p.name}
            detail={plural(sessionsOf(p), "session")}
            dim={!picked.has(p.name)}
          >
            <span className="flex items-center gap-2 text-muted-foreground [&>svg]:size-3.5">
              {p.agents.map((a) => (
                <AgentIcon key={a.harness} harness={a.harness} />
              ))}
            </span>
            <Pick on={picked.has(p.name)} />
          </CardRow>
        </div>
      ))}
    </SettingsCard>
  );
}

/// The machine picked, every one of its projects picked with it.
function usePicks() {
  const [from, setFrom] = useState("local");
  const machine = MACHINES.find((m) => m.id === from)!;
  const [picked, setPicked] = useState(() => new Set(machine.projects.map((p) => p.name)));
  const pickMachine = (id: string) => {
    setFrom(id);
    setPicked(new Set(MACHINES.find((m) => m.id === id)!.projects.map((p) => p.name)));
  };
  const toggle = (name: string) =>
    setPicked((was) => {
      const next = new Set(was);
      if (!next.delete(name)) next.add(name);
      return next;
    });
  const count = machine.projects.filter((p) => picked.has(p.name)).reduce((n, p) => n + sessionsOf(p), 0);
  return { from, machine, pickMachine, picked, toggle, count };
}

function ImportButton({ count }: { count: number }) {
  return (
    <Button size="sm" className="ml-auto" disabled={count === 0}>
      {count > 1 ? `Import ${count}` : "Import"}
    </Button>
  );
}

export default function SettingsOnto() {
  const { from, machine, pickMachine, picked, toggle, count } = usePicks();
  // Onto follows From until the reader moves it.
  const [onto, setOnto] = useState<string | null>(null);
  return (
    <div className="relative flex h-200 w-full flex-col overflow-hidden">
      <Shell title="Import" action={<ImportButton count={count} />}>
        <SettingsSection title="From">
          <MachineList picked={from} onPick={pickMachine} />
        </SettingsSection>
        <SettingsSection title="Projects">
          <ProjectList machine={machine} picked={picked} onToggle={toggle} />
        </SettingsSection>
        <SettingsSection title="Onto">
          <MachineList picked={onto ?? from} onPick={setOnto} counts={false} />
        </SettingsSection>
      </Shell>
    </div>
  );
}
