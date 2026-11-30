import { X } from "lucide-react";
import { useEffect, useState } from "react";

import Avatar from "@/components/Avatar";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { relativeTime } from "@/lib/format";
import { invoke, listen, LOCAL, type ServerId } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { ServerInfo, ServerStatus } from "@/types/events";

const DOT: Record<ServerStatus, string> = {
  connected: "bg-green-500",
  connecting: "bg-yellow-500",
  disconnected: "bg-muted-foreground/40",
};

/// Teammates' servers (#1742), one group per team, listed by drayhq.com for
/// the account this app signed in with. No token, no pairing, no Remove:
/// leaving the team on the site is what takes one away. The switch only
/// stops this app connecting.
export function TeamServers({ servers }: { servers: ServerInfo[] }) {
  // The listing is read every minute; opening Settings reads it now, so a
  // server joined a moment ago is here.
  useEffect(() => {
    void invoke("refresh_team_servers", {}, LOCAL).catch(() => {});
  }, []);
  const teams = [...new Set(servers.map((s) => s.team!.org))];
  if (teams.length === 0) return null;
  return (
    <>
      {teams.map((org) => (
        <div key={org} className="mt-4 flex flex-col">
          <p className="pb-1 text-ui text-muted-foreground">{org}</p>
          {servers
            .filter((s) => s.team!.org === org)
            .map((server) => (
              <div key={server.id} className="flex min-h-7 items-center gap-3 py-1.5">
                <span className={cn("size-1.5 shrink-0 rounded-full", DOT[server.status])} aria-hidden />
                <div className="flex min-w-0 flex-1 flex-col gap-1">
                  <span className="truncate text-ui font-medium">{server.name}</span>
                  <span className="text-ui text-muted-foreground">
                    <span className="sr-only">{server.status}. </span>
                    {server.on && server.status === "disconnected" && server.error
                      ? server.error
                      : `${server.team!.owner ? `${server.team!.owner}'s server` : "A teammate's server"}${!server.on ? ". Off" : server.status === "connected" ? "" : ". Connecting…"}`}
                  </span>
                </div>
                <Switch
                  aria-label={`Connect to ${server.name}`}
                  checked={server.on}
                  onCheckedChange={(on) => void invoke("set_server_on", { id: server.id, on }, LOCAL).catch(console.error)}
                />
              </div>
            ))}
        </div>
      ))}
    </>
  );
}

type Device = { id: string; user: string; name: string | null; image: string | null; device: string; lastUsed: number };

/// The owner's list of teammates' devices on one of their servers, each with
/// Remove, which ends that device's access at once without the site. Draws
/// nothing while no teammate has connected.
export function TeamDevices({ server }: { server: ServerId }) {
  const [devices, setDevices] = useState<Device[]>([]);
  useEffect(() => {
    let live = true;
    const read = () =>
      void invoke<{ devices: Device[] }>("team_devices", {}, server)
        .then((answer) => live && setDevices(answer.devices))
        .catch(() => live && setDevices([]));
    read();
    const off = listen("team_changed", ({ server: from }) => {
      if (from === server) read();
    });
    return () => {
      live = false;
      void off.then((f) => f());
    };
  }, [server]);
  if (devices.length === 0) return null;
  return (
    <div className="flex flex-col gap-1">
      <span className="text-ui text-muted-foreground">Teammates&apos; devices</span>
      {devices.map((d) => (
        <div key={d.id} className="flex items-center gap-2 text-ui">
          <Avatar src={d.image} name={d.name ?? "?"} />
          <span className="min-w-0 flex-1 truncate">
            {d.name ?? "Someone who left"} <span className="text-muted-foreground">· {d.device} · {relativeTime(new Date(d.lastUsed * 1000).toISOString())}</span>
          </span>
          <Button
            variant="ghost"
            size="sm"
            aria-label={`Remove ${d.device}`}
            onClick={() => void invoke("team_forget_device", { id: d.id }, server).catch(console.error)}
          >
            <X className="size-3.5" />
          </Button>
        </div>
      ))}
    </div>
  );
}
