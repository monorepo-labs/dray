import { CloudIcon } from "@/components/DrayIcons";
import ServerFilledIcon from "@/components/icons/ServerFilledIcon";
import ShortcutKeys from "@/components/ShortcutKeys";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { Check, Cpu, MemoryStick } from "lucide-react";
import { useState } from "react";

import { cloudPicked, cloudSizeFor, githubSlug, setCloudPick, setCloudSize, useCloudPicks, useCloudSize } from "@/lib/cloud";
import { chosenOrg, cloudOpen, type CloudOrg, orgForRepo, useCloudAccount } from "@/lib/cloudAccount";
import { basename } from "@/lib/format";
import { checkoutsOf, nextCheckout, projectKey, soleServer } from "@/lib/projectGroups";
import { cloudServer, serverConnected, serverName, useServers } from "@/lib/servers";
import { displayPath, LOCAL, serverOfPath } from "@/lib/transport";
import type { Project } from "@/types/events";

/// The Cloud entry's radio value, which no path can be.
const CLOUD = "cloud:";


/// This Mac's mark, from Paper's machine menu (v2 · 1).
function LaptopIcon({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden className={className}>
      <mask id="laptop-dot">
        <rect width="24" height="24" fill="#fff" />
        <circle cx="6" cy="12.5" r="1" fill="#000" />
      </mask>
      <rect x="2" y="8" width="20" height="9" rx="3" mask="url(#laptop-dot)" />
      <rect x="6" y="18.5" width="12" height="1.5" rx="0.75" />
    </svg>
  );
}

const machineIcon = (server: string, className = "size-3.5 shrink-0") =>
  server === LOCAL ? <LaptopIcon className={className} /> : <ServerFilledIcon className={className} />;

/// Plan hours left this period, as the Cloud entry says them.
function hoursLeft(org: CloudOrg): number | null {
  const plan = org.plan;
  if (!plan?.centsPerHour) return null;
  const used = org.usage.reduce((sum, d) => sum + d.seconds, 0) / 3600;
  return Math.max(0, Math.round(plan.includedCents / plan.centsPerHour - used));
}

