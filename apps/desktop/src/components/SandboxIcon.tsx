import { useEffect } from "react";

import { BoatIcon } from "@/components/DrayIcons";
import { isPlugin, providerLabel, type SandboxProvider } from "@/lib/byoBoat";
import { ensurePluginMarket, usePluginIcon } from "@/lib/pluginMarket";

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
    default:
      return <PluginMark provider={provider} className={className} />;
  }
}

/// A plugin's mark from its marketplace listing, else its name's first letter.
/// An `<svg>` either way, so every `[&>svg]` size rule a caller sets holds.
function PluginMark({ provider, className }: { provider: SandboxProvider; className?: string }) {
  const icon = usePluginIcon(provider);
  useEffect(() => {
    if (isPlugin(provider)) ensurePluginMarket();
  }, [provider]);
  if (icon) {
    return (
      <svg viewBox="0 0 24 24" aria-hidden className={className}>
        <image href={icon} width="24" height="24" preserveAspectRatio="xMidYMid meet" />
      </svg>
    );
  }
  return <LetterIcon letter={providerLabel(provider).slice(0, 1).toUpperCase()} className={className} />;
}

/// A plugin's mark (#2247): its name's first letter on the tile the others use.
function LetterIcon({ letter, className }: { letter: string; className?: string }) {
  return (
    <svg viewBox="0 0 24 24" aria-hidden className={className}>
      <rect x="3" y="3" width="18" height="18" rx="5" fill="currentColor" />
      <text x="12" y="17" textAnchor="middle" fontSize="14" fontWeight="700" fill="var(--card)" fontFamily="inherit">
        {letter}
      </text>
    </svg>
  );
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
