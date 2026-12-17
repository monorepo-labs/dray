import { openUrl } from "@tauri-apps/plugin-opener";
import { ArrowUpRight, Check, ChevronDown, ShieldAlert, Trash2 } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";

import { CheckIcon, PluginIcon, RefreshIcon } from "@/components/DrayIcons";
import SettingsHeaderAction from "@/components/settings/headerAction";
import { ConfirmOrKeep } from "@/components/settings/InRowConfirm";
import { CardRow, IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import Spinner from "@/components/ui/spinner";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useSandboxAccounts, useSandboxPlugins, type InstalledPlugin } from "@/lib/byoBoat";
import { installListing, listingSource, loadPluginMarket, REGISTRY_URL, removePlugin, usePluginMarket } from "@/lib/pluginMarket";
import { serverName, useServers } from "@/lib/servers";
import { LOCAL, type ServerId } from "@/lib/transport";
import type { PluginListing } from "@/types/events";

/// Settings › Plugins (#2257): the marketplace, read from
/// monorepo-labs/dray-plugins, and what is installed on one server. A
/// plugin is a server's own, so the page is about one server at a time.
export default function PluginsSettings({ onConnect }: { onConnect: () => void }) {
  const servers = useServers();
  const options: ServerId[] = [LOCAL, ...servers.filter((s) => s.on && !s.cloud && !s.via && s.status === "connected").map((s) => s.id)];
  const [server, setServer] = useState<ServerId>(LOCAL);
  const on = options.includes(server) ? server : LOCAL;
  const market = usePluginMarket();
  const plugins = useSandboxPlugins().filter((p) => p.servers.includes(on));
  const connected = new Set(useSandboxAccounts().map((a) => a.provider));
  const [asking, setAsking] = useState<PluginListing | null>(null);

  useEffect(() => void loadPluginMarket(on), [on]);

  const listed = market.listings ?? [];
  const elsewhere = plugins.filter((p) => !listed.some((l) => l.name === p.id));

  return (
    <>
      <SettingsHeaderAction>
        <div className="flex items-center gap-2">
          {options.length > 1 && <ServerPick value={on} options={options} onPick={setServer} />}
          <Button variant="ghost" size="sm" onClick={() => void openUrl(REGISTRY_URL)}>
            List yours
            <ArrowUpRight />
          </Button>
        </div>
      </SettingsHeaderAction>
      {(listed.length > 0 || (!market.listings && (market.loading || market.error))) && (
        <SettingsSection title="Marketplace">
          <SettingsCard>
            {listed.map((l) => (
              <ListingRow
                key={l.name}
                listing={l}
                server={on}
                installed={plugins.find((p) => p.id === l.name) ?? null}
                connected={connected.has(l.name)}
                onInstall={() => setAsking(l)}
                onConnect={onConnect}
              />
            ))}
            {!market.listings && market.loading && (
              <CardRow title="Marketplace" dim>
                <Spinner />
              </CardRow>
            )}
            {market.error && !market.listings && (
              <CardRow title="Couldn't load the marketplace" detail={market.error}>
                <Button size="sm" variant="outline" onClick={() => void loadPluginMarket(on, true)}>
                  Retry
                </Button>
              </CardRow>
            )}
          </SettingsCard>
        </SettingsSection>
      )}
      {elsewhere.length > 0 && (
        <SettingsSection title="Installed from a folder or git">
          <SettingsCard>
            {elsewhere.map((p) => (
              <InstalledRow key={p.id} plugin={p} server={on} connected={connected.has(p.id)} />
            ))}
          </SettingsCard>
        </SettingsSection>
      )}
      {asking && <InstallDialog listing={asking} server={on} onClose={() => setAsking(null)} />}
    </>
  );
}

function ListingIcon({ listing }: { listing: PluginListing }) {
  return (
    <IconTile>
      {listing.icon ? <img src={listing.icon} alt="" className="size-5 object-contain" /> : <PluginIcon />}
    </IconTile>
  );
}

/// One listing: Install, or once installed a mark saying so, an update where
/// the listing has moved on, and remove.
function ListingRow({
  listing,
  server,
  installed,
  connected,
  onInstall,
  onConnect,
}: {
  listing: PluginListing;
  server: ServerId;
  installed: InstalledPlugin | null;
  connected: boolean;
  onInstall: () => void;
  onConnect: () => void;
}) {
  const [removing, setRemoving] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Installed from a folder or git under the same id: it is installed, but
  // nothing says which commit, so no update is offered.
  const behind = !!installed?.listed && installed.listed !== listing.commit;
  const run = (job: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    job()
      .catch((e) => setError(String(e)))
      .finally(() => {
        setBusy(false);
        setRemoving(false);
      });
  };
  return (
    <CardRow
      icon={<ListingIcon listing={listing} />}
      title={listing.title}
      detail={<span className="line-clamp-1">{listing.description}</span>}
      below={error && <span className="text-destructive">{error}</span>}
    >
      {busy ? (
        <Spinner />
      ) : !installed ? (
        <Button size="sm" variant="outline" onClick={onInstall}>
          Install
        </Button>
      ) : removing ? (
        <ConfirmOrKeep
          size="sm"
          confirmLabel={`Remove ${listing.title}`}
          keepLabel={`Keep ${listing.title}`}
          onConfirm={() => run(() => removePlugin(listing.name, server))}
          onKeep={() => setRemoving(false)}
        />
      ) : (
        <>
          {!connected && listing.kind === "sandbox" && (
            <Button size="sm" variant="ghost" onClick={onConnect}>
              Connect
            </Button>
          )}
          {behind && (
            <IconButton tip={`Update to ${listing.commit.slice(0, 7)}`} onClick={() => run(() => installListing(listing, server))}>
              <RefreshIcon />
            </IconButton>
          )}
          <IconButton tip="Remove" onClick={() => setRemoving(true)}>
            <Trash2 />
          </IconButton>
          <Tooltip>
            <TooltipTrigger asChild>
              <span role="img" aria-label="Installed" className="flex size-7 items-center justify-center text-accent-add [&>svg]:size-4">
                <CheckIcon />
              </span>
            </TooltipTrigger>
            <TooltipContent>Installed on {serverName(server)}</TooltipContent>
          </Tooltip>
        </>
      )}
    </CardRow>
  );
}

