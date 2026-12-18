import { Check } from "lucide-react";
import { useEffect, useState, type KeyboardEvent } from "react";

import AgentIcon from "@/components/AgentIcon";
import { FolderIcon, LaptopIcon } from "@/components/DrayIcons";
import SettingsHeaderAction from "@/components/settings/headerAction";
import { KindIcon } from "@/components/settings/ServerIcons";
import { CardRow, IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import Spinner from "@/components/ui/spinner";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { plural, sessionsIn, useImportMachines, useImportSessions, type ImportMachine } from "@/lib/importSessions";
import { agentLabel } from "@/lib/model";
import { LOCAL, type ServerId } from "@/lib/transport";

/// Settings › Import (#2294): sessions from the reader's other agents, from
/// any connected machine onto any other. Onto follows From until picked.
export default function ImportSettings() {
  const [from, setFrom] = useState<ServerId>(LOCAL);
  const [onto, setOnto] = useState<ServerId | null>(null);
  const { machines, rescan } = useImportMachines(onto ?? from);
  // A machine that went away takes its pick with it.
  const fromHere = machines.some((m) => m.id === from) ? from : LOCAL;
  const ontoHere = onto && machines.some((m) => m.id === onto) ? onto : fromHere;
  const { projects, picked, toggle, run, busy, error, missing } = useImportSessions(fromHere, ontoHere);
  const [done, setDone] = useState(false);
  useEffect(() => {
    if (!done) return;
    const t = setTimeout(() => setDone(false), 2000);
    return () => clearTimeout(t);
  }, [done]);

  const count = projects ? sessionsIn(projects, picked) : 0;
  const start = async () => {
    if ((await run()) === null) return;
    setDone(true);
    rescan();
  };
  const ontoName = machines.find((m) => m.id === ontoHere)?.name;

  return (
    <>
      <SettingsHeaderAction>
        <Button size="sm" className="ml-auto" disabled={busy || count === 0} onClick={() => void start()} aria-label="Import">
          {busy ? <Spinner className="size-3.5" /> : done ? <Check className="size-3.5" /> : null}
          {count > 1 ? `Import ${count}` : "Import"}
        </Button>
      </SettingsHeaderAction>
      <SettingsSection title="From">
        <MachineList machines={machines} picked={fromHere} onPick={busy ? undefined : setFrom} counts />
      </SettingsSection>
      <SettingsSection title="Projects">
        <SettingsCard>
          {projects === null && <CardRow icon={<IconTile dim><FolderIcon /></IconTile>} title={<Spinner className="size-3.5" />} dim />}
          {projects?.length === 0 && <CardRow icon={<IconTile dim><FolderIcon /></IconTile>} title="No sessions to import" dim />}
          {projects?.map((p) => {
            const on = picked.has(p.path);
            return (
              <Pickable key={p.path} role="checkbox" on={on} onPick={busy ? undefined : () => toggle(p.path)}>
                <CardRow
                  icon={<IconTile dim={!on}><FolderIcon /></IconTile>}
                  title={<span title={p.path}>{p.name}</span>}
                  detail={plural(p.agents.reduce((n, a) => n + a.count, 0), "session")}
                  dim={!on}
                >
                  <span className="flex items-center gap-2 text-muted-foreground [&_svg]:size-3.5">
                    {p.agents.map((a) => (
                      <Tooltip key={a.harness}>
                        <TooltipTrigger asChild>
                          <span className="flex">
                            <AgentIcon harness={a.harness} />
                          </span>
                        </TooltipTrigger>
                        <TooltipContent>{`${agentLabel(a.harness)} · ${a.count}`}</TooltipContent>
                      </Tooltip>
                    ))}
                  </span>
                  <Pick on={on} />
                </CardRow>
              </Pickable>
            );
          })}
        </SettingsCard>
        {missing.length > 0 && ontoName && (
          <p className="px-1 pt-1 text-xs text-muted-foreground">{`Not on ${ontoName}: ${missing.join(", ")}`}</p>
        )}
        {error && <p className="px-1 pt-1 text-xs text-destructive">{error}</p>}
      </SettingsSection>
      <SettingsSection title="Onto">
        <MachineList machines={machines} picked={ontoHere} onPick={busy ? undefined : setOnto} />
      </SettingsSection>
    </>
  );
}

function MachineList({
  machines,
  picked,
  onPick,
  counts = false,
}: {
  machines: ImportMachine[];
  picked: ServerId;
  onPick?: (id: ServerId) => void;
  counts?: boolean;
}) {
  return (
    <SettingsCard>
      {machines.map((m) => {
        const on = m.id === picked;
        return (
          <Pickable key={m.id} role="radio" on={on} onPick={onPick && (() => onPick(m.id))}>
            <CardRow
              icon={<IconTile dim={!on}>{m.id === LOCAL ? <LaptopIcon /> : <KindIcon kind={m.kind ?? undefined} />}</IconTile>}
              title={m.name}
              detail={counts ? <Found found={m.found} /> : undefined}
              dim={!on}
            >
              <Pick on={on} />
            </CardRow>
          </Pickable>
        );
      })}
    </SettingsCard>
  );
}

function Found({ found }: { found: ImportMachine["found"] }) {
  if (found === null) return <Spinner className="size-3" />;
  if (found === "old") return "Needs update";
  if (found.sessions === 0) return "No sessions";
  return `${plural(found.projects, "project")} · ${plural(found.sessions, "session")}`;
}

/// A row picked by clicking it, or Space and Enter on it.
function Pickable({
  role,
  on,
  onPick,
  children,
}: {
  role: "radio" | "checkbox";
  on: boolean;
  onPick?: () => void;
  children: React.ReactNode;
}) {
  const key = (e: KeyboardEvent) => {
    if (e.key !== " " && e.key !== "Enter") return;
    e.preventDefault();
    onPick?.();
  };
  return (
    <div
      role={role}
      aria-checked={on}
      aria-disabled={!onPick}
      tabIndex={0}
      onClick={onPick}
      onKeyDown={key}
      className="cursor-pointer rounded-[inherit] outline-none focus-visible:ring-2 focus-visible:ring-ring/50 aria-disabled:cursor-default"
    >
      {children}
    </div>
  );
}

/// A pick without a switch: a filled check, or an empty ring.
function Pick({ on }: { on: boolean }) {
  return on ? (
    <span className="flex size-4 items-center justify-center rounded-full bg-foreground text-background">
      <Check className="size-2.5" strokeWidth={3.5} />
    </span>
  ) : (
    <span className="size-4 rounded-full shadow-[inset_0_0_0_1.5px_var(--input)]" />
  );
}
