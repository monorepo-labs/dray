import { useEffect, useMemo, useState } from "react";

import { channel } from "@/lib/channel";
import { invoke, listen, type ServerId } from "@/lib/transport";
import type { LinkState, LinkedOrg, RemoteAccess } from "@/types/events";

/// The servers' own recheck interval with drayhq.com.
const RECHECK_MS = 60_000;

const REMEMBERED = "dray.serverOrgs";

/// The org each server was last seen linked to, so a server that is off or
/// unreachable stays in its org's card rather than falling into "No
/// organization" until it answers again.
function remembered(): Record<string, LinkedOrg | null> {
  try {
    return JSON.parse(localStorage.getItem(REMEMBERED) ?? "{}");
  } catch {
    return {};
  }
}

function remember(server: ServerId, org: LinkedOrg | null) {
  const all = remembered();
  if (JSON.stringify(all[server] ?? null) === JSON.stringify(org)) return;
  localStorage.setItem(REMEMBERED, JSON.stringify({ ...all, [server]: org }));
}

/// Every listed server's link to an org at drayhq.com (#874), read from each
/// connected one now, on its `org_link_changed`, and once a minute, since a
/// change made on the site sends no event. A server too old to link answers
/// `unknown command` and reads as linked to nothing.
export function useServerOrgs(servers: { id: ServerId; connected: boolean }[]) {
  const [links, setLinks] = useState<Record<string, LinkState>>({});
  const connected = servers.filter((s) => s.connected).map((s) => s.id);
  const key = connected.join("\n");

  useEffect(() => {
    const ids = key ? key.split("\n") : [];
    let live = true;
    let unlisten: (() => void) | undefined;
    const load = (id: ServerId) =>
      void invoke<LinkState>("org_link_state", {}, id)
        .then((state) => {
          if (!live) return;
          remember(id, state.linked?.org ?? null);
          setLinks((all) => ({ ...all, [id]: state }));
        })
        .catch(() => {});
    void listen("org_link_changed", ({ server }) => {
      if (ids.includes(server)) load(server);
    }).then((off) => {
      if (!live) return off();
      unlisten = off;
    });
    ids.forEach(load);
    const timer = setInterval(() => ids.forEach(load), RECHECK_MS);
    return () => {
      live = false;
      clearInterval(timer);
      unlisten?.();
    };
  }, [key]);

  return useMemo(() => {
    const kept = remembered();
    return {
      links,
      /// The org a server is in: its live link, else the last one seen.
      orgOf: (id: ServerId): LinkedOrg | null => (links[id] ? (links[id].linked?.org ?? null) : (kept[id] ?? null)),
      /// The site that holds the links, for opening its pages.
      site: Object.values(links).find((l) => l.linked)?.linked?.site ?? null,
    };
  }, [links]);
}

/// What a control here wrote, heard by every other reader of the same value: a
/// refusal comes back to the switch that asked, while its line is drawn apart.
const written = channel<{ server: ServerId; event: string; value: unknown }>();

/// A value one server holds and announces on `event`: read while `enabled`,
/// set from the event's own payload. `null` until read, and for a server
/// too old to answer `cmd`.
function useServerValue<T>(server: ServerId, enabled: boolean, cmd: string, event: string) {
  const [value, setValue] = useState<T | null>(null);
  useEffect(() => {
    if (!enabled) return;
    let live = true;
    let unlisten: (() => void) | undefined;
    const unhear = written.subscribe((w) => {
      if (w.server === server && w.event === event) setValue(w.value as T);
    });
    void listen<T>(event, ({ payload, server: from }) => {
      if (from === server) setValue(payload);
    }).then((off) => {
      if (!live) return off();
      unlisten = off;
      void invoke<T>(cmd, {}, server)
        .then((now) => live && setValue(now))
        .catch(() => live && setValue(null));
    });
    return () => {
      live = false;
      unhear();
      unlisten?.();
    };
  }, [server, enabled, cmd, event]);
  const write = (next: T) => written.emit({ server, event, value: next });
  return [value, write] as const;
}

/// A server's Remote access: its own relay address, which a phone or another
/// machine connects to. Every server answers it now; one from before reads
/// as `null` and draws no Remote chip.
export function useRemoteAccess(server: ServerId, connected: boolean) {
  const [remote, setRemote] = useServerValue<RemoteAccess>(server, connected, "get_remote_access", "remote_access_changed");
  /// `tailscale` picks the way in along with the switch; absent keeps it.
  const set = (on: boolean, tailscale?: boolean) => {
    if (!remote) return;
    const way = tailscale ?? remote.tailscale ?? false;
    const keeps = on && way === (remote.tailscale ?? false);
    const used = (remote.used ?? true) || on;
    setRemote({ on, tailscale: way, address: keeps ? remote.address : null, error: null, need: null, used });
    void invoke<RemoteAccess>("set_remote_access", { on, tailscale }, server)
      .then(setRemote)
      .catch((e) => setRemote({ ...remote, error: String(e) }));
  };
  return [remote, set] as const;
}

type Sharing = { on: boolean; machines: { id: string; name: string }[] };

/// Whether what connects to this server reaches the servers it reaches too
/// (#847), through it.
export function useSharing(server: ServerId, connected: boolean) {
  const [sharing, setSharing] = useServerValue<Sharing>(server, connected, "share_machines", "machines_shared");
  const set = (on: boolean) => {
    if (!sharing) return;
    setSharing({ ...sharing, on });
    void invoke<Sharing>("set_share_machines", { on }, server)
      .then(setSharing)
      .catch((e) => {
        setSharing(sharing);
        console.error(e);
      });
  };
  return [sharing?.on ?? null, set] as const;
}
