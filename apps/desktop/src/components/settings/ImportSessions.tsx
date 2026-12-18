import { Check, FolderPlus } from "lucide-react";
import { useEffect, useState } from "react";

import AgentIcon from "@/components/AgentIcon";
import { FolderIcon } from "@/components/DrayIcons";
import { CardRow, IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import Spinner from "@/components/ui/spinner";
import { Switch } from "@/components/ui/switch";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { sessionsIn, useImportSessions } from "@/lib/importSessions";
import { agentLabel } from "@/lib/model";
import type { ImportCount } from "@/types/events";

/// Settings › Projects' Import sessions (#2294): each folder holding sessions
/// from the reader's other agents, picked by a switch. A folder not yet a
/// project draws a folder with a plus, and is added by the import.
export default function ImportSessions() {
  const { projects, picked, toggle, run, busy, error } = useImportSessions();
  const [done, setDone] = useState(false);
  useEffect(() => {
    if (!done) return;
    const t = setTimeout(() => setDone(false), 2000);
    return () => clearTimeout(t);
  }, [done]);

  const count = projects ? sessionsIn(projects, picked) : 0;
  const start = async () => {
    const imported = await run();
    if (imported === null) return;
    setDone(true);
  };

  return (
    <SettingsSection
      className="mt-6"
      title="Import sessions"
      action={
        <Button size="sm" disabled={busy || count === 0} onClick={() => void start()} aria-label="Import">
          {busy ? <Spinner className="size-3.5" /> : done ? <Check className="size-3.5" /> : null}
          {count > 0 ? `Import ${count}` : "Import"}
        </Button>
      }
    >
      <SettingsCard>
        {projects === null && (
          <CardRow icon={<IconTile dim><FolderIcon /></IconTile>} title={<Spinner className="size-3.5" />} dim />
        )}
        {projects?.length === 0 && <CardRow icon={<IconTile dim><FolderIcon /></IconTile>} title="No sessions to import" dim />}
        {projects?.map((project) => (
          <CardRow
            key={project.path}
            icon={<IconTile>{project.attached ? <FolderIcon /> : <FolderPlus strokeWidth={1.75} />}</IconTile>}
            title={<span title={project.path}>{project.name}</span>}
            detail={<Agents agents={project.agents} />}
            dim={!picked.has(project.path)}
          >
            <Switch
              aria-label={project.name}
              checked={picked.has(project.path)}
              disabled={busy}
              onCheckedChange={() => toggle(project.path)}
            />
          </CardRow>
        ))}
      </SettingsCard>
      {error && <p className="px-1 pt-1 text-xs text-destructive">{error}</p>}
    </SettingsSection>
  );
}

/// Each agent's mark and how many of its sessions come in.
function Agents({ agents }: { agents: ImportCount[] }) {
  return (
    <span className="flex items-center gap-3">
      {agents.map((a) => (
        <Tooltip key={a.harness}>
          <TooltipTrigger asChild>
            <span className="flex items-center gap-1 tabular-nums">
              <AgentIcon harness={a.harness} className="size-3" />
              {a.count}
            </span>
          </TooltipTrigger>
          <TooltipContent>{agentLabel(a.harness)}</TooltipContent>
        </Tooltip>
      ))}
    </span>
  );
}
