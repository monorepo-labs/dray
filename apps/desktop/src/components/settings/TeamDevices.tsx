import { X } from "lucide-react";
import { useEffect, useState } from "react";

import Avatar from "@/components/Avatar";
import { Button } from "@/components/ui/button";
import { relativeTime } from "@/lib/format";
import { invoke, listen, type ServerId } from "@/lib/transport";

type Device = { id: string; user: string; name: string | null; image: string | null; device: string; lastUsed: number };

/// Under a server the reader owns: teammates' devices on it (#1742), each with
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
      {devices.map((d) => (
        <div key={d.id} className="flex items-center gap-2">
          <Avatar src={d.image} name={d.name ?? "?"} />
          <span className="min-w-0 flex-1 truncate">
            <span className="text-foreground">{d.name ?? "Someone who left"}</span> · {d.device} ·{" "}
            {relativeTime(new Date(d.lastUsed * 1000).toISOString())}
          </span>
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label={`Remove ${d.name ?? "this teammate"}'s ${d.device}`}
            onClick={() => void invoke("team_forget_device", { id: d.id }, server).catch(console.error)}
          >
            <X className="size-3.5" />
          </Button>
        </div>
      ))}
    </div>
  );
}
