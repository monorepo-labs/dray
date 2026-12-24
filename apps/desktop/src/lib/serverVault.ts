import { useEffect, useReducer, useSyncExternalStore } from "react";

import { invoke, listen, type ServerId } from "@/lib/transport";
import { waitIn } from "@/lib/vaultWait";
import type { VaultStatus } from "@/types/events";

/// Each server's vault as it last said (#1876): whether its saved secrets
/// read now, and what keeps its key. Absent until asked or told; `null` from a
/// server too old to have a vault, whose secrets are still plain files.
const vaults = new Map<ServerId, VaultStatus | null>();
let snapshot: ReadonlyMap<ServerId, VaultStatus | null> = new Map();
const listeners = new Set<() => void>();
const asking = new Set<ServerId>();
let listening = false;

/// When each vault takes a passphrase again, on `performance.now()`'s clock.
/// Keyed by server, or by `taskVault` for a machine only its task's card reaches.
const waits = new Map<string, number>();

const until = (seconds: number) => performance.now() + seconds * 1000;

function set(server: ServerId, status: VaultStatus | null) {
  if (status?.retryIn) waits.set(server, until(status.retryIn));
  else waits.delete(server);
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

/// The key a relayed card's task machine waits under: its own server says
/// nothing of its vault here, so its refusal is all there is to go on.
export function taskVault(machineId: string): string {
  return `task:${machineId}`;
}

const secondsLeft = (vault: string) => Math.max(0, Math.ceil(((waits.get(vault) ?? 0) - performance.now()) / 1000));

/// Whether `error` is a vault refusing tries for now, starting its countdown.
/// A server's own status knows the wait to the second, so it is left alone.
export function noteWait(vault: string, error: unknown): boolean {
  const seconds = waitIn(error);
  if (seconds === null) return false;
  if (secondsLeft(vault) === 0) {
    waits.set(vault, until(seconds));
    listeners.forEach((l) => l());
  }
  return true;
}

/// Seconds until `vault` takes a passphrase again, counting down; 0 where it does now.
export function useVaultWait(vault: string): number {
  listenOnce();
  useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => waits.get(vault),
  );
  const [, tick] = useReducer((n: number) => n + 1, 0);
  const left = secondsLeft(vault);
  // Every render sets the next tick, so one fired early is only asked again.
  useEffect(() => {
    if (left === 0) return;
    const timer = setTimeout(tick, (waits.get(vault) ?? 0) - performance.now() - (left - 1) * 1000);
    return () => clearTimeout(timer);
  });
  return left;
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
