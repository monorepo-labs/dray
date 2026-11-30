import { useId, type ReactNode, type SVGProps } from "react";

type Glyph = (props: SVGProps<SVGSVGElement>) => React.JSX.Element;

/// A filled glyph from Paper's Settings frames. `holes` are drawn in black
/// into a mask rather than painted in a background colour, so the cut shows
/// whatever sits behind it: a hovered or picked sidebar row, a tile.
const glyph = (body: ReactNode, holes?: ReactNode): Glyph =>
  function Icon(props) {
    // useId's colons would end `url(#…)` early.
    const mask = useId().replace(/[^\w-]/g, "");
    return (
      <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden {...props}>
        {holes && (
          <mask id={mask}>
            <rect width="24" height="24" fill="#fff" />
            <g fill="#000">{holes}</g>
          </mask>
        )}
        <g mask={holes ? `url(#${mask})` : undefined}>{body}</g>
      </svg>
    );
  };

export const ServersIcon = glyph(
  <>
    <rect x="2" y="3" width="20" height="8" rx="2.5" />
    <rect x="2" y="13" width="20" height="8" rx="2.5" />
  </>,
  <>
    <circle cx="6.5" cy="7" r="1.3" />
    <circle cx="6.5" cy="17" r="1.3" />
  </>,
);

export const AgentsIcon = glyph(
  <rect x="3" y="3" width="18" height="18" rx="5" />,
  <path d="m8 9 3 3-3 3M13 15h3" fill="none" stroke="#000" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />,
);

export const VaultIcon = glyph(
  <>
    <path d="M7 10V7a5 5 0 0 1 10 0v3" fill="none" stroke="currentColor" strokeWidth="2.4" />
    <rect x="4" y="10" width="16" height="12" rx="3" />
  </>,
  <circle cx="12" cy="16" r="1.6" />,
);

export const TranscriptionIcon = glyph(
  <>
    <rect x="8" y="2" width="8" height="13" rx="4" />
    <path d="M5 11a7 7 0 0 0 14 0M12 18v4" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" />
  </>,
);

export const AppearanceIcon = glyph(
  <circle cx="12" cy="12" r="10" />,
  <>
    <circle cx="8" cy="9" r="1.8" />
    <circle cx="13" cy="7" r="1.8" />
    <circle cx="17" cy="11" r="1.8" />
    <circle cx="12.5" cy="16.5" r="2.6" />
  </>,
);

export const SpacesIcon = glyph(
  <>
    <rect x="2" y="7" width="15" height="15" rx="3.5" />
    <path d="M7 4.5A2.5 2.5 0 0 1 9.5 2h10A2.5 2.5 0 0 1 22 4.5v10a2.5 2.5 0 0 1-2.5 2.5H19V8a3 3 0 0 0-3-3H7z" />
  </>,
);

export const IntegrationsIcon = glyph(
  <>
    <rect x="2" y="2" width="9" height="9" rx="2.5" />
    <rect x="13" y="2" width="9" height="9" rx="4.5" />
    <rect x="2" y="13" width="9" height="9" rx="2.5" />
    <rect x="13" y="13" width="9" height="9" rx="2.5" />
  </>,
);

export const ShortcutsIcon = glyph(<path d="M13.5 1.5 4 13.5h6.5l-1 9 9.5-12h-6.5z" />);

/// Also a switch, so the Island tab's on/off row takes it too.
export const IslandIcon = glyph(<rect x="2" y="7" width="20" height="10" rx="5" />, <circle cx="17" cy="12" r="2" />);

export const ComposerIcon = glyph(
  <path d="M5 3h14a3 3 0 0 1 3 3v9a3 3 0 0 1-3 3h-8l-5 4v-4H5a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3z" />,
);

export const BreaksIcon = glyph(
  <circle cx="12" cy="12" r="10" />,
  <path d="M12 7v5l3 2" fill="none" stroke="#000" strokeWidth="2.2" strokeLinecap="round" />,
);

export const ChangelogIcon = glyph(
  <rect x="4" y="2" width="16" height="20" rx="3" />,
  <path d="M8 8h8M8 12h8M8 16h5" fill="none" stroke="#000" strokeWidth="2" strokeLinecap="round" />,
);

export const AboutIcon = glyph(
  <circle cx="12" cy="12" r="10" />,
  <>
    <path d="M12 11v6" fill="none" stroke="#000" strokeWidth="2.4" strokeLinecap="round" />
    <circle cx="12" cy="7.5" r="1.4" />
  </>,
);

/// Heroicons has no keyboard.
export const KeyboardIcon = glyph(
  <rect x="2" y="5" width="20" height="14" rx="3" />,
  <>
    <rect x="4.8" y="8" width="2.4" height="2.4" rx="0.6" />
    <rect x="8.8" y="8" width="2.4" height="2.4" rx="0.6" />
    <rect x="12.8" y="8" width="2.4" height="2.4" rx="0.6" />
    <rect x="16.8" y="8" width="2.4" height="2.4" rx="0.6" />
    <rect x="4.8" y="11.6" width="2.4" height="2.4" rx="0.6" />
    <rect x="16.8" y="11.6" width="2.4" height="2.4" rx="0.6" />
    <rect x="8" y="15.2" width="8" height="1.8" rx="0.9" />
  </>,
);

/// The window with its side panel shut against the right edge.
export const SidePanelIcon = glyph(
  <rect x="2" y="4" width="20" height="16" rx="3" />,
  <rect x="4.5" y="6.5" width="9" height="11" rx="1" />,
);

/// The window split in two, for which side the panel opens on.
export const PanelSideIcon = glyph(
  <rect x="2" y="4" width="20" height="16" rx="3" />,
  <path d="M12 4v16" fill="none" stroke="#000" strokeWidth="2" />,
);

/// Someone up out of the chair, for break reminders.
export const StandingIcon = glyph(
  <>
    <circle cx="12" cy="4" r="2.6" />
    <rect x="4.5" y="8" width="15" height="3" rx="1.5" />
    <rect x="10" y="8" width="4" height="8.5" rx="1.2" />
    <path d="M11 15.5 9 21.5M13 15.5l2 6" fill="none" stroke="currentColor" strokeWidth="3" strokeLinecap="round" />
  </>,
);

/// A transcription model: its waveform, as solid bars.
export const WaveformIcon = glyph(
  <>
    <rect x="2.8" y="9" width="2.4" height="6" rx="1.2" />
    <rect x="6.8" y="6" width="2.4" height="12" rx="1.2" />
    <rect x="10.8" y="3" width="2.4" height="18" rx="1.2" />
    <rect x="14.8" y="7" width="2.4" height="10" rx="1.2" />
    <rect x="18.8" y="9" width="2.4" height="6" rx="1.2" />
  </>,
);
