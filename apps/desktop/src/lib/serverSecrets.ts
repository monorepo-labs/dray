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

async function read(server: ServerId) {
  if (reading.has(server)) return;
  reading.add(server);
  try {
    const list = await invoke<{ name: string }[]>("list_secrets", {}, server);
    set(server, list.map((s) => s.name));
  } catch {
    set(server, []);
  } finally {
    reading.delete(server);
  }
}

function listenOnce() {
  if (listening) return;
  listening = true;
  void listen("secrets_changed", ({ server }) => void read(server));
  void listen("live_state", ({ server }) => {
    if (names.has(server)) void read(server);
  });
}

/// Another connected machine with `name` saved, this one first, or null.
/// `here` is the card's own machine, which the card already offers.
export function useSavedElsewhere(name: string, here: ServerId): ServerId | null {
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
  return machines.find((m) => known.get(m)?.includes(name)) ?? null;
}

/// A machine as the card's Use from names it: the Mac by kind, any other by
/// its name in the server list.
export function machineLabel(server: ServerId): string {
  if (server === LOCAL) return IS_MAC ? "Mac" : "this machine";
  return serverName(server);
}
