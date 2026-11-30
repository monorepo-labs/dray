import type { SVGProps } from "react";

import type { ServerKind } from "@/types/events";

type Glyph = (props: SVGProps<SVGSVGElement>) => React.JSX.Element;

const svg = (body: React.ReactNode): Glyph =>
  function Icon(props) {
    return (
      <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden {...props}>
        {body}
      </svg>
    );
  };

/// The machine this app runs on.
export const LaptopIcon = svg(
  <>
    <rect x="4" y="4" width="16" height="11" rx="2" />
    <path d="M1.5 18h21l-1 2h-19z" />
  </>,
);

/// Another Mac: a Mac mini seen from the front.
const MacIcon = svg(
  <>
    <rect x="2" y="8" width="20" height="9" rx="3" />
    <circle cx="6" cy="12.5" r="1" className="fill-[var(--server-tile)]" />
    <rect x="6" y="18.5" width="12" height="1.5" rx="0.75" />
  </>,
);

const LinuxIcon = svg(
  <>
    <path d="M12 2c2.2 0 3.6 2 3.6 4.6 0 1.6.5 2.6 1.6 4 1.4 1.8 2.8 3.6 2.8 6.2 0 1.6-.8 2.6-2 2.6-.9 0-1.4-.6-2.2-.6H8.2c-.8 0-1.3.6-2.2.6-1.2 0-2-1-2-2.6 0-2.6 1.4-4.4 2.8-6.2 1.1-1.4 1.6-2.4 1.6-4C8.4 4 9.8 2 12 2z" />
    <circle cx="10.4" cy="7" r="0.9" className="fill-[var(--server-tile)]" />
    <circle cx="13.6" cy="7" r="0.9" className="fill-[var(--server-tile)]" />
  </>,
);

const WindowsIcon = svg(
  <>
    <rect x="3" y="3" width="8.5" height="8.5" rx="1" />
    <rect x="12.5" y="3" width="8.5" height="8.5" rx="1" />
    <rect x="3" y="12.5" width="8.5" height="8.5" rx="1" />
    <rect x="12.5" y="12.5" width="8.5" height="8.5" rx="1" />
  </>,
);

const BoatIcon = svg(
  <>
    <path d="M11 2v13H4z" />
    <path d="M13 4l7 11h-7z" />
    <path d="M2 17h20l-2.5 4.5h-15z" />
  </>,
);

const CloudIcon = svg(<path d="M7 19a5 5 0 0 1-.6-9.96A6.5 6.5 0 0 1 19 9.5a4.75 4.75 0 0 1-.5 9.5z" />);

/// A machine that never said what it runs: two units in a rack.
const ServerIcon = svg(
  <>
    <rect x="2" y="3" width="20" height="8" rx="2.5" />
    <rect x="2" y="13" width="20" height="8" rx="2.5" />
    <circle cx="6.5" cy="7" r="1.3" className="fill-[var(--server-tile)]" />
    <circle cx="6.5" cy="17" r="1.3" className="fill-[var(--server-tile)]" />
  </>,
);

const BY_KIND: Record<ServerKind, Glyph> = {
  mac: MacIcon,
  linux: LinuxIcon,
  windows: WindowsIcon,
  boat: BoatIcon,
  cloud: CloudIcon,
  server: ServerIcon,
};

/// A server's type icon: its kind's, or the rack for one never seen.
export function KindIcon({ kind, ...props }: SVGProps<SVGSVGElement> & { kind: ServerKind | undefined }) {
  const Icon = BY_KIND[kind ?? "server"] ?? ServerIcon;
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