/// Where a new task runs, among the picked project's checkouts. A project only
/// on This Mac draws nothing, since no name is what says local. One checkout on
/// a server is named and disabled: worth saying, with nothing to choose.
///
/// Dray Cloud leads the list on a GitHub project one of the reader's orgs
/// holds, with This Mac named beside it: a task there gets a machine of its
/// own on send, so no checkout is picked. Its org has to be on a plan, and a
/// repo two orgs claim waits on the reader's pick, which has no design yet.
/// A machine of a task already on Cloud is never listed: each is one task's.
export default function MachineSelector({
  projects,
  value,
  onSelect,
}: {
  projects: Project[];
  value: string | null;
  onSelect: (path: string) => void;
}) {
  useServers();
  useCloudPicks();
  useCloudSize();
  const [menuOpen, setMenuOpen] = useState(false);
  const all = value ? checkoutsOf(projects, value) : [];
  const current = all.find((p) => p.path === value);
  const slug = githubSlug(current?.remote);
  const { orgs } = useCloudAccount(!!slug);
  if (!current) return null;
  const checkouts = all.filter((p) => !cloudServer(serverOfPath(p.path)));
  // A draft or a session's project can still point at a cloud task's checkout.
  // It is named but not listed, so the reader can move off it and never onto one.
  const stranded = !checkouts.includes(current);
  if (stranded && !checkouts.length) return null;

  const pick = slug && orgs ? orgForRepo(orgs, slug, chosenOrg(slug)) : { kind: "none" as const };
  const offersCloud = pick.kind !== "none";
  const open = cloudOpen(pick);
  const picked = open && cloudPicked(projectKey(current));
  const only = !stranded && checkouts.length === 1 && !offersCloud;
  if (only && serverOfPath(current.path) === LOCAL) return null;
  const org = pick.kind === "org" ? pick.org : null;
  const left = org && hoursLeft(org);
  const sizes = org?.sizes ?? [];
  const size = slug ? cloudSizeFor(slug) : null;
  const pickedSize = sizes.find((z) => z.id === size);

  const choose = (next: string) => {
    setCloudPick(projectKey(current), next === CLOUD);
    if (next !== CLOUD) onSelect(next);
  };

  return (
    <DropdownMenu open={menuOpen} onOpenChange={setMenuOpen}>
      <Tooltip>
        <TooltipTrigger asChild>
          <DropdownMenuTrigger asChild>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={only}
              className="max-w-40 gap-1.5 px-1.5 text-ui text-muted-foreground disabled:opacity-100"
            >
              {picked ? <CloudIcon className="size-3.5 shrink-0" /> : machineIcon(serverOfPath(current.path))}
              {picked ? (
                // The size, short: its vCPUs and GB beside their icons. The
                // menu names it in full.
                <span className="flex items-center gap-1 truncate">
                  Cloud
                  {pickedSize && (
                    <>
                      <Cpu className="ml-1 size-3.5 shrink-0 text-muted-foreground" />
                      {pickedSize.vcpu}
                      <MemoryStick className="ml-1 size-3.5 shrink-0 text-muted-foreground" />
                      {pickedSize.memoryGb}
                    </>
                  )}
                </span>
              ) : (
                <span className="truncate">{checkoutLabel(current, stranded ? all : checkouts, offersCloud, basename)}</span>
              )}
            </Button>
          </DropdownMenuTrigger>
        </TooltipTrigger>
        {/* Same test as the chord's own gate in `App`, so the hint never names
            a key that is unbound — every other machine offline included. */}
        {nextCheckout(checkouts, current.path) && (
          <TooltipContent side="top" className="max-w-none whitespace-nowrap">
            Next server
            <ShortcutKeys ids={["server.next"]} />
          </TooltipContent>
        )}
      </Tooltip>

      <DropdownMenuContent align="start" className="w-auto max-w-96 min-w-60">
        <DropdownMenuRadioGroup value={picked ? CLOUD : current.path} onValueChange={choose}>
          {offersCloud && !sizes.length && (
            <DropdownMenuRadioItem value={CLOUD} disabled={!open} className="gap-2 text-ui">
              <CloudIcon className="size-3.5 text-foreground" />
              <span className="flex-1">Cloud</span>
              {org && (
                <span className="shrink-0 pl-3 text-xs text-muted-foreground">
                  {[org.slug, left !== null && `${left} h`].filter(Boolean).join(" · ")}
                </span>
              )}
            </DropdownMenuRadioItem>
          )}
          {/* One row: hover opens the sizes, click picks Cloud at the last size,
              as the model row opens its efforts. A size picked becomes the
              next task's default. */}
          {offersCloud && sizes.length > 0 && (
            <DropdownMenuSub>
              <DropdownMenuSubTrigger
                disabled={!open}
                className="cursor-pointer gap-2 text-ui"
                trailingIcon={picked ? <Check className="ml-auto size-3.5" /> : undefined}
                onClick={() => {
                  choose(CLOUD);
                  setMenuOpen(false);
                }}
              >
                <CloudIcon className="size-3.5 text-foreground" />
                <span className="flex-1">Cloud</span>
                {org && (
                  <span className="shrink-0 pl-3 text-xs text-muted-foreground">
                    {[org.slug, left !== null && `${left} h`].filter(Boolean).join(" · ")}
                  </span>
                )}
              </DropdownMenuSubTrigger>
              <DropdownMenuSubContent className="min-w-52">
                {sizes.map((z) => (
                  <DropdownMenuItem
                    key={z.id}
                    disabled={!z.allowed}
                    className="gap-3 text-ui"
                    onSelect={() => {
                      setCloudSize(z.id);
                      choose(CLOUD);
                      setMenuOpen(false);
                    }}
                  >
                    <span className="flex-1">{z.name}</span>
                    <Check className={`size-3.5 ${picked && z.id === size ? "" : "invisible"}`} />
                  </DropdownMenuItem>
                ))}
              </DropdownMenuSubContent>
            </DropdownMenuSub>
          )}
          {checkouts.map((checkout) => {
            const server = serverOfPath(checkout.path);
            const reachable = serverConnected(server);
            return (
              <DropdownMenuRadioItem
                key={checkout.path}
                value={checkout.path}
                title={displayPath(checkout.path)}
                disabled={!reachable}
                className="gap-2 text-ui"
              >
                <span className="text-muted-foreground">{machineIcon(server)}</span>
                <span className="truncate">{checkoutLabel(checkout, checkouts, offersCloud, (path) => path)}</span>
                {!reachable && <span className="ml-auto shrink-0 pl-3 opacity-70">disconnected</span>}
              </DropdownMenuRadioItem>
            );
          })}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/// A checkout among its project's others: its machine, its folder where that
/// machine holds two, and the folder alone where every one is on This Mac —
/// unless Cloud sits beside them, which makes This Mac a choice to name.
function checkoutLabel(
  checkout: Project,
  checkouts: Project[],
  besideCloud: boolean,
  folder: (path: string) => string,
): string {
  const server = serverOfPath(checkout.path);
  const path = folder(displayPath(checkout.path));
  if (soleServer(checkouts) === LOCAL && !besideCloud) return path;
  const twoHere = checkouts.filter((p) => serverOfPath(p.path) === server).length > 1;
  return twoHere ? `${serverName(server)} · ${path}` : serverName(server);
}
