import type { SVGProps } from "react";

import { BoatIcon, CloudIcon, LinuxIcon, MacIcon, ServersIcon, WindowsIcon } from "@/components/DrayIcons";
import type { ServerKind } from "@/types/events";

export { LaptopIcon } from "@/components/DrayIcons";

const BY_KIND: Record<ServerKind, typeof ServersIcon> = {
  mac: MacIcon,
  linux: LinuxIcon,
  windows: WindowsIcon,
  boat: BoatIcon,
  cloud: CloudIcon,
  // A machine that never said what it runs: two units in a rack.
  server: ServersIcon,
};

/// A server's type icon: its kind's, or the rack for one never seen.
export function KindIcon({ kind, ...props }: SVGProps<SVGSVGElement> & { kind: ServerKind | undefined }) {
  const Icon = BY_KIND[kind ?? "server"] ?? ServersIcon;
  return <Icon {...props} />;
}

/// The chips' line icons, the frame's own: two arcs round a point for Remote,
/// a small tree of boxes for Share servers.
export function RemoteIcon(props: SVGProps<SVGSVGElement>) {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={2} strokeLinecap="round" strokeLinejoin="round" aria-hidden {...props}>
      <circle cx="12" cy="12" r="2" />
      <path d="M16.24 7.76a6 6 0 0 1 0 8.49M7.76 16.24a6 6 0 0 1 0-8.49" />
    </svg>
  );
}

/// Remote over the reader's tailnet: three nodes, each joined to the others.
export function TailnetIcon(props: SVGProps<SVGSVGElement>) {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={2} strokeLinecap="round" strokeLinejoin="round" aria-hidden {...props}>
      <circle cx="12" cy="5.5" r="2" />
      <circle cx="5.5" cy="17.5" r="2" />
      <circle cx="18.5" cy="17.5" r="2" />
      <path d="M11 7.3 6.5 15.7M13 7.3l4.5 8.4M7.5 17.5h9" />
    </svg>
  );
}

export function ShareIcon(props: SVGProps<SVGSVGElement>) {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={2} strokeLinecap="round" strokeLinejoin="round" aria-hidden {...props}>
      <rect x="9.5" y="5" width="5" height="4" rx="1" />
      <rect x="5" y="15" width="5" height="4" rx="1" />
      <rect x="14" y="15" width="5" height="4" rx="1" />
      <path d="M12 9v3M7.5 15v-3h9v3" />
    </svg>
  );
}

/// The QR button's glyph: three finder squares and a scatter.
export function QrIcon(props: SVGProps<SVGSVGElement>) {
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden {...props}>
      <rect x="2" y="2" width="8" height="8" rx="1.5" />
      <rect x="14" y="2" width="8" height="8" rx="1.5" />
      <rect x="2" y="14" width="8" height="8" rx="1.5" />
      <rect x="14" y="14" width="3.5" height="3.5" />
      <rect x="18.5" y="18.5" width="3.5" height="3.5" />
    </svg>
  );
}
