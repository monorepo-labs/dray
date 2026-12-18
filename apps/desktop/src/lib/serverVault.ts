import { useEffect, useSyncExternalStore } from "react";

import { invoke, listen, type ServerId } from "@/lib/transport";
import type { VaultStatus } from "@/types/events";

/// Each server's vault as it last said (#1876): whether its saved secrets
/// read now, and what keeps its key. Absent until asked or told; `null` from a
/// server too old to have a vault, whose secrets are still plain files.
const vaults = new Map<ServerId, VaultStatus | null>();
let snapshot: ReadonlyMap<ServerId, VaultStatus | null> = new Map();
const listeners = new Set<() => void>();
const asking = new Set<ServerId>();
let listening = false;

function set(server: ServerId, status: VaultStatus | null) {
  vaults.set(server, status);
  snapshot = new Map(vaults);
  listeners.forEach((l) => l());
}

/// Every connect's `live_state` carries the vault, so a server that restarted
/// locked says so the moment it is back; `vault_changed` carries an unlock.
function listenOnce() {
  if (listening) return;
  listening = true;
  void listen<{ vault?: VaultStatus }>("live_state", ({ server, payload }) => set(server, payload.vault ?? null));
  void listen<VaultStatus>("vault_changed", ({ server, payload }) => set(server, payload));
}

async function ask(server: ServerId) {
  if (vaults.has(server) || asking.has(server)) return;
  asking.add(server);
  try {
    set(server, await invoke<VaultStatus>("vault_status", {}, server));
  } catch (e) {
    if (String(e).includes("unknown command")) set(server, null);
  } finally {
    asking.delete(server);
  }
}

/// `server`'s vault, asked for on first use.
export function useVault(server: ServerId): VaultStatus | null | undefined {
  listenOnce();
  useEffect(() => void ask(server), [server]);
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => snapshot,
  ).get(server);
}

/// Whether each of `servers`' vaults is locked, as each last said.
export function useLockedVaults(servers: ServerId[]): (server: ServerId) => boolean {
  listenOnce();
  const key = servers.join(",");
  useEffect(() => {
    for (const server of key.split(",")) if (server) void ask(server);
  }, [key]);
  const known = useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => snapshot,
  );
  return (server) => known.get(server)?.state === "locked";
}

/// Unlocks `server`'s vault, or sets its passphrase where it has none. Every
/// Unlock vault card on it closes and the asks behind them go ahead.
export async function unlockVault(server: ServerId, passphrase: string): Promise<void> {
  set(server, await invoke<VaultStatus>("unlock_vault", { passphrase }, server));
}

/// Locks `server`'s passphrase vault: saved values stop reading until unlocked.
export async function lockVault(server: ServerId): Promise<void> {
  set(server, await invoke<VaultStatus>("lock_vault", {}, server));
}

/// Rewraps `server`'s vault key under `next`, once `current` opens it.
export async function changeVaultPassphrase(server: ServerId, current: string, next: string): Promise<void> {
  set(server, await invoke<VaultStatus>("change_vault_passphrase", { old: current, new: next }, server));
}

/// Deletes every secret saved on `server` and starts its vault over.
export async function resetVault(server: ServerId): Promise<void> {
  set(server, await invoke<VaultStatus>("reset_vault", {}, server));
}

/// The fewest characters a new passphrase takes, as the server checks it.
export const MIN_PASSPHRASE = 8;

/// Why a new passphrase and its repeat cannot be set yet, or null where they can.
export function passphraseProblem(passphrase: string, repeat: string): string | null {
  if (passphrase.length < MIN_PASSPHRASE) return `At least ${MIN_PASSPHRASE} characters`;
  if (passphrase !== repeat) return "Passphrases differ";
  return null;
}
