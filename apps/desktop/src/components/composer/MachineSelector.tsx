import { CloudIcon } from "@/components/DrayIcons";
import ServerFilledIcon from "@/components/icons/ServerFilledIcon";
import ShortcutKeys from "@/components/ShortcutKeys";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { Check, Cpu, MemoryStick } from "lucide-react";
import { type ReactNode, useState } from "react";

import SandboxIcon from "@/components/SandboxIcon";
import {
  providerOf,
  refreshBoatSizes,
  sandboxLabel,
  sandboxPicked,
  setBoatSize,
  setSandboxPick,
  useBoatPicks,
  useSandboxAccounts,
  useSandboxSizes,
  type SandboxId,
} from "@/lib/byoBoat";
import { CLOUD_TASKS, cloudPicked, cloudSizeFor, githubSlug, setCloudPick, setCloudSize, useCloudPicks, useCloudSize } from "@/lib/cloud";
import {
  chooseOrg,
  chosenOrg,
  claimingOrgs,
  cloudOpen,
  hasPlan,
  hoursLeft,
  orgForRepo,
  planLine,
  refreshCloudAccount,
  useCloudAccount,
} from "@/lib/cloudAccount";
import OrgBadge from "@/components/settings/OrgBadge";
import { attachPick, isAttachPick } from "@/lib/attachPick";
import { basename } from "@/lib/format";
import { checkoutsOf, lastUsedCheckout, nextCheckout, projectKey, soleServer } from "@/lib/projectGroups";
import { repoAccess } from "@/lib/repoAccess";
import { cloudServer, serverConnected, serverName, useServers } from "@/lib/servers";
import { isNoProjectPick, NO_PROJECT_LABEL, noProjectPick } from "@/lib/scratch";
import { displayPath, LOCAL, serverOfPath } from "@/lib/transport";
import type { Project } from "@/types/events";

/// The Cloud and sandbox entries' radio values, which no path can be.
const CLOUD = "cloud:";
const sandboxValue = (id: SandboxId) => `sandbox:${id}`;
/// Only the picked row keeps room for its check; the rest end at the menu's edge.
const UNCHECKED_EDGE = "data-[state=unchecked]:pr-2";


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

