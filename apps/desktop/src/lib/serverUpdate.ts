import { compareVersions } from "@/lib/changelog";
import { remoteServers, serverName } from "@/lib/servers";
import { invoke, LOCAL, type ServerId } from "@/lib/transport";
import type { ServerInfo } from "@/types/events";

/// The CLI release each newer server feature first shipped in. A server's
/// welcome says its release, so the app can ask for an update before the
/// reader meets `unknown command`.
export const SINCE = {
  /// Agent sign-ins run on the server, and moving a bot between servers.
  signIn: "0.23.0",
  moveBot: "0.23.0",
  /// Boat keys, sign-ins and bases; and a project's bot tasks on a machine (#1861).
  boat: "0.24.0",
  botTasks: "0.24.0",
  /// A server's Boat task machines relayed to the app that asked for one (#1957).
  boatRelay: "0.27.0",
  /// Update Dray and weekly rebuilds on Boat bases (#1959).
  boatUpkeep: "0.27.0",
  /// A warm agent on a Boat task machine, for a task taking its checkout in place.
  boatWarm: "0.28.0",
  /// Instabox, Agent37 and E2B beside Boat: every `boat_*` call takes a
  /// `provider`, which an older server ignores and acts on Boat instead.
  /// cli-v0.29.0 shipped before this, so the next release is the first.
  sandboxes: "0.30.0",
  /// Several accounts on one provider: `sandbox_accounts`, and an account id
  /// in `provider`, which an older server refuses as no provider.
  sandboxAccounts: "0.30.2",
  /// omp signed in on a Cloud machine or a Boat sandbox. cli-v0.34.0 was
  /// tagged before the omp harness landed, so the next release is the first.
  omp: "0.35.0",
  /// A server updating its own agents and its sandbox bases' (#2378).
  /// cli-v0.35.3 shipped without it, so the next release is the first.
  agentUpkeep: "0.35.4",
} as const;

/// Whether `server` says it runs a release older than `since`. One that has
/// said none — This Mac, a dev build — never is.
export function olderThan(server: Pick<ServerInfo, "id" | "release"> | null | undefined, since: string): boolean {
  if (!server?.release || server.id === LOCAL) return false;
  return compareVersions(server.release, since) < 0;
}

/// [`olderThan`] by id, off the server list.
export const serverOlderThan = (id: ServerId, since: string) => olderThan(remoteServers().find((s) => s.id === id), since);

export const isUnknownCommand = (e: unknown) => String(e).includes("unknown command");

/// A server that answered `unknown command`: it predates the call. Prints as
/// its one line, so a caller's `String(e)` reads right with no change.
export class ServerTooOld extends Error {
  constructor(readonly server: ServerId) {
    super(`${serverName(server)} needs an update`);
  }
  override toString() {
    return this.message;
  }
}

/// `invoke` for a command older servers lack: their `unknown command` comes
/// back as a [`ServerTooOld`].
export function invokeNewer<T>(cmd: string, args: Record<string, unknown>, server: ServerId): Promise<T> {
  return invoke<T>(cmd, args, server).catch((e) => {
    throw isUnknownCommand(e) ? new ServerTooOld(server) : e;
  });
}

/// Asks `server` to update itself: `"restarting"`, or `"current"` where its
/// channel has nothing newer.
export const updateServer = (server: ServerId) => invoke<string>("update_server", { server }, LOCAL);
