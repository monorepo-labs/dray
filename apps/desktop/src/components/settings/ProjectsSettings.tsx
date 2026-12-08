import { Check, ChevronDown } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";

import { BoatIcon, FolderIcon } from "@/components/DrayIcons";
import { useOwnSettingsTitle } from "@/components/settings/headerAction";
import { KindIcon, LaptopIcon } from "@/components/settings/ServerIcons";
import { CardRow, IconTile, SettingsCard } from "@/components/settings/SettingsCard";
import { ServerUpdateLine } from "@/components/ServerUpdateLine";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { boatApi } from "@/lib/byoBoat";
import { githubSlug } from "@/lib/cloud";
import { serverName, useServers } from "@/lib/servers";
import { olderThan, SINCE } from "@/lib/serverUpdate";
import { LOCAL, serverOfPath, type ServerId } from "@/lib/transport";
import type { Project } from "@/types/events";

/// `runsOn`'s word for a fresh sandbox on the reader's Boat (`RUNS_ON_BOAT`).
const BOAT = "boat";

/// Settings › Projects (#1861): where each project's bot tasks start. The
/// composer and the phone keep their own last pick.
export default function ProjectsSettings({
  projects,
  onSetRunsOn,
}: {
  projects: Project[];
  onSetRunsOn: (path: string, runsOn: string | null) => void;
}) {
  useOwnSettingsTitle(true);
  const servers = useServers();
  const machines = servers.filter((s) => s.id !== LOCAL && !s.cloud && !s.via);
  const boats = useBoatServers(projects);
  // A machine whose release predates bot tasks there is asked to update.
  const old = (id: string | null) => olderThan(machines.find((m) => m.id === id), SINCE.botTasks);

  return (
    <>
      <div className="flex h-8 items-center">
        <h1 className="text-lg font-medium tracking-[-0.01em]">Projects</h1>
      </div>
      <SettingsCard>
        {projects.length === 0 ? (
          <CardRow icon={<IconTile dim><FolderIcon /></IconTile>} title="No projects" dim />
        ) : (
          projects.map((project) => {
            const server = serverOfPath(project.path);
            // A machine's id is its own server's, so only This Mac's list
            // is known here.
            const options: { id: string | null; label: string; icon: ReactNode }[] = [
              { id: null, label: serverName(server), icon: <ServerGlyph server={server} /> },
              ...(server === LOCAL ? machines.map((m) => ({ id: m.id, label: m.name, icon: <KindIcon kind={m.kind} /> })) : []),
              ...(boats.has(server) || project.runsOn === BOAT ? [{ id: BOAT, label: "Boat", icon: <BoatIcon /> }] : []),
            ];
            const picked = options.find((o) => o.id === (project.runsOn ?? null)) ?? {
              id: project.runsOn ?? null,
              label: project.runsOn ?? serverName(server),
              icon: <ServerGlyph server={server} />,
            };
            return (
              <CardRow
                key={project.path}
                icon={<IconTile><FolderIcon /></IconTile>}
                title={project.name}
                detail={githubSlug(project.remote) ?? undefined}
                below={project.runsOn && old(project.runsOn) ? <ServerUpdateLine server={project.runsOn} /> : undefined}
              >
                <span className="shrink-0 text-xs text-muted-foreground">Bot tasks</span>
                <DropdownMenu>
                  <DropdownMenuTrigger asChild>
                    <Button variant="outline" size="sm" className="[&>svg]:size-3.5">
                      {picked.icon}
                      {picked.label}
                      <ChevronDown className="size-3!" strokeWidth={2.2} />
                    </Button>
                  </DropdownMenuTrigger>
                  <DropdownMenuContent align="end" className="w-56">
                    {options.map((o) => (
                      <DropdownMenuItem
                        key={o.id ?? "here"}
                        className="gap-2 text-ui [&>svg]:size-3.5 [&>svg:first-child]:text-muted-foreground"
                        onSelect={() => o.id !== (project.runsOn ?? null) && onSetRunsOn(project.path, o.id)}
                      >
                        {o.icon}
                        <span className="flex-1">{o.label}</span>
                        {old(o.id) && <span className="text-xs whitespace-nowrap text-muted-foreground">Needs update</span>}
                        {o.id === picked.id && <Check className="size-3.5" />}
                      </DropdownMenuItem>
                    ))}
                  </DropdownMenuContent>
                </DropdownMenu>
              </CardRow>
            );
          })
        )}
      </SettingsCard>
    </>
  );
}

function ServerGlyph({ server }: { server: ServerId }) {
  const kind = useServers().find((s) => s.id === server)?.kind;
  return server === LOCAL ? <LaptopIcon /> : <KindIcon kind={kind} />;
}

/// The servers among the projects' own holding a Boat key, which are the ones
/// whose bots can start a task on Boat.
function useBoatServers(projects: Project[]): Set<ServerId> {
  const [boats, setBoats] = useState<Set<ServerId>>(new Set());
  const ids = [...new Set(projects.map((p) => serverOfPath(p.path)))].sort().join("\n");
  useEffect(() => {
    let live = true;
    const list = ids ? ids.split("\n") : [];
    void Promise.all(list.map((id) => boatApi.account(id).then((a) => (a.connected ? id : null), () => null))).then((found) => {
      if (live) setBoats(new Set(found.filter((id): id is string => !!id)));
    });
    return () => {
      live = false;
    };
  }, [ids]);
  return boats;
}