/// Where a new task runs, among the picked project's checkouts. A project only
/// on This Mac draws nothing, since no name is what says local. One checkout on
/// a server is named and disabled: worth saying, with nothing to choose.
///
/// Dray Cloud leads the list on a GitHub project one of the reader's orgs
/// holds, with This Mac named beside it: a task there gets a machine of its
/// own on send, so no checkout is picked. An org with no paid plan and no
/// credit greys it out (Paper v2 · P7); a repo two orgs claim opens a list of
/// both, the pick kept per repo (v2 · P6); a sole org's sizes open from the
/// row. A machine of a task already on Cloud is never listed: each is one task's.
///
/// A GitHub project lists every machine of the reader's, held or not: one
/// without a checkout is an attach pick, cloned there on send.
export default function MachineSelector({
  projects,
  value,
  onSelect,
}: {
  projects: Project[];
  value: string | null;
  onSelect: (path: string) => void;
}) {
  const servers = useServers();
  useCloudPicks();
  useCloudSize();
  useBoatPicks();
  const accounts = useSandboxAccounts();
  const sandboxSizes = useSandboxSizes();
  const [menuOpen, setMenuOpen] = useState(false);
  // No project runs on whichever machine is picked, in a scratch folder of its
  // own there, so every machine stands in as a checkout.
  const all = isNoProjectPick(value)
    ? [LOCAL, ...servers.filter((s) => !s.cloud && !s.cloudBot).map((s) => s.id)].map(
        (server): Project => ({ path: noProjectPick(server), name: NO_PROJECT_LABEL, space: null, lastSelected: "" }),
      )
    : value
      ? checkoutsOf(projects, value)
      : [];
  // Every other machine the reader could hand the task to, the No project list's own.
  const remote = all.find((p) => p.remote)?.remote;
  const held = new Set(all.map((p) => serverOfPath(p.path)));
  const missing: Project[] =
    !isNoProjectPick(value) && githubSlug(remote)
      ? [LOCAL, ...servers.filter((s) => !s.cloud && !s.cloudBot && !s.via).map((s) => s.id)]
          .filter((server) => !held.has(server))
          .map((server) => ({ path: attachPick(remote!, server), name: all[0].name, remote, space: null, lastSelected: "" }))
      : [];
  const current = all.find((p) => p.path === value) ?? missing.find((p) => p.path === value);
  const slug = githubSlug(current?.remote);
  const { orgs } = useCloudAccount(CLOUD_TASKS && !!slug);
  if (!current) return null;
  const checkouts = all.filter((p) => !cloudServer(serverOfPath(p.path)));
  const rows = [...checkouts, ...missing];
  // A draft or a session's project can still point at a cloud task's checkout.
  // It is named but not listed, so the reader can move off it and never onto one.
  const stranded = !rows.includes(current);
  if (stranded && !rows.length) return null;

  const claimants = CLOUD_TASKS && slug && orgs ? claimingOrgs(orgs, slug) : [];
  const offersCloud = claimants.length > 0;
  const pick = slug && orgs ? orgForRepo(orgs, slug, chosenOrg(slug)) : { kind: "none" as const };
  const open = cloudOpen(pick);
  const picked = open && cloudPicked(projectKey(current));
  // The reader's own sandbox accounts, where any server here holds a key (#1861, #1957).
  const offered = slug ? accounts.filter((a) => a.account.connected).map((a) => a.id) : [];
  const offersBoat = offered.length > 0;
  const sandbox = sandboxPicked(projectKey(current));
  const on = sandbox && offered.includes(sandbox) ? sandbox : null;
  const only = !stranded && rows.length === 1 && !offersCloud && !offersBoat;
  if (only && serverOfPath(current.path) === LOCAL) return null;
  const org = pick.kind === "org" ? pick.org : null;
  const sole = claimants.length === 1 ? claimants[0] : null;
  const left = sole && hoursLeft(sole);
  const sizes = org?.sizes ?? [];
  const size = slug ? cloudSizeFor(slug) : null;
  const pickedSize = sizes.find((z) => z.id === size);
  const onSizes = on ? sandboxSizes[on] : null;
  const onSize = onSizes?.sizes.find((z) => z.id === onSizes.picked);

  const choose = (next: string) => {
    const account = offered.find((id) => sandboxValue(id) === next) ?? null;
    setCloudPick(projectKey(current), next === CLOUD);
    setSandboxPick(projectKey(current), account);
    if (next !== CLOUD && !account) onSelect(next);
    // Cloud and a sandbox place from a real checkout's remote, which a pick
    // still on a machine without one would never reach.
    else if (isAttachPick(current.path) && checkouts.length) onSelect(lastUsedCheckout(checkouts).path);
  };
  const chooseCloudOrg = (id: string) => {
    if (!slug) return;
    chooseOrg(slug, id);
    choose(CLOUD);
  };

  return (
    <DropdownMenu
      open={menuOpen}
      onOpenChange={(opened) => {
        setMenuOpen(opened);
        if (opened && offersCloud) void refreshCloudAccount();
        if (opened) for (const p of offered) void refreshBoatSizes(p);
        // Asked ahead, so the line under the composer has its answer on the pick.
        if (opened && slug)
          for (const row of missing) if (serverConnected(serverOfPath(row.path))) void repoAccess(serverOfPath(row.path), slug);
      }}
    >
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
              {on ? (
                <SandboxIcon provider={providerOf(on)} className="size-3.5 shrink-0" />
              ) : picked ? (
                <CloudIcon className="size-3.5 shrink-0" />
              ) : (
                machineIcon(serverOfPath(current.path))
              )}
              {on ? (
                <SizeLabel label={sandboxLabel(on, accounts)} size={onSize} />
              ) : picked ? (
                <SizeLabel label="Cloud" size={pickedSize} />
              ) : (
                <span className="truncate">{checkoutLabel(current, stranded ? all : rows, offersCloud || offersBoat, basename)}</span>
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
        <DropdownMenuRadioGroup value={on ? sandboxValue(on) : picked ? CLOUD : current.path} onValueChange={choose}>
          {sole && (!hasPlan(sole) || !sizes.length) && (
            <DropdownMenuRadioItem value={CLOUD} disabled={!hasPlan(sole)} className={`gap-2 text-ui ${UNCHECKED_EDGE}`}>
              <CloudIcon className="size-3.5 text-foreground" />
              <span className="flex-1">Cloud</span>
              <span className="shrink-0 pl-3 text-xs text-muted-foreground">
                {hasPlan(sole) ? [sole.slug, left !== null && `${left} h`].filter(Boolean).join(" · ") : `No plan on ${sole.slug}`}
              </span>
            </DropdownMenuRadioItem>
          )}
          {sole && hasPlan(sole) && sizes.length > 0 && (
            <SizedRow
              icon={<CloudIcon className="size-3.5 text-foreground" />}
              label="Cloud"
              detail={[sole.slug, left !== null && `${left} h`].filter(Boolean).join(" · ")}
              sizes={sizes}
              size={size}
              picked={picked}
              onPick={(next) => {
                if (next) setCloudSize(next);
                choose(CLOUD);
                setMenuOpen(false);
              }}
            />
          )}
          {/* A repo two orgs claim: the org first, then Cloud at the last size. */}
          {claimants.length > 1 && (
            <DropdownMenuSub>
              <DropdownMenuSubTrigger className="gap-2 text-ui">
                <CloudIcon className="size-3.5 text-foreground" />
                <span className="flex-1">Cloud</span>
              </DropdownMenuSubTrigger>
              <DropdownMenuSubContent className="w-66">
                <DropdownMenuLabel className="text-xs font-medium text-muted-foreground">Organization</DropdownMenuLabel>
                {claimants.map((o) => (
                  <DropdownMenuItem
                    key={o.id}
                    disabled={!hasPlan(o)}
                    onSelect={() => {
                      chooseCloudOrg(o.id);
                      setMenuOpen(false);
                    }}
                    className="gap-2 text-ui"
                  >
                    <OrgBadge org={o} />
                    <span className="min-w-0 flex-1 truncate">{o.slug}</span>
                    <span className="shrink-0 pl-3 text-xs text-muted-foreground">{planLine(o)}</span>
                    {picked && org?.id === o.id && <Check className="size-3.5" />}
                  </DropdownMenuItem>
                ))}
              </DropdownMenuSubContent>
            </DropdownMenuSub>
          )}
          {rows.map((checkout) => {
            const server = serverOfPath(checkout.path);
            const reachable = serverConnected(server);
            const elsewhere = isAttachPick(checkout.path);
            return (
              <DropdownMenuRadioItem
                key={checkout.path}
                value={checkout.path}
                title={isNoProjectPick(checkout.path) || elsewhere ? undefined : displayPath(checkout.path)}
                disabled={!reachable}
                className={`gap-2 text-ui ${UNCHECKED_EDGE}`}
              >
                <span className="text-muted-foreground">{machineIcon(server)}</span>
                <span className="truncate">{checkoutLabel(checkout, rows, offersCloud || offersBoat, (path) => path)}</span>
                {!reachable ? (
                  <span className="ml-auto shrink-0 pl-3 opacity-70">disconnected</span>
                ) : (
                  elsewhere && <span className="ml-auto shrink-0 pl-3 text-muted-foreground">Project not here yet</span>
                )}
              </DropdownMenuRadioItem>
            );
          })}
          {/* Each account's sizes as Cloud's: the plan's own, the pick kept by the key's server. */}
          {offered.map((p) => {
            const sizes = sandboxSizes[p];
            const icon = <SandboxIcon provider={providerOf(p)} className="size-3.5 text-muted-foreground" />;
            return sizes?.sizes.length ? (
              <SizedRow
                key={p}
                icon={icon}
                label={sandboxLabel(p, accounts)}
                sizes={sizes.sizes}
                size={sizes.picked}
                picked={on === p}
                onPick={(next) => {
                  if (next) setBoatSize(next, p);
                  choose(sandboxValue(p));
                  setMenuOpen(false);
                }}
              />
            ) : (
              <DropdownMenuRadioItem key={p} value={sandboxValue(p)} className={`gap-2 text-ui ${UNCHECKED_EDGE}`}>
                {icon}
                <span className="flex-1">{sandboxLabel(p, accounts)}</span>
              </DropdownMenuRadioItem>
            );
          })}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

type Size = { id: string; name: string; vcpu: number; memoryGb: number; allowed?: boolean };

/// A machine picked at a size, short in the button: its vCPUs and GB beside
/// their icons. The menu names it in full.
function SizeLabel({ label, size }: { label: string; size: Size | undefined }) {
  return (
    <span className="flex items-center gap-1 truncate">
      {label}
      {size && (
        <>
          <Cpu className="ml-1 size-3.5 shrink-0 text-muted-foreground" />
          {size.vcpu}
          <MemoryStick className="ml-1 size-3.5 shrink-0 text-muted-foreground" />
          {size.memoryGb}
        </>
      )}
    </span>
  );
}

/// One row: hover opens the sizes, click picks the machine at the last size,
/// as the model row opens its efforts. `onPick` hears the size where one was
/// picked, which becomes the next task's default.
function SizedRow({
  icon,
  label,
  detail,
  sizes,
  size,
  picked,
  onPick,
}: {
  icon: ReactNode;
  label: string;
  detail?: string;
  sizes: Size[];
  size: string | null;
  picked: boolean;
  onPick: (size: string | null) => void;
}) {
  return (
    <DropdownMenuSub>
      <DropdownMenuSubTrigger
        className="cursor-pointer gap-2 text-ui"
        trailingIcon={picked ? <Check className="ml-auto size-3.5" /> : undefined}
        onClick={() => onPick(null)}
      >
        {icon}
        <span className="flex-1">{label}</span>
        {detail !== undefined && <span className="shrink-0 pl-3 text-xs text-muted-foreground">{detail}</span>}
      </DropdownMenuSubTrigger>
      <DropdownMenuSubContent className="min-w-52">
        {sizes.map((z) => (
          <DropdownMenuItem key={z.id} disabled={z.allowed === false} className="gap-3 text-ui" onSelect={() => onPick(z.id)}>
            <span className="flex-1">{z.name}</span>
            <Check className={`size-3.5 ${picked && z.id === size ? "" : "invisible"}`} />
          </DropdownMenuItem>
        ))}
      </DropdownMenuSubContent>
    </DropdownMenuSub>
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
