/// The trackers a reader can put on the Issues page: the three Dray reads
/// itself, every plugin installed here, and the marketplace's.
import { useEffect } from "react";

import { listingSource, loadPluginMarket, usePluginMarket } from "@/lib/pluginMarket";
import { trackersOnIssues } from "@/lib/issueTracker";
import { trackerName } from "@/lib/trackerPlugins";
import type { IntegrationsView, IssueTracker, PluginListing, PluginMaker, TrackerPlugin } from "@/types/events";

export type TrackerOffer = {
  id: IssueTracker;
  name: string;
  /// Signed in through its own CLI already, so there is nothing to fill in.
  signedIn?: string;
  /// Whether it is signed in is still being asked.
  reading?: boolean;
  plugin?: TrackerPlugin;
  listing?: PluginListing;
};

/// Who made a plugin: its own install says for one here, its listing for the rest.
export function pluginMaker(plugin: TrackerPlugin | null | undefined, listing: PluginListing | undefined): PluginMaker | null {
  if (plugin) return plugin.maker ?? null;
  return listing ? { author: listing.author, source: listingSource(listing) } : null;
}

/// What is left to add, built-in ones first, then plugins: installed here,
/// then the rest of the marketplace in its own order.
export function trackerOffers(view: IntegrationsView | null, listings: PluginListing[]): { builtIn: TrackerOffer[]; plugins: TrackerOffer[] } {
  const on = new Set(trackersOnIssues(view).filter((t) => t.account || t.reading).map((t) => t.id));
  const builtIn: TrackerOffer[] = [
    { id: "github", name: trackerName("github"), signedIn: view?.github?.userId },
    { id: "linear", name: trackerName("linear") },
    { id: "gitlab", name: trackerName("gitlab"), signedIn: view?.gitlab?.userId, reading: view?.gitlabReading },
  ];
  const listed = listings.filter((l) => l.kind === "issues");
  const installed = view?.plugins ?? [];
  const plugins: TrackerOffer[] = [
    ...installed.map((p) => ({ id: p.id, name: p.name, plugin: p, listing: listed.find((l) => l.name === p.id) })),
    ...listed.filter((l) => !installed.some((p) => p.id === l.name)).map((l) => ({ id: l.name, name: l.title, listing: l })),
  ];
  const left = (o: TrackerOffer) => !on.has(o.id);
  return { builtIn: builtIn.filter(left), plugins: plugins.filter(left) };
}

const RETRY = 5_000;

export function useTrackerOffers(view: IntegrationsView | null) {
  const { listings } = usePluginMarket();
  const missing = !listings;
  // Asked until a read lands, as the sandbox page's marketplace does: a first
  // one can fail while the server is still starting.
  useEffect(() => {
    if (!missing) return;
    void loadPluginMarket();
    const timer = setInterval(() => void loadPluginMarket(), RETRY);
    return () => clearInterval(timer);
  }, [missing]);
  return trackerOffers(view, listings ?? []);
}
