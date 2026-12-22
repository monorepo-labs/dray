import { openUrl } from "@tauri-apps/plugin-opener";
import { Check, ChevronDown, Copy, ShieldAlert, Trash2 } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";

import { CheckIcon, DownloadIcon, PluginIcon, RefreshIcon } from "@/components/DrayIcons";
import { ConfirmOrKeep } from "@/components/settings/InRowConfirm";
import { CardRow, IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import Spinner from "@/components/ui/spinner";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useCopied } from "@/hooks/useCopied";
import { useProvidersOn, useSandboxPlugins } from "@/lib/byoBoat";
import { LIST_PLUGIN_PROMPT, LIST_TRACKER_PROMPT } from "@/lib/copyPrompts";
import { installListing, listingSource, loadPluginMarket, removePlugin, usePluginMarket } from "@/lib/pluginMarket";
import { IN_APP } from "@/lib/platform";
import { serverName, useServers } from "@/lib/servers";
import { useTrackerPlugins } from "@/lib/trackerPlugins";
import { LOCAL, type ServerId } from "@/lib/transport";
import type { PluginListing } from "@/types/events";

const RETRY = 5_000;

/// What a row needs of an installed plugin, of either kind.
type Installed = { id: string; listed: string | null };

/// The marketplace on the page for its kind of plugin (#2257), read from
/// monorepo-labs/dray-plugins: install, update and remove on one server,
/// the reader's own pick once there are two. Draws nothing until there is a
/// listing to show.
export function PluginMarket({ kind, onConnect }: { kind: string; onConnect: (id: string) => void }) {
  const servers = useServers();
  // Issues are read off this machine's server alone, so that is where a
  // tracker goes.
  const tracker = kind === "issues";
  const options: ServerId[] = tracker ? [LOCAL] : [LOCAL, ...servers.filter((s) => s.on && !s.cloud && !s.via && s.status === "connected").map((s) => s.id)];
  const [server, setServer] = useState<ServerId>(LOCAL);
  const on = options.includes(server) ? server : LOCAL;
  const market = usePluginMarket();
  // This server's own copies and keys: another server's can be a different
  // commit, or connected where this one isn't.
  const sandboxes = useSandboxPlugins().flatMap((p) => p.copies[on] ?? []);
  const sandboxesOn = useProvidersOn(on);
  const trackers = useTrackerPlugins();
  const plugins: Installed[] = tracker ? trackers : sandboxes;
  const connected = new Set<string>(tracker ? trackers.filter((t) => t.account).map((t) => t.id) : sandboxesOn);
  const [asking, setAsking] = useState<PluginListing | null>(null);

  const missing = !market.listings;
  useEffect(() => void loadPluginMarket(on), [on]);
  // Until a read lands, keep asking: a first read can fail or stall while
  // the server is starting or reconnecting, and the section should show up
  // once the index is in, not on the next visit.
  useEffect(() => {
    if (!missing) return;
    const timer = setInterval(() => void loadPluginMarket(on), RETRY);
    return () => clearInterval(timer);
  }, [missing, on]);

  const listed = (market.listings ?? []).filter((l) => l.kind === kind);
  // Said on the sandbox page alone: nothing here waits on the marketplace.
  const failed = !tracker && !market.listings && market.error;
  if (!listed.length && !failed) return null;

  return (
    <SettingsSection
      title="Marketplace"
      action={
        <div className="flex items-center gap-1">
          {options.length > 1 && <ServerPick value={on} options={options} onPick={setServer} />}
          <ListYours prompt={tracker ? LIST_TRACKER_PROMPT : LIST_PLUGIN_PROMPT} />
        </div>
      }
    >
      {(listed.length > 0 || failed) && (
        <SettingsCard>
          {listed.map((l) => (
            <ListingRow
              key={l.name}
              listing={l}
              server={on}
              installed={plugins.find((p) => p.id === l.name) ?? null}
              connected={connected.has(l.name)}
              onInstall={() => setAsking(l)}
              onConnect={() => onConnect(l.name)}
            />
          ))}
          {failed && (
            <CardRow title="Couldn't load the marketplace" detail={market.error}>
              <Button size="sm" variant="outline" onClick={() => void loadPluginMarket(on, true)}>
                Retry
              </Button>
            </CardRow>
          )}
        </SettingsCard>
      )}
      {asking && <InstallDialog listing={asking} server={on} onClose={() => setAsking(null)} />}
    </SettingsSection>
  );
}

/// Copies a prompt for the reader's own AI to make a plugin and list it,
/// the steps living on the docs page it names.
function ListYours({ prompt }: { prompt: string }) {
  const [copied, copy] = useCopied();
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button variant="ghost" size="sm" onClick={() => void copy(prompt)}>
          List yours
          {copied ? <Check /> : <Copy />}
        </Button>
      </TooltipTrigger>
      <TooltipContent>{copied ? "Copied" : "Copies a prompt for your AI to make and list a plugin"}</TooltipContent>
    </Tooltip>
  );
}

const COMPACT = new Intl.NumberFormat("en", { notation: "compact" });

/// Who made it, as their GitHub face and login, and its installs beside a
/// download mark, hidden while there are none.
function ListingMeta({ listing }: { listing: PluginListing }) {
  const n = listing.installs ?? 0;
  return (
    <span className="flex items-center gap-3">
      <span className="flex min-w-0 items-center gap-1">
        <img src={`https://github.com/${listing.author}.png?size=32`} alt="" className="size-3.5 shrink-0 rounded-full bg-muted" />
        <span className="truncate">{listing.author}</span>
      </span>
      {n > 0 && (
        <span className="flex items-center gap-1 [&>svg]:size-3.5" aria-label={`${n} ${n === 1 ? "install" : "installs"}`}>
          <DownloadIcon />
          {COMPACT.format(n)}
        </span>
      )}
    </span>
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
  installed: Installed | null;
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
      detail={<ListingMeta listing={listing} />}
      below={error && <span className="text-destructive">{error}</span>}
    >
      {busy ? (
        <Spinner />
      ) : !installed ? (
        <Button size="sm" onClick={onInstall}>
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
          {!connected && (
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

/// A real link, so a browser-served Settings opens it too; the app hands it
/// to the system browser, as its webview opens no new windows.
function Link({ href, children }: { href: string; children: ReactNode }) {
  return (
    <a
      href={href}
      target="_blank"
      rel="noreferrer"
      className="underline-offset-2 hover:underline"
      onClick={(e) => {
        if (!IN_APP) return;
        e.preventDefault();
        void openUrl(href);
      }}
    >
      {children}
    </a>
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
