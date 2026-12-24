import { useSyncExternalStore } from "react";

import { channel } from "@/lib/channel";
import { networkOffline, subscribeNetwork } from "@/lib/network";
import { MACHINE } from "@/lib/platform";
import { invoke, listen, LOCAL, serverOfPath, type ServerId } from "@/lib/transport";
import type { Provider, ServerInfo } from "@/types/events";

/// The remote servers this app holds a connection to, as Rust last said. A
/// module store: the sidebar, the picker, the header and Settings all read it,
/// and a second copy could draw one server connected in one place and not in
/// another. This Mac is not on it; its server is `local`, below.
let servers: ServerInfo[] = [];
/// This Mac's background server. Read by its Settings row alone: calls to it
/// wait out a restart rather than failing, so nothing else dims for one.
let local: ServerInfo | null = null;
let started = false;
const changed = channel<void>();

function start() {
  if (started) return;
  started = true;
  void listen<ServerInfo | null>("local_server_changed", ({ payload, server }) => {
    if (server !== LOCAL) return;
    const was = local;
    local = payload;
    changed.emit();
    // This Mac's server loses its watches on a restart as a remote one does,
    // and `servers_changed` below never carries it.
    if (payload?.status === "connected" && was && was.status !== "connected") rearm(LOCAL);
  }).then(() => invoke<ServerInfo | null>("local_server", {}, LOCAL).then((now) => {
    local ??= now;
    changed.emit();
  }).catch(() => {}));
  // Listen first, so a change landing during the read is not lost under it —
  // and once one has landed, the read's older answer is not wanted at all.
  // A fresh list, so every reader of the lines below draws again.
  subscribeNetwork(() => {
    servers = servers.slice();
    changed.emit();
  });
  let heard = false;
  void listen<ServerInfo[]>("servers_changed", ({ payload, server }) => {
    if (server !== LOCAL) return;
    heard = true;
    const was = servers;
    servers = payload;
    changed.emit();
    // A server that restarted lost every watch it held, and nothing on screen
    // changed to arm them again.
    for (const s of payload) {
      if (s.status === "connected" && was.find((w) => w.id === s.id)?.status !== "connected") rearm(s.id);
    }
  }).then(() =>
    invoke<ServerInfo[]>("list_servers", {}, LOCAL)
      .then((list) => {
        if (heard) return;
        servers = list;
        changed.emit();
      })
      // A build with no remote support — a plain browser on a dray-serve —
      // answers `unknown command`, which is a list of none.
      .catch(() => {}),
  );
}

export function subscribeServers(listener: () => void): () => void {
  start();
  return changed.subscribe(listener);
}

export const remoteServers = (): ServerInfo[] => servers;

export function useServers(): ServerInfo[] {
  return useSyncExternalStore(subscribeServers, remoteServers, remoteServers);
}

const localServer = (): ServerInfo | null => local;

export function useLocalServer(): ServerInfo | null {
  return useSyncExternalStore(subscribeServers, localServer, localServer);
}

/// What the reader calls a server: its name, "This Mac" ("This machine" off a
/// Mac) — the machine the app runs on — or "Cloud" for every Dray Cloud
/// machine, which the reader never picks one by one.
/// A sandbox provider's name, kept here rather than taken from `byoBoat`,
/// which reads this file.
let PROVIDER_NAMES: Record<Provider, string> = { boat: "Boat", instabox: "Instabox", agent37: "Agent37", e2b: "E2B" };

/// Names plugins (#2247) beside the built-in providers, as `byoBoat` reads them.
export function nameProviders(plugins: Record<Provider, string>) {
  PROVIDER_NAMES = { ...plugins, boat: "Boat", instabox: "Instabox", agent37: "Agent37", e2b: "E2B" };
}

export function serverName(id: ServerId): string {
  if (id === LOCAL) return `This ${MACHINE}`;
  const server = servers.find((s) => s.id === id);
  // A task's machine is one of many and reads as Cloud; a bot's is its own,
  // named for its bot.
  if (server?.cloud && !server.cloudBot) return server.provider ? (PROVIDER_NAMES[server.provider] ?? server.provider) : server.kind === "boat" ? "Boat" : "Cloud";
  return server?.name ?? id;
}

/// The name a machine is saved under, which is what the app's core writes in an
/// error: [serverName] shows a task's machine as its provider instead.
export function savedName(id: ServerId): string {
  return servers.find((s) => s.id === id)?.name ?? id;
}

/// A project's name where only text fits, with its machine after it where that
/// is one remote server. `null` is a project spanning several, which names none.
export function projectLabel(name: string, server: ServerId | null): string {
  return server === null || server === LOCAL ? name : `${name}-${serverName(server)}`;
}

/// Whether `id` can be asked anything right now. Local always can: a call to
/// it waits for its server to come back.
export function serverConnected(id: ServerId): boolean {
  return id === LOCAL || servers.some((s) => s.id === id && s.status === "connected");
}

/// A Dray Cloud machine. Dray's own service rather than a server the reader
/// added, so it never reads as stopped or offline: a send wakes it.
export const cloudServer = (id: ServerId): boolean => servers.some((s) => s.id === id && s.cloud);
/// The Cloud machine the reader's bots share.
export const cloudBotServer = (id: ServerId): boolean => servers.some((s) => s.id === id && s.cloudBot);

