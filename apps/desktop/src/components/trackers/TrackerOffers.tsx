import { useState } from "react";
import { Check, Copy, Ellipsis } from "lucide-react";

import { DownloadIcon } from "@/components/DrayIcons";
import { CancelOrConfirm } from "@/components/settings/InRowConfirm";
import { CardRow, IconTile, SettingsCard } from "@/components/settings/SettingsCard";
import TrackerIcon from "@/components/TrackerIcon";
import ConnectDialog from "@/components/trackers/ConnectDialog";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import Spinner from "@/components/ui/spinner";
import { useCopied } from "@/hooks/useCopied";
import type { Integrations } from "@/hooks/useIntegrations";
import { LIST_TRACKER_PROMPT } from "@/lib/copyPrompts";
import { installListing, removePlugin } from "@/lib/pluginMarket";
import { pluginMaker, useTrackerOffers, type TrackerOffer } from "@/lib/trackerOffers";
import { LOCAL } from "@/lib/transport";
import type { PluginListing, TrackerPlugin } from "@/types/events";

/// How many plugins show before Show more.
const FEW = 3;
const COMPACT = new Intl.NumberFormat("en", { notation: "compact" });

/// The trackers there are to add, each with its way in: the first screen's
/// list and the one in Settings.
export default function TrackerOffers({ integrations, onConnected }: { integrations: Integrations; onConnected?: (id: string) => void }) {
  const { builtIn, plugins } = useTrackerOffers(integrations.integrations);
  const [all, setAll] = useState(false);
  const [asking, setAsking] = useState<TrackerOffer | null>(null);
  const shown = [...builtIn, ...(all ? plugins : plugins.slice(0, FEW))];
  const more = plugins.length - FEW;

  return (
    <>
      <div className="flex flex-col gap-2">
        {shown.length > 0 && (
          <SettingsCard>
            {shown.map((offer) => (
              <OfferRow key={offer.id} offer={offer} integrations={integrations} onAsk={() => setAsking(offer)} onConnected={() => onConnected?.(offer.id)} />
            ))}
          </SettingsCard>
        )}
        {!all && more > 0 && (
          <Button variant="ghost" size="sm" className="-ml-2.5 self-start text-muted-foreground" onClick={() => setAll(true)}>
            Show {more} more
          </Button>
        )}
      </div>
      <MakeYourOwn />
      <ConnectDialog
        key={asking?.id}
        offer={asking}
        integrations={integrations}
        onClose={() => setAsking(null)}
        onConnected={() => asking && onConnected?.(asking.id)}
      />
    </>
  );
}

function OfferRow({ offer, integrations, onAsk, onConnected }: { offer: TrackerOffer; integrations: Integrations; onAsk: () => void; onConnected: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const use = async () => {
    setBusy(true);
    const refused = await integrations.setTracker(offer.id, true);
    setBusy(false);
    setError(refused);
    if (refused === null) onConnected();
  };
  const verb = offer.signedIn ? "Use" : "Connect";

  return (
    <CardRow
      icon={
        <IconTile>
          <TrackerIcon tracker={offer.id} listed={offer.listing?.icon} />
        </IconTile>
      }
      title={offer.name}
      detail={<OfferDetail offer={offer} />}
      below={error && <span className="text-destructive">{error}</span>}
    >
      {offer.plugin && <PluginMenu plugin={offer.plugin} listing={offer.listing} onError={setError} />}
      <Button size="sm" variant="outline" disabled={busy || offer.reading} onClick={offer.signedIn ? use : onAsk} aria-label={`${verb} ${offer.name}`}>
        {(busy || offer.reading) && <Spinner className="size-3" />}
        {verb}
      </Button>
    </CardRow>
  );
}

function OfferDetail({ offer: { signedIn, listing, plugin } }: { offer: TrackerOffer }) {
  if (signedIn) return <>Signed in as {signedIn}</>;
  if (!listing && !plugin) return null;
  const maker = pluginMaker(plugin, listing);
  // A folder's copy isn't the one the listing counts.
  const installs = (plugin && !plugin.listed ? 0 : listing?.installs) ?? 0;
  return (
    <span className="flex items-center gap-3">
      <span>{maker ? `Plugin by ${maker.author}` : "Plugin"}</span>
      {installs > 0 && (
        <span className="flex items-center gap-1 [&>svg]:size-3.5" aria-label={`${installs} ${installs === 1 ? "install" : "installs"}`}>
          <DownloadIcon />
          {COMPACT.format(installs)}
        </span>
      )}
    </span>
  );
}

/// Updates an installed plugin where its listing has moved on, or removes it.
export function PluginMenu({
  plugin,
  listing,
  onError,
  signOut,
}: {
  plugin: TrackerPlugin;
  listing?: PluginListing;
  onError: (error: string | null) => void;
  /// Lets go of its account first, a connected one being refused otherwise.
  signOut?: () => Promise<string | null>;
}) {
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  // One added from a folder or git names no commit, so no update is offered.
  const behind = !!listing && !!plugin.listed && plugin.listed !== listing.commit;
  const run = (job: () => Promise<unknown>) => {
    setBusy(true);
    onError(null);
    job()
      .catch((e) => onError(String(e)))
      .finally(() => {
        setBusy(false);
        setAsking(false);
      });
  };

  const remove = async () => {
    const refused = await signOut?.();
    if (refused) throw refused;
    await removePlugin(plugin.id, LOCAL);
  };

  if (busy) return <Spinner />;
  if (asking) {
    return <CancelOrConfirm verb="Remove" onCancel={() => setAsking(false)} onConfirm={() => run(remove)} />;
  }
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" size="icon-sm" aria-label={`Update or remove the ${plugin.name} plugin`} className="text-muted-foreground">
          <Ellipsis />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-44">
        {behind && <DropdownMenuItem onSelect={() => run(() => installListing(listing, LOCAL))}>Update plugin</DropdownMenuItem>}
        <DropdownMenuItem onSelect={() => setAsking(true)}>Remove plugin</DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/// For a tracker nobody has made a plugin for: a prompt for the reader's own AI.
function MakeYourOwn() {
  const [copied, copy] = useCopied();
  return (
    <Button variant="ghost" size="sm" className="-ml-2.5 self-start text-muted-foreground" onClick={() => void copy(LIST_TRACKER_PROMPT)}>
      Copy prompt to build a tracker integration
      {copied ? <Check /> : <Copy />}
    </Button>
  );
}
