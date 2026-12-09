import { BoatIcon } from "@/components/DrayIcons";
import type { SandboxProvider } from "@/lib/byoBoat";

/// A sandbox provider's mark, wherever a machine on it is named. Boat's is
/// Dray's own drawing; the rest are plain shapes until each gets one.
export default function SandboxIcon({ provider, className }: { provider: SandboxProvider; className?: string }) {
  switch (provider) {
    case "boat":
      return <BoatIcon className={className} />;
    case "instabox":
      return <CubeIcon className={className} />;
    case "agent37":
      return <TerminalIcon className={className} />;
    case "e2b":
      return <BracketsIcon className={className} />;
  }
}

export function CubeIcon({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 24 24" aria-hidden className={className}>
      <path d="M12 2 21 6.5v11L12 22l-9-4.5v-11z" fill="currentColor" />
      <path d="M3.5 7 12 11.3 20.5 7M12 11.3V21.5" fill="none" stroke="var(--card)" strokeWidth="1.6" />
    </svg>
  );
}

export function TerminalIcon({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 24 24" aria-hidden className={className}>
      <rect x="3" y="3" width="18" height="18" rx="5" fill="currentColor" />
      <path d="m8 9 3 3-3 3M13 15h3" fill="none" stroke="var(--card)" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

function BracketsIcon({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 24 24" aria-hidden className={className}>
      <rect x="3" y="3" width="18" height="18" rx="5" fill="currentColor" />
      <path d="M10 8H8.5v8H10M14 8h1.5v8H14" fill="none" stroke="var(--card)" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}