/// Whether `id` should read as unreachable: not connected, and no cloud machine.
export const shownOffline = (id: ServerId): boolean => !serverConnected(id) && !cloudServer(id);

/// How to reach `id` through the server the app follows it by (#1660), a
/// bot's task machine on that bot's server; null for any server added here.
export function relayOf(id: ServerId): { parent: ServerId; machine: string } | null {
  const s = servers.find((s) => s.id === id);
  return s?.via && s.viaMachine ? { parent: s.via, machine: s.viaMachine } : null;
}

/// A remote's connection state; `undefined` for This Mac and a server no
/// longer listed.
export const serverStatus = (id: ServerId) => servers.find((s) => s.id === id)?.status;

/// Whether a remote that is not connected is down because this machine is
/// offline, which no server is to blame for. One turned off is its own reason.
const awayFrom = (server: ServerInfo): boolean => server.on && networkOffline();

/// The first half of a not-connected server's line: the server, or this
/// machine when it is the one without a network — the same words for every
/// server then.
export const offlineSubject = (server: ServerInfo): string =>
  awayFrom(server) ? "You're offline" : `${server.name} is offline`;

/// Why a remote that is not connected is not: its own words where it gave
/// any, a stopped sandbox's note before them. `null` where nothing was said,
/// and while offline, when its words are only the network failing.
export function offlineReason(server: ServerInfo): string | null {
  if (!server.on) return "turned off";
  if (server.status === "connecting") return "Reconnecting…";
  if (awayFrom(server)) return null;
  return server.boat?.note ?? server.error;
}

/// One line naming a server that is not connected and why, for a tooltip.
/// `null` for one that is, and for This Mac, whose calls wait out a restart.
export function offlineLine(id: ServerId): string | null {
  const server = servers.find((s) => s.id === id);
  if (!server || server.status === "connected" || server.cloud) return null;
  const reason = offlineReason(server);
  return reason ? `${offlineSubject(server)} · ${reason}` : offlineSubject(server);
}

/// `prev` with `server`'s share replaced by `next`, which is how a list merged
/// from several servers takes one server's fresh answer. Local stays first and
/// the rest keep the server list's order, never the order they answered in.
export function mergeFrom<T>(
  prev: T[],
  server: ServerId,
  next: T[],
  pathOf: (item: T) => string,
  order: ServerId[] = servers.map((s) => s.id),
): T[] {
  const others = prev.filter((item) => serverOfPath(pathOf(item)) !== server);
  const rank = (id: ServerId) => (id === LOCAL ? -1 : order.includes(id) ? order.indexOf(id) : order.length);
  const own = rank(server);
  const after = others.findIndex((item) => rank(serverOfPath(pathOf(item))) > own);
  return after === -1 ? [...others, ...next] : [...others.slice(0, after), ...next, ...others.slice(after)];
}

const armed = new Map<string, Set<ServerId>>();
/// Each scope's last path list, kept to re-arm a server that reconnects.
const watched = new Map<string, string[]>();

const queues = new Map<string, Promise<unknown>>();

/// Runs `job` after every earlier watch request for `scope`: each one replaces
/// a server's whole set, so they must land in the order they were asked.
function queued(scope: string, job: () => Promise<unknown> | undefined): Promise<unknown> {
  const next = (queues.get(scope) ?? Promise.resolve()).then(job).catch(() => {});
  queues.set(scope, next);
  return next;
}

const connected = channel<ServerId>();

/// Hears a server's socket come up, This Mac's included: a new socket holds
/// nothing the old one was told.
export function onServerConnected(listener: (server: ServerId) => void): () => void {
  start();
  return connected.subscribe(listener);
}

/// Read when the job runs, not when it is queued, so a re-arm sends the
/// newest set rather than the one open when the server came back.
function rearm(server: ServerId) {
  connected.emit(server);
  for (const scope of watched.keys()) {
    void queued(scope, () => {
      const list = (watched.get(scope) ?? []).filter((path) => serverOfPath(path) === server);
      return list.length ? invoke("watch_docs", { scope, paths: list }, server) : undefined;
    });
  }
}

/// `watch_docs` across servers: each server is handed its own share of
/// `paths`, and one armed before with no share now is disarmed, or it would
/// go on watching a set nothing on screen holds.
export function watchDocs(scope: string, paths: string[]): Promise<unknown> {
  watched.set(scope, paths);
  return queued(scope, () => {
    const by = new Map<ServerId, string[]>();
    for (const path of paths) {
      const server = serverOfPath(path);
      by.set(server, [...(by.get(server) ?? []), path]);
    }
    for (const server of armed.get(scope) ?? []) if (!by.has(server)) by.set(server, []);
    if (!by.size) by.set(LOCAL, []);
    armed.set(scope, new Set([...by].flatMap(([server, list]) => (list.length ? [server] : []))));
    return Promise.all(
      [...by].map(([server, list]) => invoke("watch_docs", { scope, paths: list }, server).catch(() => {})),
    );
  });
}
