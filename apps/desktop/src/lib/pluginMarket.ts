import { useSyncExternalStore } from "react";

import { refreshSandboxes } from "@/lib/byoBoat";
import { trackersMoved } from "@/lib/trackerPlugins";
import { invoke, LOCAL, type ServerId } from "@/lib/transport";
import type { PluginListing, SandboxPlugin } from "@/types/events";

/// The plugin marketplace (#2257), as a server reads it from
/// monorepo-labs/dray-plugins. One copy for the app: every server reads the
/// same index, so whichever one was asked last is the answer.

export type Market = { listings: PluginListing[] | null; error: string | null; loading: boolean };

let market: Market = { listings: null, error: null, loading: false };
const listeners = new Set<() => void>();

function set(next: Partial<Market>) {
  market = { ...market, ...next };
  for (const l of listeners) l();
}

function subscribe(l: () => void) {
  listeners.add(l);
  return () => listeners.delete(l);
}

export function usePluginMarket(): Market {
  return useSyncExternalStore(subscribe, () => market);
}

let reading: Promise<void> | null = null;
const READ_TIMEOUT = 30_000;

/// Reads the listing through `server`. A failure keeps what was shown.
export function loadPluginMarket(server: ServerId = LOCAL, fresh = false): Promise<void> {
  reading ??= (async () => {
    set({ loading: true });
    try {
      const read = invoke<PluginListing[]>("plugin_listings", { fresh }, server);
      // A call lost to a reconnect would hold `reading` for good, and every
      // later read would wait on it, so it is given up on.
      const late = new Promise<never>((_, reject) => setTimeout(() => reject(new Error("the server took too long")), READ_TIMEOUT));
      set({ listings: await Promise.race([read, late]), error: null });
    } catch (e) {
      set({ error: String(e) });
    } finally {
      set({ loading: false });
      reading = null;
    }
  })();
  return reading;
}

let asked = false;

/// Reads the marketplace once for a plugin's mark, where nothing has yet.
export function ensurePluginMarket() {
  if (asked || market.listings) return;
  asked = true;
  void loadPluginMarket();
}

/// A plugin's mark from its listing, once the marketplace has been read.
export const listingIcon = (id: string): string | null => market.listings?.find((l) => l.name === id)?.icon ?? null;

export function usePluginIcon(id: string): string | null {
  return useSyncExternalStore(subscribe, () => listingIcon(id));
}

/// Installs the listing at the commit the reader was shown: the server
/// refuses if the listing moved since.
export async function installListing(l: PluginListing, server: ServerId): Promise<SandboxPlugin> {
  const added = await invoke<SandboxPlugin>("plugin_add", { source: `${l.name}@${l.commit}` }, server);
  trackersMoved.emit();
  await refreshSandboxes();
  return added;
}

export async function removePlugin(id: string, server: ServerId): Promise<void> {
  await invoke("plugin_remove", { id }, server);
  trackersMoved.emit();
  await refreshSandboxes();
}

const COMPACT = new Intl.NumberFormat("en", { notation: "compact" });

/// "12", "1.2K"; null for none, so a new plugin never shows a 0.
export const installCount = (n: number | null | undefined): string | null => (n ? COMPACT.format(n) : null);

/// Where a listing's code is, at the commit Dray installs.
export function listingSource(l: PluginListing): string {
  const at = `https://github.com/${l.repo}/tree/${l.commit}`;
  return l.path ? `${at}/${l.path}` : at;
}
