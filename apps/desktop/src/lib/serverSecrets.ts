import { useEffect, useSyncExternalStore } from "react";

import { wakeIfAsleep } from "@/lib/boat";
import { IS_MAC } from "@/lib/platform";
import { serverName, useServers } from "@/lib/servers";
import { useLockedVaults, useVault } from "@/lib/serverVault";
import { invoke, listen, LOCAL, serverOfSession, type ServerId } from "@/lib/transport";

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
    // A build before the vault lists names but can't seal one for another
    // machine, so it is no source; `vault_status` is what tells the two apart.
    const sealing = await invoke("vault_status", {}, server).then(
      () => true,
      (e) => (String(e).includes("unknown command") ? false : Promise.reject(e)),
    );
    const list = sealing ? await invoke<{ name: string }[]>("list_secrets", {}, server) : [];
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

/// A name saved on another connected machine, for the card's vault menu.
export type SavedElsewhere = { name: string; server: ServerId; locked: boolean };

/// Every other connected machine the card's machine `here` can take a value
/// from, with each one's saved names, read on first use. `withHere` counts
/// `here` among them, for a card whose own names are another machine's.
function useOthers(here: ServerId, withHere = false): { machines: ServerId[]; known: ReadonlyMap<ServerId, string[]>; locked: (s: ServerId) => boolean } {
  listenOnce();
  // A card's machine from before the vault mints no key to seal to.
  const takes = useVault(here) != null;
  const servers = useServers();
  const machines: ServerId[] = takes
    ? [LOCAL, ...servers.filter((s) => !s.cloud && s.status === "connected").map((s) => s.id)].filter((s) => withHere || s !== here)
    : [];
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
  return { machines, known, locked: useLockedVaults(machines) };
}

/// Every other connected machine with `name` saved, this one first: Use from's menu.
export function useHolders(here: ServerId): (name: string) => ServerId[] {
  const { machines, known, locked } = useOthers(here);
  // A locked vault can't seal, so it comes last and is never the one offered.
  return (name) => machines.filter((m) => known.get(m)?.includes(name)).sort((a, b) => Number(locked(a)) - Number(locked(b)));
}

/// Every name saved on another machine the card can take one from, machine
/// by machine in the order Use from offers them. `withHere` lists `here`'s
/// too: a bot's card offering its task machine's copy draws that machine's
/// names as the card's own, so the bot's machine is one more to seal from.
export function useSavedElsewhere(here: ServerId, withHere = false): SavedElsewhere[] {
  const { machines, known, locked } = useOthers(here, withHere);
  return machines.flatMap((server) => (known.get(server) ?? []).map((name) => ({ name, server, locked: locked(server) })));
}

/// Seals `saved`, kept on `from`, to the key the card `requestId` mints on
/// the machine the value is for, under the `name` the card asked for, and
/// answers the card with it. The value never reaches this app.
export async function sealFrom(sessionId: string, requestId: string, name: string, from: ServerId, saved = name) {
  // The key is minted on the card's machine, so a stopped sandbox wakes
  // first, as it does for a pasted value.
  await wakeIfAsleep(serverOfSession(sessionId));
  const publicKey = await invoke<string>("secret_delivery_key", { sessionId, requestId });
  // The keeping machine says "that machine"; the reader knows it by name.
  const sealed = await invoke("seal_secret_for", { name: saved, publicKey, asked: name }, from).catch((e) => {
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
