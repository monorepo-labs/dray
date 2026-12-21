import { BoatIcon, LaptopIcon, ServersIcon } from "@/components/DrayIcons";
import { serverName, useServers } from "@/lib/servers";
import { LOCAL, type ServerId } from "@/lib/transport";

/// A machine as the vault draws it: the laptop for this one, the boat for a
/// sandbox, the rack for any other server.
export default function MachineIcon({ server, className }: { server: ServerId; className?: string }) {
  const kind = useServers().find((s) => s.id === server)?.kind;
  const Icon = server === LOCAL ? LaptopIcon : kind === "boat" ? BoatIcon : ServersIcon;
  return <Icon className={className} aria-hidden />;
}

/// [`MachineIcon`] for a machine known by the name a closed card recorded.
export function MachineIconNamed({ name, className }: { name: string; className?: string }) {
  const server = useServers().find((s) => serverName(s.id) === name)?.id;
  return <MachineIcon server={server ?? (name === "Mac" || name === "this machine" ? LOCAL : name)} className={className} />;
}
