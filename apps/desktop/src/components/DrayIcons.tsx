import { useId, type ReactNode, type SVGProps } from "react";

// Generated from Paper's Icons artboard (Dray file, Settings redesign page).
// Change an icon there first, then here, so the two stay one set.

type Glyph = (props: SVGProps<SVGSVGElement>) => React.JSX.Element;

/// A filled 24×24 glyph. `holes` are drawn black into a mask rather than
/// painted in a background colour, so a cut shows whatever is behind it: a
/// hovered or picked row, a tile, either theme.
const glyph = (body: ReactNode, holes?: ReactNode): Glyph =>
  function Icon(props) {
    // useId's colons would end `url(#…)` early.
    const mask = useId().replace(/[^\w-]/g, "");
    return (
      <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden {...props}>
        {holes && (
          <mask id={mask}>
            <rect width="24" height="24" fill="#fff" />
            {holes}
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
    <circle cx="6.5" cy="7" r="1.3" fill="#000" />
    <circle cx="6.5" cy="17" r="1.3" fill="#000" />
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
  <circle cx="12" cy="16" r="1.6" fill="#000" />,
);

export const MicrophoneIcon = glyph(
  <>
    <rect x="8" y="2" width="8" height="13" rx="4" />
    <path d="M5 11a7 7 0 0 0 14 0M12 18v4" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" />
  </>,
);

export const PaletteIcon = glyph(
  <circle cx="12" cy="12" r="10" />,
  <>
    <circle cx="8" cy="9" r="1.8" fill="#000" />
    <circle cx="13" cy="7" r="1.8" fill="#000" />
    <circle cx="17" cy="11" r="1.8" fill="#000" />
    <circle cx="12.5" cy="16.5" r="2.6" fill="#000" />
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

export const BoltIcon = glyph(
  <path d="M13.5 1.5 4 13.5h6.5l-1 9 9.5-12h-6.5z" />,
);

export const ToggleIcon = glyph(
  <rect x="2" y="7" width="20" height="10" rx="5" />,
  <circle cx="17" cy="12" r="2" fill="#000" />,
);

export const ChatIcon = glyph(
  <path d="M5 3h14a3 3 0 0 1 3 3v9a3 3 0 0 1-3 3h-8l-5 4v-4H5a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3z" />,
);

export const ClockIcon = glyph(
  <circle cx="12" cy="12" r="10" />,
  <path d="M12 7v5l3 2" fill="none" stroke="#000" strokeWidth="2.2" strokeLinecap="round" />,
);

export const ChangelogIcon = glyph(
  <rect x="4" y="2" width="16" height="20" rx="3" />,
  <path d="M8 8h8M8 12h8M8 16h5" fill="none" stroke="#000" strokeWidth="2" strokeLinecap="round" />,
);

export const InfoIcon = glyph(
  <circle cx="12" cy="12" r="10" />,
  <>
    <path d="M12 11v6" fill="none" stroke="#000" strokeWidth="2.4" strokeLinecap="round" />
    <circle cx="12" cy="7.5" r="1.4" fill="#000" />
  </>,
);

export const LaptopIcon = glyph(
  <>
    <rect x="4" y="4" width="16" height="11" rx="2" />
    <path d="M1.5 18h21l-1 2h-19z" />
  </>,
);

export const MacIcon = glyph(
  <>
    <rect x="2" y="8" width="20" height="9" rx="3" />
    <rect x="6" y="18.5" width="12" height="1.5" rx="0.75" />
  </>,
  <circle cx="6" cy="12.5" r="1" fill="#000" />,
);

export const LinuxIcon = glyph(
  <path d="M12 2c-2.6 0-4.3 2.1-4.3 4.9 0 1.5-.6 2.6-1.5 3.8C5 12.3 4 14 4 16.2 4 18.7 6 20.5 8.4 20.5h7.2c2.4 0 4.4-1.8 4.4-4.3 0-2.2-1-3.9-2.2-5.5-.9-1.2-1.5-2.3-1.5-3.8C16.3 4.1 14.6 2 12 2z" />,
  <>
    <ellipse cx="12" cy="15" rx="3.6" ry="4.1" fill="#000" />
    <circle cx="10.6" cy="6.4" r="0.95" fill="#000" />
    <circle cx="13.4" cy="6.4" r="0.95" fill="#000" />
    <path d="M10.7 8.3h2.6L12 9.9z" fill="#000" />
  </>,
);

export const WindowsIcon = glyph(
  <>
    <rect x="3" y="3" width="8.5" height="8.5" rx="1" />
    <rect x="12.5" y="3" width="8.5" height="8.5" rx="1" />
    <rect x="3" y="12.5" width="8.5" height="8.5" rx="1" />
    <rect x="12.5" y="12.5" width="8.5" height="8.5" rx="1" />
  </>,
);

export const BoatIcon = glyph(
  <>
    <path d="M11 2v13H4z" />
    <path d="M13 4l7 11h-7z" />
    <path d="M2 17h20l-2.5 4.5h-15z" />
  </>,
);

export const CloudIcon = glyph(
  <path d="M7 19a5 5 0 0 1-.6-9.96A6.5 6.5 0 0 1 19 9.5a4.75 4.75 0 0 1-.5 9.5z" />,
);

export const DownloadIcon = glyph(
  <>
    <path d="M10.5 3.5a1.5 1.5 0 0 1 3 0V10h2.4a1 1 0 0 1 .75 1.66l-3.9 4.4a1 1 0 0 1-1.5 0l-3.9-4.4A1 1 0 0 1 8.1 10h2.4z" />
    <rect x="3" y="18" width="18" height="3.5" rx="1.75" />
  </>,
);

export const UserIcon = glyph(
  <>
    <circle cx="12" cy="7.5" r="4.5" />
    <path d="M3.5 20a8.5 7 0 0 1 17 0 1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 20z" />
  </>,
);

export const KeyIcon = glyph(
  <>
    <circle cx="8" cy="16" r="6" />
    <path d="M12 12 20 4M16.5 7.5l3 3" fill="none" stroke="currentColor" strokeWidth="3" strokeLinecap="round" />
  </>,
  <circle cx="8" cy="16" r="2" fill="#000" />,
);

export const WaveformIcon = glyph(
  <>
    <rect x="2.8" y="9" width="2.4" height="6" rx="1.2" />
    <rect x="6.8" y="6" width="2.4" height="12" rx="1.2" />
    <rect x="10.8" y="3" width="2.4" height="18" rx="1.2" />
    <rect x="14.8" y="7" width="2.4" height="10" rx="1.2" />
    <rect x="18.8" y="9" width="2.4" height="6" rx="1.2" />
  </>,
);

export const CheckIcon = glyph(
  <circle cx="12" cy="12" r="10" />,
  <path d="m7.5 12.5 3 3 6-6.5" fill="none" stroke="#000" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round" />,
);

export const MuteIcon = glyph(
  <>
    <path d="M3 9.5A1.5 1.5 0 0 1 4.5 8H7l4.4-3.7A1 1 0 0 1 13 5v14a1 1 0 0 1-1.6.8L7 16H4.5A1.5 1.5 0 0 1 3 14.5z" />
    <path d="m16 9.5 5 5m0-5-5 5" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" />
  </>,
);

export const MoonIcon = glyph(
  <path d="M20.5 14.5A8.5 8.5 0 1 1 9.5 3.5a7 7 0 0 0 11 11z" />,
);

export const ZoomIcon = glyph(
  <>
    <circle cx="10.5" cy="10.5" r="8" />
    <path d="m17 17 4.5 4.5" fill="none" stroke="currentColor" strokeWidth="3" strokeLinecap="round" />
  </>,
  <path d="M7 10.5h7M10.5 7v7" fill="none" stroke="#000" strokeWidth="2.2" strokeLinecap="round" />,
);

export const SidePanelIcon = glyph(
  <rect x="2" y="4" width="20" height="16" rx="3" />,
  <rect x="4.5" y="6.5" width="9" height="11" rx="1" fill="#000" />,
);

export const PanelSideIcon = glyph(
  <rect x="2" y="4" width="20" height="16" rx="3" />,
  <path d="M12 4v16" fill="none" stroke="#000" strokeWidth="2" />,
);

export const FolderIcon = glyph(
  <path d="M2 6.5A2.5 2.5 0 0 1 4.5 4h4.6a2 2 0 0 1 1.4.6L12 6h7.5A2.5 2.5 0 0 1 22 8.5v9a2.5 2.5 0 0 1-2.5 2.5h-15A2.5 2.5 0 0 1 2 17.5z" />,
);

export const DocumentIcon = glyph(
  <path d="M7 2h7.5L20 7.5V19a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3V5a3 3 0 0 1 3-3z" />,
  <>
    <path d="M8 13h8M8 17h5" fill="none" stroke="#000" strokeWidth="2" strokeLinecap="round" />
    <path d="M14 2v4a2 2 0 0 0 2 2h4" fill="none" stroke="#000" strokeWidth="1.6" />
  </>,
);

export const GlobeIcon = glyph(
  <circle cx="12" cy="12" r="10" />,
  <>
    <ellipse cx="12" cy="12" rx="4" ry="9.2" fill="none" stroke="#000" strokeWidth="1.8" />
    <path d="M2.8 12h18.4" fill="none" stroke="#000" strokeWidth="1.8" />
  </>,
);

export const KeyboardIcon = glyph(
  <rect x="2" y="5" width="20" height="14" rx="3" />,
  <>
    <rect x="4.8" y="8" width="2.4" height="2.4" rx="0.6" fill="#000" />
    <rect x="8.8" y="8" width="2.4" height="2.4" rx="0.6" fill="#000" />
    <rect x="12.8" y="8" width="2.4" height="2.4" rx="0.6" fill="#000" />
    <rect x="16.8" y="8" width="2.4" height="2.4" rx="0.6" fill="#000" />
    <rect x="4.8" y="11.6" width="2.4" height="2.4" rx="0.6" fill="#000" />
    <rect x="16.8" y="11.6" width="2.4" height="2.4" rx="0.6" fill="#000" />
    <rect x="8" y="15.2" width="8" height="1.8" rx="0.9" fill="#000" />
  </>,
);

export const PointerIcon = glyph(
  <path d="M5 3.5v15.2a.8.8 0 0 0 1.4.5l3.5-4 2.3 5.3a1 1 0 0 0 1.3.5l1.4-.6a1 1 0 0 0 .5-1.3l-2.3-5.2h5.2a.8.8 0 0 0 .55-1.4L6.4 2.9A.8.8 0 0 0 5 3.5z" />,
);

export const CameraIcon = glyph(
  <path d="M8.2 4.6A1.5 1.5 0 0 1 9.5 4h5a1.5 1.5 0 0 1 1.3.6L17 6.5h2a3 3 0 0 1 3 3V18a3 3 0 0 1-3 3H5a3 3 0 0 1-3-3V9.5a3 3 0 0 1 3-3h2z" />,
  <circle cx="12" cy="13.5" r="3.5" fill="none" stroke="#000" strokeWidth="2" />,
);

export const StandingIcon = glyph(
  <>
    <circle cx="12" cy="4" r="2.6" />
    <rect x="4" y="8" width="16" height="3.2" rx="1.6" />
    <path d="M9.6 8h4.8v6.4l2 5.6a1.5 1.5 0 0 1-2.8 1L12 17l-1.6 4a1.5 1.5 0 0 1-2.8-1l2-5.6z" />
  </>,
);

export const RefreshIcon = glyph(
  <circle cx="12" cy="12" r="10" />,
  <>
    <path d="M12 7.5a4.5 4.5 0 1 0 4.5 4.5" fill="none" stroke="#000" strokeWidth="2" strokeLinecap="round" />
    <path d="M11.6 4.9 15.2 7.5l-3.6 2.6z" fill="#000" stroke="#000" strokeWidth="1" strokeLinejoin="round" />
  </>,
);

export const FlaskIcon = glyph(
  <>
    <rect x="8" y="2" width="8" height="2.5" rx="1.25" />
    <path d="M10 4.5h4V9l5.6 9.4A2.4 2.4 0 0 1 17.5 22h-11a2.4 2.4 0 0 1-2.1-3.6L10 9z" />
  </>,
  <path d="M7 15h10" fill="none" stroke="#000" strokeWidth="1.6" />,
);

export const ChartIcon = glyph(
  <>
    <rect x="3" y="12" width="4.5" height="9" rx="1.5" />
    <rect x="9.75" y="3" width="4.5" height="18" rx="1.5" />
    <rect x="16.5" y="8" width="4.5" height="13" rx="1.5" />
  </>,
);

export const HeartIcon = glyph(
  <path d="M12 21s-8.5-5.2-8.5-11.2A4.8 4.8 0 0 1 12 6.6a4.8 4.8 0 0 1 8.5 3.2C20.5 15.8 12 21 12 21z" />,
);

export const StarIcon = glyph(
  <path d="m12 2.8 2.8 5.7 6.3.9-4.55 4.45 1.07 6.25L12 17.1l-5.62 2.95 1.07-6.25L2.9 9.4l6.3-.9z" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" />,
);

export const IssueIcon = glyph(
  <circle cx="12" cy="12" r="10" />,
  <circle cx="12" cy="12" r="5" fill="none" stroke="#000" strokeWidth="2" />,
);

export const CommitIcon = glyph(
  <rect x="2" y="2" width="20" height="20" rx="5" />,
  <>
    <path d="M5.5 12h3.6M14.9 12h3.6" fill="none" stroke="#000" strokeWidth="1.6" strokeLinecap="round" />
    <circle cx="12" cy="12" r="2.9" fill="none" stroke="#000" strokeWidth="1.6" />
  </>,
);

export const PullRequestIcon = glyph(
  <rect x="2" y="2" width="20" height="20" rx="5" />,
  <>
    <circle cx="8" cy="7.5" r="1.7" fill="#000" />
    <circle cx="8" cy="16.5" r="1.7" fill="#000" />
    <circle cx="16" cy="16.5" r="1.7" fill="#000" />
    <path d="M8 9v6M16 15v-4.5a2 2 0 0 0-2-2h-2.5m1.5-2-2 2 2 2" fill="none" stroke="#000" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
  </>,
);

export const PlayIcon = glyph(
  <path d="M7 4.8a1.5 1.5 0 0 1 2.3-1.3l10.4 7.2a1.5 1.5 0 0 1 0 2.5L9.3 20.5A1.5 1.5 0 0 1 7 19.2z" />,
);

export const PromptIcon = glyph(
  <path d="M5 3h14a3 3 0 0 1 3 3v9a3 3 0 0 1-3 3h-8l-5 4v-4H5a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3z" />,
  <path d="M7 8h10M7 12h6" fill="none" stroke="#000" strokeWidth="2" strokeLinecap="round" />,
);

export const PluginIcon = glyph(
  <>
    <rect x="7.5" y="2" width="2.6" height="6" rx="1.3" />
    <rect x="13.9" y="2" width="2.6" height="6" rx="1.3" />
    <path d="M5 8.5A1.5 1.5 0 0 1 6.5 7h11A1.5 1.5 0 0 1 19 8.5V11a7 7 0 0 1-5.5 6.84V22h-3v-4.16A7 7 0 0 1 5 11z" />
  </>,
);

export const ICON_CATEGORIES = ["Navigation", "Machines", "Actions", "Objects", "Layout", "Git"] as const;

/// Every icon with its Paper layer name and category, for the icon page
/// (demo/icons.html) and anything else that wants to list them.
export const DRAY_ICONS: { name: string; category: (typeof ICON_CATEGORIES)[number]; Icon: Glyph }[] = [
  { name: "servers", category: "Navigation", Icon: ServersIcon },
  { name: "agents", category: "Navigation", Icon: AgentsIcon },
  { name: "vault", category: "Navigation", Icon: VaultIcon },
  { name: "microphone", category: "Navigation", Icon: MicrophoneIcon },
  { name: "palette", category: "Navigation", Icon: PaletteIcon },
  { name: "spaces", category: "Navigation", Icon: SpacesIcon },
  { name: "integrations", category: "Navigation", Icon: IntegrationsIcon },
  { name: "bolt", category: "Navigation", Icon: BoltIcon },
  { name: "toggle", category: "Navigation", Icon: ToggleIcon },
  { name: "chat", category: "Navigation", Icon: ChatIcon },
  { name: "clock", category: "Navigation", Icon: ClockIcon },
  { name: "changelog", category: "Navigation", Icon: ChangelogIcon },
  { name: "info", category: "Navigation", Icon: InfoIcon },
  { name: "laptop", category: "Machines", Icon: LaptopIcon },
  { name: "mac", category: "Machines", Icon: MacIcon },
  { name: "linux", category: "Machines", Icon: LinuxIcon },
  { name: "windows", category: "Machines", Icon: WindowsIcon },
  { name: "boat", category: "Machines", Icon: BoatIcon },
  { name: "cloud", category: "Machines", Icon: CloudIcon },
  { name: "download", category: "Actions", Icon: DownloadIcon },
  { name: "refresh", category: "Actions", Icon: RefreshIcon },
  { name: "play", category: "Actions", Icon: PlayIcon },
  { name: "zoom", category: "Actions", Icon: ZoomIcon },
  { name: "check", category: "Actions", Icon: CheckIcon },
  { name: "mute", category: "Actions", Icon: MuteIcon },
  { name: "user", category: "Objects", Icon: UserIcon },
  { name: "key", category: "Objects", Icon: KeyIcon },
  { name: "folder", category: "Objects", Icon: FolderIcon },
  { name: "plugin", category: "Objects", Icon: PluginIcon },
  { name: "document", category: "Objects", Icon: DocumentIcon },
  { name: "globe", category: "Objects", Icon: GlobeIcon },
  { name: "keyboard", category: "Objects", Icon: KeyboardIcon },
  { name: "pointer", category: "Objects", Icon: PointerIcon },
  { name: "camera", category: "Objects", Icon: CameraIcon },
  { name: "waveform", category: "Objects", Icon: WaveformIcon },
  { name: "moon", category: "Objects", Icon: MoonIcon },
  { name: "flask", category: "Objects", Icon: FlaskIcon },
  { name: "chart", category: "Objects", Icon: ChartIcon },
  { name: "heart", category: "Objects", Icon: HeartIcon },
  { name: "star", category: "Objects", Icon: StarIcon },
  { name: "standing", category: "Objects", Icon: StandingIcon },
  { name: "side-panel", category: "Layout", Icon: SidePanelIcon },
  { name: "panel-side", category: "Layout", Icon: PanelSideIcon },
  { name: "commit", category: "Git", Icon: CommitIcon },
  { name: "pull-request", category: "Git", Icon: PullRequestIcon },
  { name: "issue", category: "Git", Icon: IssueIcon },
  { name: "prompt", category: "Git", Icon: PromptIcon },
];
