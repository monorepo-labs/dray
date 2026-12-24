import { Check } from "lucide-react";
import { useEffect, useState, type KeyboardEvent, type Ref } from "react";

import AgentIcon from "@/components/AgentIcon";
import { FolderIcon, LaptopIcon } from "@/components/DrayIcons";
import { useRovingGroup } from "@/components/ThemeSwatches";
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
  const { machines, refreshing, rescan } = useImportMachines(onto ?? from);
  // A machine that went away takes its pick with it.
  const fromHere = machines.some((m) => m.id === from) ? from : LOCAL;
  const ontoHere = onto && machines.some((m) => m.id === onto) ? onto : fromHere;
  const { projects, picked, toggle, run, busy, scanning, error, missing } = useImportSessions(fromHere, ontoHere);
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
      <SettingsSection title="From" action={refreshing && machines.every((m) => m.found !== null) && <Refreshing />}>
        <MachineList label="From" machines={machines} picked={fromHere} onPick={busy ? undefined : setFrom} counts />
      </SettingsSection>
      <SettingsSection title="Projects" action={scanning && projects !== null && <Refreshing />}>
        <SettingsCard className="overflow-hidden">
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
        <MachineList label="Onto" machines={machines} picked={ontoHere} onPick={busy ? undefined : setOnto} />
      </SettingsSection>
    </>
  );
}

function MachineList({
  label,
  machines,
  picked,
  onPick,
  counts = false,
}: {
  label: string;
  machines: ImportMachine[];
  picked: ServerId;
  onPick?: (id: ServerId) => void;
  counts?: boolean;
}) {
  const index = machines.findIndex((m) => m.id === picked);
  const { refs, onKeyDown } = useRovingGroup(machines.length, index, (next) => onPick?.(machines[next].id));
  return (
    <div role="radiogroup" aria-label={label} onKeyDown={onPick && onKeyDown}>
      <SettingsCard className="overflow-hidden">
        {machines.map((m, i) => {
          const on = m.id === picked;
          return (
            <Pickable
              key={m.id}
              ref={(el) => {
                refs.current[i] = el;
              }}
              role="radio"
              tabIndex={on ? 0 : -1}
              on={on}
              onPick={onPick && (() => onPick(m.id))}
            >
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
    </div>
  );
}

/// A kept list on screen while a fresh scan runs behind it.
function Refreshing() {
  return <Spinner className="mr-1 size-3.5" />;
}

function Found({ found }: { found: ImportMachine["found"] }) {
  if (found === null) return <Spinner className="size-3" />;
  if (found === "old") return "Needs update";
  if (found.sessions === 0) return "No sessions";
  return `${plural(found.projects, "project")} · ${plural(found.sessions, "session")}`;
}

/// A row picked by clicking it, or Space and Enter on it. Flat, like any
/// card row: keyboard focus tints it, and the card clips the tint at its ends.
function Pickable({
  ref,
  role,
  tabIndex = 0,
  on,
  onPick,
  children,
}: {
  ref?: Ref<HTMLDivElement>;
  role: "radio" | "checkbox";
  tabIndex?: number;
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
      ref={ref}
      role={role}
      aria-checked={on}
      aria-disabled={!onPick}
      tabIndex={tabIndex}
      onClick={onPick}
      // WebKit counts a click's focus as focus-visible, so a clicked row kept
      // the keyboard tint; a click picks without focusing.
      onMouseDown={(e) => e.preventDefault()}
      onKeyDown={key}
      className="cursor-pointer outline-none focus-visible:bg-(--veil-raised) aria-disabled:cursor-default"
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
