import { useEffect, useState, useSyncExternalStore } from "react";

import { channel } from "@/lib/channel";
import { invoke, listen, LOCAL, serverOfPath, type ServerId } from "@/lib/transport";
import type { Author, TeamMember } from "@/types/events";

/// Who is in a server's team and who this app is there (#1742), as the
/// server's `team_members` answers. `you` is `null` on a server of one whose
/// owner never signed in, which draws exactly as before teams.
export type Team = {
  members: TeamMember[];
  ownerId: string | null;
  you: Author | null;
  /// This app holds the server's token rather than a teammate's device key.
  owner: boolean;
};

const EMPTY: Team = { members: [], ownerId: null, you: null, owner: true };
const teams = new Map<ServerId, Team>();
const asked = new Set<ServerId>();
const changed = channel<void>();

async function load(server: ServerId) {
  try {
    const team = await invoke<Team>("team_members", {}, server);
    teams.set(server, { ...EMPTY, ...team, members: team.members ?? [] });
  } catch {
    // A server from before teams answers `unknown command`: no team there.
    teams.set(server, EMPTY);
  }
  changed.emit();
}

let listening = false;
function follow() {
  if (listening) return;
  listening = true;
  // A member joining or leaving, a role changed, a device removed.
  void listen("team_changed", ({ server }) => {
    if (asked.has(server)) void load(server);
  });
}

/// A server's team, loaded on first use and kept current on `team_changed`.
export function useTeam(server: ServerId): Team {
  useEffect(() => {
    follow();
    if (!asked.has(server)) {
      asked.add(server);
      void load(server);
    }
  }, [server]);
  return useSyncExternalStore(changed.subscribe, () => teams.get(server) ?? EMPTY);
}

/// Reads a server's team again, as a reconnect does: a teammate's app learns
/// who it is from the welcome only once admitted.
export function reloadTeam(server: ServerId) {
  if (asked.has(server)) void load(server);
}

/// The account's teams and the invites waiting for it, as drayhq.com lists
/// them through the local server (`account_teams`).
export type AccountTeams = {
  site: string;
  teams: { id: string; name: string; slug: string; role: string; members: number }[];
  invites: { id: string; role: string; orgName: string; inviterName: string | null }[];
};

/// [`AccountTeams`], read on mount and again whenever the window comes back,
/// since an invite is accepted in the browser. Empty signed out.
export function useAccountTeams(): AccountTeams | null {
  const [teams, setTeams] = useState<AccountTeams | null>(null);
  useEffect(() => {
    let live = true;
    const read = () =>
      void invoke<AccountTeams>("account_teams", {}, LOCAL)
        .then((t) => live && setTeams(t))
        .catch(() => {});
    read();
    window.addEventListener("focus", read);
    return () => {
      live = false;
      window.removeEventListener("focus", read);
    };
  }, []);
  return teams;
}

/// Whether the server has anyone besides its owner, which is when faces are drawn.
export function isShared(team: Team): boolean {
  return team.members.length > 1;
}

/// The member an id names, or the owner for `null`, which is who wrote
/// anything recorded without an author.
export function memberOf(team: Team, id: string | null | undefined): TeamMember | null {
  const wanted = id ?? team.ownerId;
  return team.members.find((m) => m.id === wanted) ?? null;
}

/// The teammate whose task this is, where the reader may only read it: on a
/// server they reach as a member, a task someone else started. A bot's chat
/// is the team's, and the owner drives everything, so both answer `null`.
export function useReadOnlyFor(
  item: { cwd: string; createdBy?: string | null } | null | undefined,
  botChat: boolean,
): TeamMember | null {
  const team = useTeam(item ? serverOfPath(item.cwd) : LOCAL);
  if (!item || botChat || team.owner || !isShared(team)) return null;
  if (item.createdBy != null && item.createdBy === team.you?.id) return null;
  return memberOf(team, item.createdBy) ?? { id: item.createdBy ?? "", name: "A teammate", image: null, role: "member" };
}

/// Whether `id` (`null` the owner) is this app's own account there.
export function isMe(team: Team, id: string | null | undefined): boolean {
  if (team.owner) return id == null || id === team.you?.id;
  return id != null && id === team.you?.id;
}