/// A plugin installed from a folder or a git URL, which the marketplace
/// doesn't list: remove is all there is.
function InstalledRow({ plugin, server, connected }: { plugin: InstalledPlugin; server: ServerId; connected: boolean }) {
  const [removing, setRemoving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <CardRow
      icon={
        <IconTile>
          <PluginIcon />
        </IconTile>
      }
      title={plugin.name}
      detail={plugin.version ?? undefined}
      below={error && <span className="text-destructive">{error}</span>}
    >
      {removing ? (
        <ConfirmOrKeep
          size="sm"
          confirmLabel={`Remove ${plugin.name}`}
          keepLabel={`Keep ${plugin.name}`}
          onConfirm={() => {
            setRemoving(false);
            removePlugin(plugin.id, server).catch((e) => setError(String(e)));
          }}
          onKeep={() => setRemoving(false)}
        />
      ) : (
        <IconButton tip={connected ? "Remove (disconnect it first)" : "Remove"} onClick={() => setRemoving(true)}>
          <Trash2 />
        </IconButton>
      )}
    </CardRow>
  );
}

function IconButton({ tip, onClick, children }: { tip: string; onClick: () => void; children: ReactNode }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button size="icon-sm" variant="ghost" aria-label={tip} onClick={onClick} className="text-muted-foreground hover:text-foreground">
          {children}
        </Button>
      </TooltipTrigger>
      <TooltipContent>{tip}</TooltipContent>
    </Tooltip>
  );
}

/// Who made it and where it comes from, before anything runs: a plugin is
/// someone else's code, run on the reader's machine.
function InstallDialog({ listing, server, onClose }: { listing: PluginListing; server: ServerId; onClose: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const install = () => {
    setBusy(true);
    setError(null);
    installListing(listing, server)
      .then(onClose, (e) => setError(String(e)))
      .finally(() => setBusy(false));
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <DialogContent className="sm:max-w-100" showClose={!busy} dismissible={!busy}>
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <ListingIcon listing={listing} />
            Install {listing.title}
          </DialogTitle>
        </DialogHeader>
        <div className="flex flex-col gap-3 text-ui">
          <p className="text-muted-foreground">{listing.description}</p>
          <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2">
            <dt className="text-muted-foreground">By</dt>
            <dd className="min-w-0 truncate">
              <Link href={`https://github.com/${listing.author}`}>{listing.author}</Link>
            </dd>
            <dt className="text-muted-foreground">Source</dt>
            <dd className="min-w-0 truncate">
              <Link href={listingSource(listing)}>{listing.repo}</Link>
            </dd>
            {listing.version && (
              <>
                <dt className="text-muted-foreground">Version</dt>
                <dd>{listing.version}</dd>
              </>
            )}
            <dt className="text-muted-foreground">On</dt>
            <dd>{serverName(server)}</dd>
          </dl>
          <p className="flex items-start gap-2 rounded-lg bg-(--veil-raised) p-3 [&>svg]:mt-0.5 [&>svg]:size-3.5 [&>svg]:shrink-0">
            <ShieldAlert />
            It runs code on {server === LOCAL ? "this machine" : serverName(server)}. Install only what you trust.
          </p>
          {error && <p className="text-destructive">{error}</p>}
        </div>
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button onClick={install} disabled={busy}>
            {busy && <Spinner />}
            Install
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

function Link({ href, children }: { href: string; children: ReactNode }) {
  return (
    <button type="button" className="cursor-pointer underline-offset-2 hover:underline" onClick={() => void openUrl(href)}>
      {children}
    </button>
  );
}

/// Which server the page is about, drawn once there are two to pick from.
function ServerPick({ value, options, onPick }: { value: ServerId; options: ServerId[]; onPick: (s: ServerId) => void }) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="outline" size="sm" aria-label={`Plugins on ${serverName(value)}`} className="pr-2">
          {serverName(value)}
          <ChevronDown className="text-muted-foreground" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        {options.map((id) => (
          <DropdownMenuItem key={id} onSelect={() => onPick(id)}>
            {serverName(id)}
            {id === value && <Check className="ml-auto size-3.5" />}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
