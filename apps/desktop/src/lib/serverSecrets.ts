import { useEffect, useSyncExternalStore } from "react";

import { IS_MAC } from "@/lib/platform";
import { serverName, useServers } from "@/lib/servers";
import { invoke, listen, LOCAL, type ServerId } from "@/lib/transport";

/// The names each connected machine has saved, never a value, so a card on
/// one machine can offer a secret saved on another. Read on first use and
/// again whenever that machine says its list moved or reconnects.
const names = new Map<ServerId, string[]>();
let snapshot: ReadonlyMap<ServerId, string[]> = new Map();
const listeners = new Set<() => void>();
const reading = new Set<ServerId>();
let listening = false;

function set(server: ServerId, list: string[]) {
  names.set(server, list);
  snapshot = new Map(names);
  listeners.forEach((l) => l());
}

/// A machine that does not answer, as one mid-restart, is asked again a few
/// times rather than read as holding nothing for the rest of the run.
async function read(server: ServerId, tries = 3) {
  if (reading.has(server)) return;
  reading.add(server);
  try {
    const list = await invoke<{ name: string }[]>("list_secrets", {}, server);
    set(server, list.map((s) => s.name));
  } catch {
    if (tries > 1) setTimeout(() => void read(server, tries - 1), 5000);
  } finally {
    reading.delete(server);
  }
}

function listenOnce() {
  if (listening) return;
  listening = true;
  void listen("secrets_changed", ({ server }) => void read(server));
  // A reconnect is a restart, maybe of an older list; an unlock seals in plain files.
  void listen("live_state", ({ server }) => void read(server));
  void listen("vault_changed", ({ server }) => void read(server));
}

/// Another connected machine with `name` saved, this one first, or null.
/// `here` is the card's own machine, which the card already offers.
export function useSavedElsewhere(name: string, here: ServerId): ServerId | null {
  return useElsewhere(here)(name);
}

/// [`useSavedElsewhere`] for a card with a row per name: one lookup, asked per name.
export function useElsewhere(here: ServerId): (name: string) => ServerId | null {
  listenOnce();
  const machines: ServerId[] = [
    LOCAL,
    ...useServers()
      .filter((s) => !s.cloud && s.status === "connected")
      .map((s) => s.id),
  ].filter((s) => s !== here);
  const key = machines.join(",");
  useEffect(() => {
    for (const server of key.split(",")) if (server && !names.has(server)) void read(server);
  }, [key]);
  const known = useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => snapshot,
  );
  return (name) => machines.find((m) => known.get(m)?.includes(name)) ?? null;
}

/// Seals `name`, saved on `from`, to the key the card `requestId` mints on
/// the machine the value is for, and answers the card with it. The value
/// never reaches this app.
export async function sealFrom(sessionId: string, requestId: string, name: string, from: ServerId) {
  const publicKey = await invoke<string>("secret_delivery_key", { sessionId, requestId });
  // The keeping machine says "that machine"; the reader knows it by name.
  const sealed = await invoke("seal_secret_for", { name, publicKey }, from).catch((e) => {
    throw String(e).replace("that machine", machineLabel(from));
  });
  return { requestId, sealed, machine: machineLabel(from) };
}

/// A machine as the card's Use from names it: the Mac by kind, any other by
/// its name in the server list.
export function machineLabel(server: ServerId): string {
  if (server === LOCAL) return IS_MAC ? "Mac" : "this machine";
  return serverName(server);
}
