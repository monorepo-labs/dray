import { Fragment, useCallback, useEffect, useId, useRef, useState, type ReactNode } from "react";
import { ArrowLeft, ChartColumn, Check, ChevronDown, ExternalLink, Eye, MousePointer2, RotateCcw, Scan, SquareCheck, Star, Trash2 } from "lucide-react";

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";

import AppIcon from "@/components/AppIcon";
import TrackerIcon from "@/components/TrackerIcon";
import rauchgAvatar from "@/assets/avatars/rauchg.jpg";
import type { PanelSide } from "@/components/RightPanel";
import ShortcutKeys from "@/components/ShortcutKeys";
import TabButton from "@/components/TabButton";
import ThemeSwatches, { useRovingGroup } from "@/components/ThemeSwatches";
import ChangelogSettings from "@/components/settings/ChangelogSettings";
import {
  AgentsIcon,
  BoatIcon,
  BoltIcon,
  CameraIcon,
  ChangelogIcon,
  ChartIcon,
  ChatIcon,
  ClockIcon,
  CloudIcon,
  DocumentIcon,
  DownloadIcon,
  FlaskIcon,
  FolderIcon,
  GlobeIcon,
  HeartIcon,
  InfoIcon,
  IntegrationsIcon,
  IssueIcon,
  KeyboardIcon,
  MicrophoneIcon,
  MoonIcon,
  PaletteIcon,
  PanelSideIcon,
  PlayIcon,
  PointerIcon,
  PromptIcon,
  RefreshIcon,
  ServersIcon,
  SidePanelIcon,
  SpacesIcon,
  StandingIcon,
  StarIcon,
  ToggleIcon,
  VaultIcon,
  ZoomIcon,
} from "@/components/DrayIcons";
import { CancelOrConfirm } from "@/components/settings/InRowConfirm";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Kbd, KbdGroup } from "@/components/ui/kbd";
import Spinner from "@/components/ui/spinner";
import { Switch } from "@/components/ui/switch";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { useIntegrations } from "@/hooks/useIntegrations";
import { useLocalStorage } from "@/hooks/useLocalStorage";
import { chordFor, useShortcutOverrides } from "@/hooks/useShortcuts";
import { useTheme } from "@/hooks/useTheme";
import { type ManualCheck, updateFailure } from "@/hooks/useUpdater";
import { downloadChromium, removeChromium, useChromium } from "@/lib/browser";
import { BreakTile } from "@/components/BreakOverlay";
import { BREAK_CARDS } from "@/components/breakScenes";
import { BREAK_INTERVALS, setBreakDue, setBreakSettings, useBreakSettings } from "@/lib/breaks";
import { chromiumBusy, chromiumPercent, describeChromium } from "@/lib/chromium";
import {
  cachedApps,
  fileOpenerChoices,
  load,
  OPEN_FILE_KEY,
  pickFileOpener,
} from "@/lib/openWith";
import AccountCard from "@/components/settings/AccountCard";
import AccountsSettings from "@/components/settings/AccountsSettings";
import BrowserSettings from "@/components/settings/BrowserSettings";
import CloudBotsSettings from "@/components/settings/CloudBotsSettings";
import AppShell from "@/components/layout/AppShell";
import WindowControls from "@/components/layout/WindowControls";
import { SettingsHeaderSlot, SettingsOwnTitle } from "@/components/settings/headerAction";
import ImportSettings from "@/components/settings/ImportSettings";
import ProjectsSettings from "@/components/settings/ProjectsSettings";
import SandboxesSettings from "@/components/settings/SandboxesSettings";
import type { BaseFix } from "@/lib/baseFix";
import ServersSettings from "@/components/settings/ServersSettings";
import SecretsSettings from "@/components/settings/SecretsSettings";
import HandoffSettings from "@/components/settings/HandoffSettings";
import SettingRow from "@/components/settings/SettingRow";
import { IconTile, LinkRow, Note, Notes, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { version as APP_VERSION } from "../../src-tauri/tauri.conf.json";
import ShortcutsSettings from "@/components/settings/ShortcutsSettings";
import SpacesSettings from "@/components/settings/SpacesSettings";
import TranscriptionSettings from "@/components/settings/TranscriptionSettings";
import { useTranscriptionSettings } from "@/hooks/useTranscription";
import { IS_LINUX, IS_MAC, IS_WINDOWS } from "@/lib/platform";
import { SETTINGS_TABS as SETTINGS_TAB_IDS, type SettingsTab } from "@/lib/settingsTabs";
import { applyIsland, ISLAND_ENABLED, ISLAND_KEY, ISLAND_KEYS, type IslandKey } from "@/lib/island";
import { captureCaps, captureFrom, decodeCapture, DEFAULT_CAPTURE, encodeCapture } from "@/lib/islandCapture";
import { useWindowFocused } from "@/lib/focus";
import { setPromptSuggestions, usePromptSuggestionsEnabled } from "@/lib/promptSuggestions";
import { startSurveys } from "@/lib/surveys";
import { invoke, LOCAL } from "@/lib/transport";
import { hasLightMode, modeFor, type ThemeMode } from "@/lib/theme";
import { trackerName } from "@/lib/trackerPlugins";
import { PluginMarket } from "@/components/settings/PluginMarket";
import BotFace from "./BotFace";
import { cn } from "@/lib/utils";
import type {
  AnalyticsSetting,
  ExternalApp,
  Project,
  SessionIndexItem,
  TrackerAccount,
  UpdateChannel,
  UpdateStatus,
} from "@/types/events";

/// Where feedback and support go. Issues lead, since a report filed there is one
/// the next person with the same bug can find; a direct message is beside it for
/// what an issue is too heavy for.
const CONTACT_URL = "https://x.com/yogesharc";

/// The privacy page's list of every analytics event, error reports included.
const TRACKED_URL = "https://www.drayhq.com/docs/reference/privacy#what-is-sent";
const REPO_URL = "https://github.com/monorepo-labs/dray";
const ISSUES_URL = `${REPO_URL}/issues/new`;
// The landing page's own link, so both ask through one door.
const SPONSOR_URL = "https://www.drayhq.com/support";

/// People who sponsor Dray, drawn in About — the landing page's "Supported by"
/// list, kept in step by hand. Avatars are bundled rather than fetched, so the
/// row is whole offline; without one it carries an initial.
const SUPPORTERS: { name: string; note: string; url: string; avatar?: string }[] = [
  { name: "Guillermo Rauch", note: "Vercel CEO · OSS Grants", url: "https://x.com/rauchg", avatar: rauchgAvatar },
];

/// The app's preferences, such as they are.
///
/// A page taking the whole window, drawn by `App` in place of the shell, which
/// it hides rather than unmounts so every transcript is where it was left.
///
/// Mounted in `App` rather than beside the gear that opens it: the sidebar
/// unmounts when it collapses, and a page living there would take the ⌘,
/// shortcut with it. Mounted while closed too, and drawing nothing, because
/// the transcription hook's download listener has to outlive the page.
export default function SettingsPage({
  open,
  onClose,
  initialTab,
  projects,
  spaces,
  startNamingSpace,
  onSetProjectSpace,
  onSetProjectRunsOn,
  onRemoveProject,
  onCreateSpace,
  onRenameSpace,
  onRemoveSpace,
  onMoveSpace,
  onMoveProject,
  autoHidePanel,
  onAutoHidePanelChange,
  panelSide,
  onPanelSideChange,
  integrations,
  updateStatus,
  updateManual,
  updateBlocked,
  onCheckUpdates,
  onInstallUpdate,
  updateChannel,
  onUpdateChannelChange,
  cwd,
  onConnectTracker,
  onOpenChat,
  onFixBaseApp,
}: {
  open: boolean;
  onClose: () => void;
  /// Which tab to open on. The composer's mic button sends the reader straight
  /// to Transcription when no model is downloaded, which is the whole reason
  /// this is a prop rather than internal state.
  initialTab: SettingsTab;
  /// Every attached project, not the active space's — this is where one is
  /// filed into a space, so a narrowed list would hide the rows to move.
  projects: Project[];
  spaces: string[];
  /// Opens the Spaces tab with its new-space field already up, which is where
  /// the sidebar's own "New space" lands.
  startNamingSpace?: boolean;
  onSetProjectSpace: (path: string, space: string | null) => void;
  onSetProjectRunsOn: (path: string, runsOn: string | null) => void;
  onRemoveProject: (path: string) => void;
  onCreateSpace: (name: string) => void;
  onRenameSpace: (from: string, to: string) => void;
  onRemoveSpace: (name: string) => void;
  onMoveSpace: (name: string, delta: number) => void;
  onMoveProject: (path: string, delta: number) => void;
  /// Owned by `App` for the reason the update channel is: the effect that acts
  /// on this lives there, and a second `useLocalStorage` copy here would write
  /// a value that effect never sees.
  autoHidePanel: boolean;
  onAutoHidePanelChange: (next: boolean) => void;
  panelSide: PanelSide;
  onPanelSideChange: (next: PanelSide) => void;
  /// Owned by `App`, because the issues page and the composer read it too.
  integrations: ReturnType<typeof useIntegrations>;
  /// The updater's state, owned by `App` — the sidebar's own `UpdateRow` draws
  /// the same fields, and a second copy of the hook would run its own check.
  updateStatus: UpdateStatus | null;
  updateManual: ManualCheck;
  /// A turn is in flight on this machine, so installing would kill a child mid-turn.
  updateBlocked: boolean;
  onCheckUpdates: () => void;
  onInstallUpdate: () => void;
  /// Owned by `useUpdater`, for the reason its own doc comment gives: a second
  /// `useLocalStorage` here would write a value the checking effect never sees.
  updateChannel: UpdateChannel;
  onUpdateChannelChange: (next: UpdateChannel) => void;
  /// Where the Accounts tab asks its questions: every probe runs here and the
  /// login terminal opens here, since a CLI resolves its own config against the
  /// directory it is started in.
  cwd: string;
  /// Leaves Settings for the issues page, on a tracker waiting to be signed in.
  onConnectTracker: (id: string) => void;
  /// Leaves Settings for a session: Cloud's setup opens the bot it made.
  onOpenChat: (chat: SessionIndexItem) => void;
  /// Fix on a base's failed app: starts the task that mends the base, and opens it.
  onFixBaseApp?: (fix: BaseFix) => Promise<void>;
}) {
  const transcription = useTranscriptionSettings(open);

  if (!open) return null;

  return (
    <SettingsTabs initialTab={initialTab} onClose={onClose}>
      {(goTo) => ({
        appearance: (
          <>
            <ThemeRow />
            <Section>
              <ModeRow />
              <ZoomRow />
            </Section>
            <Section>
              <AutoHideRow
                label="Auto-hide side panel outside Chat"
                checked={autoHidePanel}
                onChange={onAutoHidePanelChange}
              />
              <PanelSideRow value={panelSide} onChange={onPanelSideChange} />
            </Section>
          </>
        ),
        composer: (
          <>
            <Section>
              <PromptSuggestionsRow />
            </Section>
            <HandoffSettings />
          </>
        ),
        breaks: <BreakRows />,
        shortcuts: <ShortcutsSettings onOpenIsland={() => goTo("island")} />,
        island: <IslandSettings />,
        labs: <LabsSettings />,
        spaces: (
          <SpacesSettings
            projects={projects}
            spaces={spaces}
            startNaming={startNamingSpace}
            onSetProjectSpace={onSetProjectSpace}
            onRemoveProject={onRemoveProject}
            onCreateSpace={onCreateSpace}
            onRenameSpace={onRenameSpace}
            onRemoveSpace={onRemoveSpace}
            onMoveSpace={onMoveSpace}
            onMoveProject={onMoveProject}
          />
        ),
        servers: <ServersSettings />,
        sandboxes: <SandboxesSettings projects={projects} channel={updateChannel} onFix={onFixBaseApp} />,
        projects: <ProjectsSettings projects={projects} onSetRunsOn={onSetProjectRunsOn} />,
        import: <ImportSettings />,
        accounts: <AccountsSettings cwd={cwd} />,
        // Cloud is for bots alone while Cloud for tasks is on hold (#1862).
        cloud: <CloudBotsSettings onOpenChat={onOpenChat} />,
        secrets: <SecretsSettings />,
        browser: <BrowserSettings />,
        transcription: (
          <TranscriptionSettings t={transcription} />
        ),
        integrations: (
          <>
          <Section>
            <OpenFilesRow />
            <BrowserRow />
            {/* Draws nothing until something is connected, which is why it
                carries no heading of its own — a heading left standing over
                nothing names a group the reader cannot reach. Connecting
                happens on the issues page. */}
            <IssueTrackerRows {...integrations} />
          </Section>
          <PluginMarket kind="issues" onConnect={onConnectTracker} />
          </>
        ),
        about: (
          <>
            <Section>
              <UpdatesRow
                status={updateStatus}
                manual={updateManual}
                blocked={updateBlocked}
                onCheck={onCheckUpdates}
                onInstall={onInstallUpdate}
              />
              <BetaUpdatesRow
                channel={updateChannel}
                onChange={onUpdateChannelChange}
              />
              <SettingRow id="changelog" icon={<ChangelogIcon />} label="What's new">
                <Button id="changelog" variant="outline" size="sm" onClick={() => goTo("changelog")}>
                  View changelog
                </Button>
              </SettingRow>
              <AnalyticsRow />
            </Section>
            <Section title="Support">
              <SupportBlock />
            </Section>
            <Section title="Feedback">
              <ContactBlock />
            </Section>
            <Notes>
              <Note icon={<ChartColumn />}>Analytics are anonymous counts. Never your prompts or code</Note>
              <Note icon={<Star />}>
                Dray is free and open source. Made by{" "}
                <button
                  type="button"
                  onClick={() => void openUrl(CONTACT_URL)}
                  className="cursor-pointer text-foreground underline-offset-4 hover:underline"
                >
                  Yogesh
                </button>
              </Note>
            </Notes>
          </>
        ),
        changelog: <ChangelogSettings channel={updateChannel} />,
      })}
    </SettingsTabs>
  );
}

/// The chords only — zoom has no control of its own. It replaced the per-text
/// font sizes, so a reader who had set one and found it gone learns here
/// what stands in for it.
function ZoomRow() {
  const id = useId();
  useShortcutOverrides();
  const hints = (
    [
      ["In", "zoom.in"],
      ["Out", "zoom.out"],
      ["Reset", "zoom.reset"],
    ] as const
  ).filter(([, chord]) => chordFor(chord));
  return (
    <SettingRow
      id={id}
      asGroup
      label="Zoom"
      icon={<ZoomIcon />}
    >
      <span className="flex items-center gap-3 text-ui text-muted-foreground">
        {hints.map(([word, chord]) => (
          <span key={chord} className="flex items-center gap-1.5">
            {word} <ShortcutKeys ids={[chord]} />
          </span>
        ))}
      </span>
    </SettingRow>
  );
}

/// The palette, picked by looking at it — the swatches are [ThemeSwatches].
///
/// **The one row here with no description**, deliberately: the control is the
/// explanation. A sentence saying "the palette everything uses" next to two visible,
/// named palettes is words spent on something the reader has already seen.
///
/// [ThemeSwatches]: ./ThemeSwatches.tsx
function ThemeRow() {
  const id = useId();
  useShortcutOverrides();

  return (
    <Section
      title={<span id={id}>Theme</span>}
      // Gone with the chord: keys with nothing to cycle point at nothing.
      action={chordFor("theme.next") && <ShortcutKeys ids={["theme.next"]} />}
    >
      <div className="p-3 [&>[role=radiogroup]]:justify-around">
        <ThemeSwatches labelledBy={id} />
      </div>
    </Section>
  );
}

/// Which app a filename in the transcript opens in.
///
/// Finder is the default and the fallback, and it *reveals* rather than opens —
/// which is also what the link did before this setting existed, so an
/// uninstalled editor or a launch that fails costs the preference and never the
/// click. The menu offers editors and Finder only: a terminal is in the panel
/// button's list because it can be handed a directory, and handing it one file
/// answers nothing.
///
/// Drawn disabled rather than hidden wherever it cannot apply, since the
/// sentence underneath is then the only place the reason can be said. Off macOS
/// there is no detection at all; on macOS with no editor installed there is a
/// list of one, which is a menu that cannot change anything.
function OpenFilesRow() {
  const id = useId();
  const [stored, setStored] = useLocalStorage<string | null>(OPEN_FILE_KEY, null);
  // `null` until the first read lands, so an empty list can still mean "this
  // machine has nothing" rather than "nobody has asked yet".
  const [apps, setApps] = useState<ExternalApp[] | null>(() => {
    const warm = cachedApps();
    return warm.length ? warm : null;
  });

  /// Asks again, on mount and whenever the menu opens — an editor installed
  /// while Dray was running is otherwise absent until a restart, and the menu
  /// opening is the one moment the list has to be current.
  const refresh = useCallback(() => {
    void load().then(setApps);
  }, []);

  useEffect(refresh, [refresh]);

  const choices = fileOpenerChoices(apps ?? []);
  const pick = pickFileOpener(apps ?? [], stored);
  const editors = choices.filter((app) => app.kind === "editor");
  // Finder on a Mac; off it, whichever file manager the scan listed.
  const files = choices.find((app) => app.kind === "files")?.name ?? (IS_MAC ? "Finder" : "the file manager");

  const unavailable = !IS_MAC && !IS_LINUX && !IS_WINDOWS
    ? "Opening a file in another app needs macOS, Linux or Windows for now."
    : apps !== null && editors.length === 0
      ? `No editor Dray knows about is installed, so filenames open in ${files}.`
      : null;

  return (
    <SettingRow
      id={id}
      icon={<DocumentIcon />}
      label="Open files with"
      // Only the reason it can't apply; what it does is the label's.
      description={unavailable}
    >
      {/* Opening the menu re-reads the list — see `refresh`. */}
      <DropdownMenu onOpenChange={(open) => open && refresh()}>
        <DropdownMenuTrigger asChild>
          <Button
            id={id}
            variant="outline"
            size="sm"
            // `apps === null` is the read not having landed. Disabled rather
            // than drawn from a guess — either guess is wrong for somebody.
            disabled={apps === null || unavailable !== null}
            className="justify-between font-normal"
          >
            <span className="flex min-w-0 items-center gap-1.5">
              {pick && <AppIcon app={pick} className="size-4" />}
              {/* "None" rather than "Finder" where nothing was detected: off
                  macOS the reveal is some other file manager, and naming
                  Finder there would be a control lying about what it does. */}
              <span className="truncate">{pick?.name ?? "None"}</span>
            </span>
            <ChevronDown className="size-3 shrink-0 opacity-60" />
          </Button>
        </DropdownMenuTrigger>

        {/* Aligned to the end because the control sits at the page's right
            edge, where a start-aligned menu opens past it.

            Sized to the longest app name, floored at the trigger's own width.
            The default is the other way round — `w-(--radix-…-trigger-width)`
            pins the menu *to* the trigger — which is right for a control that
            fills its row and wrong for one that has shrunk to a single app
            name, where it made the menu narrower than its own items. */}
        <DropdownMenuContent
          align="end"
          className="w-auto min-w-(--radix-dropdown-menu-trigger-width)"
        >
          {choices.map((app, i) => (
            <Fragment key={app.path}>
              {/* An inset dotted rule between the editors and Finder,
                  `PickerMenu`'s own idiom and the same one the panel's split
                  button uses. Finder is a different kind of answer, and a flat
                  list of both reads as one. */}
              {i > 0 && choices[i - 1].kind !== app.kind && (
                <DropdownMenuSeparator className="mx-2 my-1 h-0 border-t border-dotted border-border/80 bg-transparent" />
              )}
              <DropdownMenuItem
                onSelect={() => setStored(app.path)}
                className="cursor-pointer"
              >
                <AppIcon app={app} className="size-4" />
                <span className="flex-1 truncate">{app.name}</span>
                {app.path === pick?.path && <Check className="size-3.5 shrink-0" />}
              </DropdownMenuItem>
            </Fragment>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
    </SettingRow>
  );
}

/// Set *and* order, so a mode added later is one entry. System leads because it is
/// the answer for anyone who has already told their OS once.
const MODES: { id: ThemeMode; label: string }[] = [
  { id: "system", label: "System" },
  { id: "light", label: "Light" },
  { id: "dark", label: "Dark" },
];

/// Three segments rather than a switch, because there are three answers.
///
/// A switch can only ask light-or-dark, which leaves `system` — the one most people
/// want, and the only one that keeps following the OS after it is set — reachable
/// from nowhere. Driven off `mode` as *chosen*, never `resolvedMode`: the whole point
/// of System is that it reads Dark today and Light tonight, and a control drawn from
/// what is on screen would show Dark and lose the distinction.
///
/// On a dark-only theme the whole group gives way to a sentence saying so, rather
/// than dropping its light segments. Two segments where there were three reads as the control being broken,
/// and it would still be lying — `system` is not offerable either, since the OS can
/// resolve it to light.
function ModeRow() {
  const id = useId();
  useShortcutOverrides();
  const { theme, mode: chosen, setMode } = useTheme();
  const available = hasLightMode(theme);
  // What is drawn: a dark-only theme shows Dark selected, while the reader's own
  // mode waits in the store for the next theme that can use it.
  const mode = modeFor(theme, chosen);

  return (
    <SettingRow
      id={id}
      asGroup
      icon={<MoonIcon />}
      label="Mode"
      // Hidden where the chord does nothing: a dark-only theme has no light to flip to.
      trailing={
        available &&
        chordFor("mode.toggle") && <ShortcutKeys ids={["mode.toggle"]} />
      }
      // On a dark-only theme the control gives way to the one fact, rather than
      // three disabled segments under a sentence explaining them. The row stays,
      // so the reader still learns why there is no light here.
      description={!available && "This theme is dark only."}
    >
      {available && (
        <SegmentedRadio options={MODES} value={mode} onPick={setMode} labelledBy={id} />
      )}
    </SettingRow>
  );
}

/// Track and thumb, the way a segmented control reads everywhere: the selected
/// one is a raised card sitting *in* a recessed rail, so the group says "one of
/// these" before any label is read. Shared so every pick on this page has one
/// radius and one rail.
function SegmentedRadio<T extends string>({
  options,
  value,
  onPick,
  labelledBy,
}: {
  options: readonly { id: T; label: string }[];
  value: T;
  onPick: (next: T) => void;
  labelledBy: string;
}) {
  const index = options.findIndex((o) => o.id === value);
  const { refs, onKeyDown } = useRovingGroup(options.length, index, (next) =>
    onPick(options[next].id),
  );

  return (
    <div
      role="radiogroup"
      aria-labelledby={labelledBy}
      onKeyDown={onKeyDown}
      className="inline-flex w-fit gap-0.5 rounded-lg bg-muted p-0.5"
    >
      {options.map(({ id, label }, i) => (
        <button
          key={id}
          ref={(el) => {
            refs.current[i] = el;
          }}
          type="button"
          role="radio"
          aria-checked={value === id}
          tabIndex={value === id ? 0 : -1}
          onClick={() => onPick(id)}
          className={cn(
            "rounded-[calc(var(--radius)-4px)] px-3 py-1 text-ui transition-colors",
            "focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
            "cursor-pointer",
            value === id
              ? "bg-card text-foreground shadow-2xs"
              : "text-muted-foreground hover:text-foreground",
          )}
        >
          {label}
        </button>
      ))}
    </div>
  );
}

/// Which manifest updates come from.
///
/// A button that arms a confirm, the disconnect row's shape exactly — and not a
/// switch, which was the first draft. The change wants confirming, because it
/// makes the app start downloading a different build on its own; a switch that
/// must be confirmed cannot move on click, and a switch that does not move
/// reads as broken. A button carries the ask honestly: its label names the act
/// (Turn on / Turn off), which also says which channel is live.
///
/// Sits in About because that tab is where the app talks about itself, beside
/// the row saying which build you are running.
///
/// The description is one line, and deliberately not the mechanism. An earlier
/// draft spent a second sentence on the fact that switching back is not a
/// downgrade — true, and nobody asked: the reader wants to know what they get,
/// not how the updater compares versions. `useUpdater`'s own comments hold
/// that. It also stays put while the confirm is up.
function BetaUpdatesRow({
  channel,
  onChange,
}: {
  channel: UpdateChannel;
  onChange: (next: UpdateChannel) => void;
}) {
  const id = useId();
  /// The channel the reader is about to move to, or null at rest. Resets with
  /// the page, since the tab bodies are switched rather than hidden.
  const [confirming, setConfirming] = useState<UpdateChannel | null>(null);

  // Drawn as the frame's switch, but it still only arms the confirm: the
  // switch never moves until Confirm, and the question takes its place at once,
  // so a press that does not flip it reads as asked, not broken.
  return (
    <SettingRow
      id={id}
      icon={<FlaskIcon />}
      label="Beta updates"
      description={
        confirming &&
        (confirming === "beta"
          ? "Get new versions early, before they're fully tested."
          : "Back to stable releases.")
      }
    >
      {confirming ? (
        <CancelOrConfirm
          verb="Confirm"
          destructive={false}
          autoFocus
          onCancel={() => setConfirming(null)}
          onConfirm={() => {
            onChange(confirming);
            setConfirming(null);
          }}
        />
      ) : (
        <Switch
          id={id}
          checked={channel === "beta"}
          onCheckedChange={() => setConfirming(channel === "beta" ? "stable" : "beta")}
        />
      )}
    </SettingRow>
  );
}

/// Check for updates, and install one that has already downloaded.
///
/// The same answer the menu item gives, in a place a collapsed sidebar cannot
/// take away — `UpdateRow` lives inside `<aside>`, so "Check for Updates…" had
/// nowhere to report to while the sidebar was shut.
///
/// **One button, and its label is the whole state.** Checking, up to date,
/// downloading and ready are four answers to one question, so a sentence under
/// the row would say a second time what the label already says — and the label
/// is where the reader is looking, having just pressed it. The verdicts retire
/// themselves after a few seconds, so the button settles back to the offer.
///
/// It draws whatever the updater is doing rather than only what this button
/// started: a background check that already found something leaves the row
/// offering the restart, which is the more useful of the two answers. A blocked
/// install takes `UpdateRow`'s treatment exactly — `aria-disabled` and a
/// tooltip, never `disabled`, which fires no pointer events to open one.
function UpdatesRow({
  status,
  manual,
  blocked,
  onCheck,
  onInstall,
}: {
  status: UpdateStatus | null;
  manual: ManualCheck;
  blocked: boolean;
  onCheck: () => void;
  onInstall: () => void;
}) {
  const id = useId();
  const ready = status?.state === "ready";
  const downloading = status?.state === "downloading";

  const label = ready
    ? `Restart to update (v${status.version})`
    : downloading
      ? `Downloading${status.percent === null ? "…" : ` ${status.percent}%`}`
      : manual === "checking"
        ? "Checking…"
        : manual === "up_to_date"
          ? "Up to date"
          : manual === "failed"
            ? "Couldn't check"
            : "Check for updates";

  const button = (
    <Button
      id={id}
      variant="outline"
      size="sm"
      // Only the install has a reason worth a tooltip, so only it gives up
      // `disabled` for the aria form. A download in flight is its own answer,
      // and the hook's in-flight guard would refuse a second check anyway.
      aria-disabled={ready && blocked}
      disabled={!ready && (manual === "checking" || downloading)}
      onClick={() => {
        if (!ready) return onCheck();
        if (!blocked) onInstall();
      }}
      className="aria-disabled:cursor-default aria-disabled:opacity-50"
    >
      {manual === "checking" && !ready && <Spinner className="size-3.5" />}
      {label}
    </Button>
  );

  // The same sentence the sidebar row draws, since this page covers it — a
  // reader who pressed the button here would otherwise get no answer at all.
  return (
    <SettingRow id={id} icon={<RefreshIcon />} label="Updates" description={updateFailure(manual) ?? APP_VERSION}>
      {ready && blocked ? (
        <Tooltip>
          <TooltipTrigger asChild>{button}</TooltipTrigger>
          <TooltipContent side="top">
            Waiting for the turn running on this machine to finish.
          </TooltipContent>
        </Tooltip>
      ) : (
        button
      )}
    </SettingRow>
  );
}

/// The analytics opt-out. This Mac's server owns the setting, since it and
/// the app both read it before any webview exists.
function AnalyticsRow() {
  const id = useId();
  /// `null` until the first read lands; the switch stays disabled rather than
  /// guessing, since either guess is wrong for somebody.
  const [setting, setSetting] = useState<AnalyticsSetting | null>(null);

  useEffect(() => {
    let live = true;
    invoke<AnalyticsSetting>("analytics_setting", {}, LOCAL)
      .then((now) => live && setSetting(now))
      .catch((e) => console.error("[analytics setting]", e));
    return () => {
      live = false;
    };
  }, []);

  /// Drawn from the server's answer, not optimistically, so a failed write
  /// leaves the switch where the truth is.
  const toggle = (on: boolean) => {
    invoke<AnalyticsSetting>("set_analytics_enabled", { on }, LOCAL)
      .then((now) => {
        setSetting(now);
        void startSurveys();
      })
      .catch((e) => console.error("[analytics setting]", e));
  };

  return (
    <SettingRow
      id={id}
      icon={<ChartIcon />}
      label="Share usage analytics"
      description={setting?.locked && "Turned off by DRAY_NO_ANALYTICS."}
      trailing={
        <Button variant="ghost" size="sm" className="pl-2 text-muted-foreground" onClick={() => void openUrl(TRACKED_URL)}>
          <ExternalLink />
          What's tracked
        </Button>
      }
    >
      <Switch
        id={id}
        disabled={!setting || setting.locked}
        checked={setting?.enabled ?? false}
        onCheckedChange={toggle}
      />
    </SettingRow>
  );
}

/// Claude Code's guess at the next prompt, drawn in an empty composer (#1894).
/// Held by each server, since the server spawns the agent; this Mac's answer
/// is the switch, and every connected server is told on a flip.
function PromptSuggestionsRow() {
  const id = useId();
  const on = usePromptSuggestionsEnabled();
  const toggle = (next: boolean) => {
    setPromptSuggestions(next).catch((e) => console.error("[prompt suggestions]", e));
  };
  return (
    <SettingRow id={id} icon={<PromptIcon />} label="Prompt suggestions">
      <Switch id={id} disabled={on === null} checked={on ?? false} onCheckedChange={toggle} />
    </SettingRow>
  );
}

/// Whether the Browser view takes a pane of chrome with it. Appearance rather
/// than Integrations: the setting is about what the window does with its own
/// chrome, not about the browser.
function AutoHideRow({
  label,
  checked,
  onChange,
}: {
  label: string;
  checked: boolean;
  onChange: (next: boolean) => void;
}) {
  const id = useId();

  return (
    <SettingRow
      id={id}
      icon={<SidePanelIcon />}
      label={label}
    >
      <Switch id={id} checked={checked} onCheckedChange={onChange} />
    </SettingRow>
  );
}

const BREAK_OPTIONS = BREAK_INTERVALS.map((m) => ({ id: String(m), label: `${m} min` }));

/// The hourly break reminder: whether it runs, how often, which cards it can
/// show, and a way to see it without waiting the interval out.
export function BreakRows() {
  const switchId = useId();
  const everyId = useId();
  const cardsId = useId();
  const settings = useBreakSettings();
  const onCount = BREAK_CARDS.filter((c) => !settings.off.includes(c.name)).length;

  return (
    <>
      <Section>
        <SettingRow
          id={switchId}
          icon={<StandingIcon />}
          label="Break reminders"
          trailing={
            <Button variant="ghost" size="sm" className="pl-2" onClick={() => setBreakDue(true)}>
              <Eye />
              Preview
            </Button>
          }
        >
          <Switch
            id={switchId}
            checked={settings.on}
            onCheckedChange={(on) => setBreakSettings({ ...settings, on })}
          />
        </SettingRow>
        <SettingRow id={everyId} asGroup icon={<ClockIcon />} label="Remind every">
          <SegmentedRadio
            options={BREAK_OPTIONS}
            value={String(settings.minutes)}
            onPick={(m) => setBreakSettings({ ...settings, minutes: Number(m) })}
            labelledBy={everyId}
          />
        </SettingRow>
      </Section>
      <Section title={<span id={cardsId}>Cards</span>}>
        <div role="group" aria-labelledby={cardsId} className="grid grid-cols-3 gap-2 p-2">
          {BREAK_CARDS.map(({ name, text, Scene }) => {
            const on = !settings.off.includes(name);
            return (
              <button
                key={name}
                type="button"
                aria-pressed={on}
                disabled={on && onCount === 1}
                onClick={() =>
                  setBreakSettings({
                    ...settings,
                    off: on ? [...settings.off, name] : settings.off.filter((n) => n !== name),
                  })
                }
                aria-label={name}
                className={cn(
                  "relative rounded-lg outline-none transition-[opacity,filter] focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background",
                  "cursor-pointer disabled:cursor-not-allowed",
                  !on && "opacity-35 grayscale hover:opacity-55",
                )}
              >
                <BreakTile text={text} Scene={Scene} />
                {on && (
                  <span className="absolute top-2 right-2 grid size-5 place-items-center rounded-full bg-(--break-ink,var(--foreground)) text-(--break-card,var(--background))">
                    <Check className="size-3" strokeWidth={3} />
                  </span>
                )}
              </button>
            );
          })}
        </div>
      </Section>
      <Notes>
        <Note icon={<SquareCheck />}>Click a card to turn it on or off. Each break picks one at random, and the last one on stays on</Note>
      </Notes>
    </>
  );
}

const PANEL_SIDES: { id: PanelSide; label: string }[] = [
  { id: "left", label: "Left" },
  { id: "right", label: "Right" },
];

function PanelSideRow({
  value,
  onChange,
}: {
  value: PanelSide;
  onChange: (next: PanelSide) => void;
}) {
  const id = useId();
  useShortcutOverrides();

  return (
    <SettingRow
      id={id}
      asGroup
      icon={<PanelSideIcon />}
      label="Panel side"
    >
      <span className="flex items-center gap-3">
        {/* Gone with the chord, for the Theme row's reason. */}
        {chordFor("panel.side") && <ShortcutKeys ids={["panel.side"]} />}
        <SegmentedRadio options={PANEL_SIDES} value={value} onPick={onChange} labelledBy={id} />
      </span>
    </SettingRow>
  );
}

/// The in-app browser's Chromium: downloaded after install rather than shipped,
/// so this is where the reader sees it land, retries a failed fetch, or takes
/// the 300MB back. Nothing to draw in a build without the browser, where the
/// status read fails and stays `null`.
///
/// Remove asks twice in the row, the way the model list does — the file comes
/// back with one press, but only after a download the reader may not want
/// twice on a slow link.
function BrowserRow() {
  const id = useId();
  const status = useChromium();
  const [confirming, setConfirming] = useState(false);
  // Why the last Remove was refused — once CEF has loaded the framework the
  // answer is "quit and reopen", and a button that swallows that looks like
  // one that does nothing.
  const [error, setError] = useState<string | null>(null);

  if (!status) return null;

  return (
    <SettingRow
      id={id}
      icon={<GlobeIcon />}
      label="Browser"
      description={
        error ? (
          <span className="text-destructive">{error}</span>
        ) : confirming ? (
          "Chromium will be downloaded again the next time Dray starts."
        ) : (
          describeChromium(status)
        )
      }
    >
      {chromiumBusy(status) ? (
        status.state === "downloading" ? (
          <span className="text-ui tabular-nums text-muted-foreground">
            {chromiumPercent(status)}%
          </span>
        ) : (
          <Spinner className="size-4 text-muted-foreground" />
        )
      ) : status.state === "ready" ? (
        confirming ? (
          <CancelOrConfirm
            verb="Remove"
            onCancel={() => {
              setConfirming(false);
              setError(null);
            }}
            onConfirm={async () => {
              try {
                await removeChromium();
                setConfirming(false);
                setError(null);
              } catch (e) {
                setError(String(e));
              }
            }}
          />
        ) : (
          <Button id={id} variant="outline" size="sm" onClick={() => setConfirming(true)}>
            Remove
          </Button>
        )
      ) : (
        <Button id={id} variant="outline" size="sm" onClick={() => void downloadChromium()}>
          {status.state === "failed" ? "Retry" : "Download"}
        </Button>
      )}
    </SettingRow>
  );
}

/// The connected issue trackers — and **only** those with a sign-in Dray holds.
///
/// Connecting happens on the issues page, not here. That page is the surface
/// with nothing to show without a key, so it is where the field that fixes it
/// belongs; a second copy in this page would be a second form for one slot,
/// and a settings row offering to connect something the reader has never seen
/// is a row they cannot judge. What is left here is what settings are actually
/// for: seeing what is connected, and taking it back.
function IssueTrackerRows({
  integrations,
  busy,
  error,
  disconnect,
  disconnectPlugin,
}: ReturnType<typeof useIntegrations>) {
  const linear = integrations?.linear ?? null;
  return (
    <>
      {linear && (
        <IssueTrackerRow account={linear} busy={busy} error={error} forgets="the key" onDisconnect={disconnect} />
      )}
      {(integrations?.plugins ?? []).map(
        (p) =>
          p.account && (
            <IssueTrackerRow
              key={p.id}
              account={p.account}
              busy={busy}
              forgets="this sign-in"
              onDisconnect={() => disconnectPlugin(p.id)}
            />
          ),
      )}
    </>
  );
}

function IssueTrackerRow({
  account,
  busy,
  error,
  forgets,
  onDisconnect,
}: {
  account: TrackerAccount;
  busy: boolean;
  error?: string | null;
  forgets: string;
  /// Answers why it failed, where the caller holds no error of its own.
  onDisconnect: () => Promise<string | null | void>;
}) {
  const id = useId();
  /// The button arms a confirm that replaces it — the same shape the sidebar's
  /// delete and the PR panel's merge use. Asked for because the key is not
  /// recoverable from here: taking it back means finding the tracker's own
  /// settings page and minting a new one, which is a long way to be sent by a
  /// button pressed on the way to somewhere else.
  const [confirming, setConfirming] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const wrong = error ?? failed;

  return (
    <SettingRow
      id={id}
      // The tracker's own mark on the tile, and its name as the label.
      icon={<TrackerIcon tracker={account.tracker} />}
      label={trackerName(account.tracker)}
      description={
        wrong ? (
          <span className="text-destructive">{wrong}</span>
        ) : confirming ? (
          `Dray will forget ${forgets}. Sessions keep the issues they are tagged with.`
        ) : account.userName ? (
          `${account.orgName}, as ${account.userName}`
        ) : (
          account.orgName
        )
      }
    >
      {confirming ? (
        <CancelOrConfirm
          verb="Disconnect"
          busy={busy}
          onCancel={() => setConfirming(false)}
          onConfirm={async () => {
            setFailed((await onDisconnect()) ?? null);
            setConfirming(false);
          }}
        />
      ) : (
        <Button variant="outline" size="sm" onClick={() => setConfirming(true)}>
          Disconnect
        </Button>
      )}
    </SettingRow>
  );
}

/// Two ways out of the app. An issue leads, since a report there is one the
/// next person with the same bug can find; a message is for what an issue is
/// too heavy for. Both go through `openUrl`, so they land in the reader's own
/// browser rather than turning the app window into one.
function ContactBlock() {
  return (
    <>
      <LinkRow icon={<IconTile><IssueIcon /></IconTile>} title="Open an issue" onOpen={() => void openUrl(ISSUES_URL)} />
      <LinkRow icon={<IconTile><ChatIcon /></IconTile>} title="Message me" onOpen={() => void openUrl(CONTACT_URL)} />
    </>
  );
}

/// Sponsoring, starring, and who already did the first.
///
/// The list is written here and ships with a release — no fetch, so it cannot
/// fail, and a name added is a line in this file.
function SupportBlock() {
  return (
    <>
      <LinkRow icon={<IconTile><HeartIcon /></IconTile>} title="Sponsor" onOpen={() => void openUrl(SPONSOR_URL)} />
      <LinkRow icon={<IconTile><StarIcon /></IconTile>} title="Star on GitHub" onOpen={() => void openUrl(REPO_URL)} />
      {SUPPORTERS.map((s) => (
        <LinkRow
          key={s.name}
          icon={
            s.avatar ? (
              <img src={s.avatar} alt="" className="size-8 shrink-0 rounded-lg object-cover" />
            ) : (
              <IconTile>
                <span className="text-xs font-medium">{initials(s.name)}</span>
              </IconTile>
            )
          }
          title={s.name}
          detail={s.note}
          onOpen={() => void openUrl(s.url)}
        />
      ))}
    </>
  );
}

/// "Guillermo Rauch" → "GR", for a supporter with no picture.
function initials(name: string): string {
  return name
    .split(/\s+/)
    .slice(0, 2)
    .map((w) => w[0]?.toUpperCase() ?? "")
    .join("");
}

type VoiceModel = { state: "missing" | "downloading" | "ready" | "failed"; done: number; total: number };

/// The voice's size on disk before the island has said: a Mac's carries the
/// Python it runs in, where Linux and Windows link the engine.
const VOICE_DISK = IS_MAC ? 118e6 : 73e6;

/// Experiments in the island, each off until turned on. They are the
/// island's own preferences, written as Island's rows are, and its voice model
/// is fetched from here, since the island never downloads on its own.
function LabsSettings() {
  const [prefs, setPrefs] = useState<Record<string, string>>({});
  const [model, setModel] = useState<VoiceModel | null>(null);
  useEffect(() => {
    void invoke<Record<string, string>>("island_prefs").then(setPrefs).catch(() => {});
  }, []);
  const save = (name: string, value: string) => {
    setPrefs((p) => ({ ...p, [name]: value }));
    invoke("set_island_pref", { name, value }).catch((err) => console.warn("[island]", err));
  };
  const downloading = model?.state === "downloading";
  useEffect(() => {
    const read = () =>
      void invoke<VoiceModel>("island_voice_model")
        .then((m) => {
          setModel(m);
          // Off again, so turning it on is the retry.
          if (m.state === "failed") save("island.voice", "off");
        })
        .catch(() => {});
    read();
    if (!downloading) return;
    const timer = setInterval(read, 1000);
    return () => clearInterval(timer);
  }, [downloading]);
  const download = () => {
    setModel((m) => ({ state: "downloading", done: 0, total: m?.total ?? 0 }));
    invoke("download_island_voice_model").catch((err) => console.warn("[island]", err));
  };
  const deleteModel = () => {
    setModel((m) => m && { ...m, state: "missing", done: 0 });
    setPrefs((p) => ({ ...p, "island.voice": "off" }));
    invoke("delete_island_voice_model").catch((err) => console.warn("[island]", err));
  };
  const [confirmDelete, setConfirmDelete] = useState(false);
  const voiceLabel = useId();
  const voice = PHONON_VOICES.find((v) => v.id === prefs["island.phononVoice"]) ?? PHONON_VOICES[0];
  // Recorded once per voice and shipped, so a voice is heard before its model is fetched.
  const sample = useRef<HTMLAudioElement | null>(null);
  const playSample = (id: string) => {
    sample.current?.pause();
    // WebKitGTK plays AAC only where gst-libav is installed, and Opus always.
    sample.current = new Audio(`/voice-phonon-${id}.${IS_LINUX ? "ogg" : "m4a"}`);
    void sample.current.play().catch(() => {});
  };

  return (
    <div className="grid grid-cols-2 gap-px overflow-hidden rounded-xl">
      <LabCard
        label="Voice replies"
        about={`Hear bot replies read aloud when they finish. Takes ${size(model?.total ?? VOICE_DISK)} of disk, and ${IS_MAC ? "280" : "230"} MB of memory while on`}
        picture={<VoicePicture />}
        status={model && <VoiceDownload model={model} />}
        extra={
          <div className="flex items-center gap-1.5">
            <VoicePicker
              value={voice}
              onPick={(id) => {
                save("island.phononVoice", id);
                playSample(id);
              }}
            />
            <Tooltip>
              <TooltipTrigger asChild>
                <Button type="button" size="icon-sm" variant="ghost" aria-label="Play sample" onClick={() => playSample(voice.id)}>
                  <PlayIcon />
                </Button>
              </TooltipTrigger>
              <TooltipContent>Play sample</TooltipContent>
            </Tooltip>
            {model?.state === "ready" && (
              <Tooltip>
                <TooltipTrigger asChild>
                  <Button type="button" size="icon-sm" variant="ghost" aria-label="Delete voice model" className="ml-auto" onClick={() => setConfirmDelete(true)}>
                    <Trash2 />
                  </Button>
                </TooltipTrigger>
                <TooltipContent>Delete voice model</TooltipContent>
              </Tooltip>
            )}
          </div>
        }
        labelId={voiceLabel}
        checked={prefs["island.voice"] === "on"}
        onChange={(next) => {
          save("island.voice", next ? "on" : "off");
          // Asked fresh: the model may have gone since this page read it.
          if (next && !downloading)
            void invoke<VoiceModel>("island_voice_model").then((m) => (m.state === "ready" ? setModel(m) : download()));
        }}
      />
      <LabCard
        label="Message bubbles"
        about="See replies from bots and tasks pop up on screen when they finish. Swipe one away to dismiss it"
        picture={<BubblesPicture />}
        checked={prefs["island.bubbles"] === "on"}
        onChange={(next) => save("island.bubbles", next ? "on" : "off")}
      />
      <AlertDialog open={confirmDelete} onOpenChange={setConfirmDelete}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete the voice model?</AlertDialogTitle>
            <AlertDialogDescription>
              Voice replies turn off. Turning them back on downloads it again, about {size(model?.total ?? 0)}.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction destructive onClick={deleteModel}>
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}

type PhononVoice = (typeof PHONON_VOICES)[number];

/// Phonon's voices a group at a time, the menu kept open on a pick so one voice can be tried after another.
function VoicePicker({ value, onPick }: { value: PhononVoice; onPick: (id: string) => void }) {
  const [accent, setAccent] = useState(value.accent);
  const [gender, setGender] = useState(value.gender);
  const accentLabel = useId();
  const genderLabel = useId();
  return (
    <DropdownMenu
      onOpenChange={(open) => {
        if (open) {
          setAccent(value.accent);
          setGender(value.gender);
        }
      }}
    >
      <DropdownMenuTrigger asChild>
        <Button type="button" size="sm" variant="outline" className="justify-between" aria-label={`Voice: ${value.name}`}>
          {value.name}
          <ChevronDown className="size-3 shrink-0 opacity-60" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="w-64">
        {/* The menu's own keys would move its highlight and typeahead; the tabs keep theirs. */}
        <div className="flex flex-col gap-1 p-1" onKeyDown={(e) => e.stopPropagation()}>
          <span id={accentLabel} hidden>
            Accent
          </span>
          <span id={genderLabel} hidden>
            Gender
          </span>
          <div className="flex gap-1 [&>div]:flex-1 [&_button]:flex-1">
            <SegmentedRadio options={VOICE_ACCENTS} value={accent} onPick={setAccent} labelledBy={accentLabel} />
            <SegmentedRadio options={VOICE_GENDERS} value={gender} onPick={setGender} labelledBy={genderLabel} />
          </div>
        </div>
        <DropdownMenuSeparator />
        <DropdownMenuRadioGroup value={value.id} onValueChange={onPick}>
          {PHONON_VOICES.filter((v) => v.accent === accent && v.gender === gender).map((v) => (
            <DropdownMenuRadioItem key={v.id} value={v.id} onSelect={(e) => e.preventDefault()}>
              {v.name}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

const VOICE_ACCENTS = [
  { id: "US", label: "US" },
  { id: "UK", label: "UK" },
] as const;

const VOICE_GENDERS = [
  { id: "female", label: "Female" },
  { id: "male", label: "Male" },
] as const;

const voices = (accent: "US" | "UK", gender: "female" | "male", names: string[]) =>
  names.map((name) => ({ name, id: name.toLowerCase(), accent, gender }));

/// Phonon's English voices, as its download names them; a sample of each ships in `public/`.
const PHONON_VOICES = [
  ...voices("US", "female", ["Zoey", "Juniper", "Everly", "Harper", "Hadley", "Delia", "Marlowe", "Brooklyn"]),
  ...voices("US", "male", ["Easton", "Micah", "Trevor", "Russell", "Preston", "Miles", "Sterling"]),
  ...voices("UK", "female", ["Maeve", "Freya", "Pippa", "Elodie-Rose", "Imogen", "Lottie", "Bryony", "Tilly"]),
  ...voices("UK", "male", ["Alfie", "Hugh", "Edwin", "Spencer", "Toby", "Teddy", "Reuben"]),
];

function LabCard({
  label,
  labelId,
  about,
  picture,
  status,
  extra,
  checked,
  onChange,
}: {
  label: string;
  labelId?: string;
  about: string;
  picture: ReactNode;
  status?: ReactNode;
  extra?: ReactNode;
  checked: boolean;
  onChange: (next: boolean) => void;
}) {
  const id = useId();
  return (
    // One group with the other cards: square where they meet, the grid rounding its own outer corners.
    <div className="flex flex-col bg-[var(--settings-card,var(--card))] p-2">
      {picture}
      <div className="flex items-center gap-2 px-1.5 pt-3">
        <label id={labelId} htmlFor={id} className="flex-1 text-ui font-medium">
          {label}
        </label>
        <Switch id={id} checked={checked} onCheckedChange={onChange} />
      </div>
      <p className="px-1.5 pt-1 pb-1.5 text-ui text-muted-foreground">{about}</p>
      {status}
      {extra && <div className="px-1.5 pb-1.5">{extra}</div>}
    </div>
  );
}

const LAB_BOT = { shape: "round", hue: 250, colour: "blue" };

/// The bot's face as it moves while its reply is read out.
function VoicePicture() {
  return (
    <div className="flex h-32 items-center justify-center rounded-lg bg-black">
      <span className="animate-talk">
        <BotFace seed="labs" avatar={LAB_BOT} state="alive" motion="full" pace={0.8} className="block size-16" />
      </span>
    </div>
  );
}

/// A screen, menu bar and all, with a bot's replies stacked beside its face up in the corner.
function BubblesPicture() {
  return (
    <div className="relative h-32 overflow-hidden rounded-lg bg-[radial-gradient(120%_90%_at_20%_110%,#f59e0b_0%,#db2777_35%,#4c1d95_70%,#1e1b4b_100%)]">
      <div className="flex h-3 items-center gap-1.5 bg-white/25 px-2 backdrop-blur">
        {/* Apple's mark is a private-use glyph, a box in any font but Apple's. */}
        {IS_MAC && <span className="text-[8px] leading-none text-white"></span>}
        {["w-3", "w-2", "w-2", "w-3"].map((w, i) => (
          <span key={i} className={cn("h-1 rounded-full bg-white/70", w)} />
        ))}
        <span className="ml-auto h-1 w-5 rounded-full bg-white/70" />
      </div>
      <div className="absolute top-7 right-3 flex w-3/5 gap-1.5">
        <BotFace seed="labs" avatar={LAB_BOT} className="size-6 shrink-0" />
        <div className="flex flex-1 flex-col items-start gap-1">
          {["w-full", "w-3/4"].map((w) => (
            <div key={w} className={cn("flex flex-col gap-1 rounded-xl bg-[#0a84ff] px-2.5 py-2", w)}>
              <span className="h-1 w-full rounded-full bg-white/80" />
              <span className="h-1 w-2/3 rounded-full bg-white/80" />
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

const size = (bytes: number) => (bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.round(bytes / 1e6)} MB`);

/// The download's bar and how far along it is, or why it stopped; nothing once it is in or before it starts.
function VoiceDownload({ model }: { model: VoiceModel }) {
  if (model.state === "failed") return <p className="px-1.5 pb-2 text-ui text-destructive">Download failed</p>;
  if (model.state !== "downloading") return null;
  const percent = model.total ? Math.round((model.done / model.total) * 100) : 0;
  return (
    <div className="flex flex-col gap-1.5 px-1.5 pb-2.5">
      <div className="h-1.5 overflow-hidden rounded-full bg-muted" role="progressbar" aria-valuenow={percent} aria-label="Downloading">
        <div className="h-full rounded-full bg-foreground transition-[width] duration-700" style={{ width: `${percent}%` }} />
      </div>
      <span className="text-ui tabular-nums text-muted-foreground">
        {size(model.done)} of {size(model.total)} · {percent}%
      </span>
    </div>
  );
}

const ISLAND_TAPS = [
  { id: "single", label: "Single tap" },
  { id: "double", label: "Double tap" },
] as const;

/// Dray Island's picks. The switch and the key are Dray's to keep, in local
/// storage, and handed to the island at every launch; the rest are the island's
/// own preferences, which its right-click menu writes too, so they are read
/// back from it — on arrival and every few seconds while the window is in
/// front, since a pick made in the island's menu moves no focus here. Every row
/// works while the island is off, so it opens the way the reader left it.
function IslandSettings() {
  const [on, setOn] = useLocalStorage<boolean>(ISLAND_ENABLED, true);
  const [key, setKey] = useLocalStorage<IslandKey>(ISLAND_KEY, "control");
  const [prefs, setPrefs] = useState<Record<string, string>>({});
  const saves = useRef(0);
  const focused = useWindowFocused();
  useEffect(() => {
    if (!focused) return;
    // A click that also focuses the window races this read, whose older answer would undo the pick.
    const read = () => {
      const at = saves.current;
      void invoke<Record<string, string>>("island_prefs").then((p) => at === saves.current && setPrefs(p)).catch(() => {});
    };
    read();
    const timer = setInterval(read, 3000);
    return () => clearInterval(timer);
  }, [focused]);
  const save = (name: string, value: string) => {
    saves.current += 1;
    setPrefs((p) => ({ ...p, [name]: value }));
    invoke("set_island_pref", { name, value }).catch((err) => console.warn("[island]", err));
  };
  const onId = useId();
  const keyId = useId();
  const tapId = useId();
  const holdId = useId();
  const placeId = useId();
  const layoutId = useId();
  const messagesId = useId();
  const double = prefs["island.tap"] === "double";

  return (
    <>
      <Section>
        <SettingRow id={onId} icon={<ToggleIcon />} label="Dray Island">
          <Switch
            id={onId}
            checked={on}
            onCheckedChange={(next) => {
              setOn(next);
              void applyIsland({ on: next, key });
            }}
          />
        </SettingRow>
      </Section>
      <Section>
        <SettingRow id={keyId} icon={<KeyboardIcon />} label="Shortcut">
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button id={keyId} type="button" size="sm" variant="outline" className="justify-between">
                {ISLAND_KEYS.find((k) => k.value === key)?.label}
                <ChevronDown className="size-3 shrink-0 opacity-60" />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuRadioGroup
                value={key}
                onValueChange={(next) => {
                  setKey(next as IslandKey);
                  void applyIsland({ on, key: next as IslandKey });
                }}
              >
                {ISLAND_KEYS.map((k) => (
                  <DropdownMenuRadioItem key={k.value} value={k.value}>
                    {k.label}
                  </DropdownMenuRadioItem>
                ))}
              </DropdownMenuRadioGroup>
            </DropdownMenuContent>
          </DropdownMenu>
        </SettingRow>
        {/* The Linux and Windows island opens on one tap, two opening it
            listening, and takes its screenshot on Super/Win+Shift+2: neither
            is a pick there. */}
        {IS_MAC && (
          <SettingRow
            id={tapId}
            asGroup
            icon={<PointerIcon />}
            label="Open with"
          >
            <SegmentedRadio
              options={ISLAND_TAPS}
              value={double ? "double" : "single"}
              onPick={(v) => save("island.tap", v)}
              labelledBy={tapId}
            />
          </SettingRow>
        )}
        <SettingRow id={holdId} icon={<MicrophoneIcon />} label="Hold to talk, release to send">
          <Switch id={holdId} checked={prefs["island.hold"] === "on"} onCheckedChange={(next) => save("island.hold", next ? "on" : "off")} />
        </SettingRow>
        {IS_MAC && (
          <CaptureKeyRow
            value={prefs["island.captureKey"]}
            taken={on && prefs["island.captureTaken"] === "1"}
            onChange={(v) => save("island.captureKey", v)}
          />
        )}
      </Section>
      <Section title={<span id={placeId}>Position</span>}>
        <PictureRadio
          options={ISLAND_PLACEMENTS}
          value={prefs["island.placement"] === "bottom" ? "bottom" : "notch"}
          onPick={(v) => save("island.placement", v)}
          labelledBy={placeId}
        />
      </Section>
      <Section title={<span id={layoutId}>Layout</span>}>
        <PictureRadio
          options={ISLAND_LAYOUTS}
          value={prefs["island.mode"] === "compact" ? "compact" : "expanded"}
          onPick={(v) => save("island.mode", v)}
          labelledBy={layoutId}
        />
        <SettingRow id={messagesId} icon={<ChatIcon />} label="Messages">
          <Switch
            id={messagesId}
            checked={prefs["island.transcript"] !== "hidden"}
            onCheckedChange={(next) => save("island.transcript", next ? "shown" : "hidden")}
          />
        </SettingRow>
      </Section>
      <Notes>
        <Note icon={<MousePointer2 />}>Right-click the island to change these from the island itself</Note>
        {IS_MAC && <Note icon={<Scan />}>Pinch the island to hide messages, spread two fingers to bring them back</Note>}
      </Notes>
    </>
  );
}

/// A pick drawn as pictures rather than words, since "Compact" or "Bottom"
/// says little until it is seen. The island is drawn in its own black whatever
/// the theme, which is how it looks on screen.
function PictureRadio<T extends string>({
  options,
  value,
  onPick,
  labelledBy,
}: {
  options: readonly { id: T; label: string; hint: string; picture: ReactNode }[];
  value: T;
  onPick: (next: T) => void;
  labelledBy: string;
}) {
  const index = options.findIndex((o) => o.id === value);
  const { refs, onKeyDown } = useRovingGroup(options.length, index, (next) => onPick(options[next].id));

  return (
    <div role="radiogroup" aria-labelledby={labelledBy} onKeyDown={onKeyDown} className="grid grid-cols-2 gap-2 p-2">
      {options.map(({ id, label, hint, picture }, i) => (
        <button
          key={id}
          ref={(el) => {
            refs.current[i] = el;
          }}
          type="button"
          role="radio"
          aria-checked={value === id}
          aria-description={hint}
          tabIndex={value === id ? 0 : -1}
          onClick={() => onPick(id)}
          className="group flex cursor-pointer flex-col gap-2 text-left outline-none"
        >
          {/* The picked one wears the ring, as a theme swatch does. */}
          <div
            className={cn(
              "rounded-[20px] outline-offset-2 transition-[outline-color]",
              "group-focus-visible:outline-2 group-focus-visible:outline-ring",
              value === id ? "outline-2 outline-foreground" : "outline-1 outline-transparent group-hover:outline-border",
            )}
          >
            {picture}
          </div>
          <span className={cn("flex items-center gap-1.5 px-1 text-ui", value === id ? "font-medium text-foreground" : "text-muted-foreground")}>
            {value === id && <Check className="size-3.5 text-accent-add" />}
            {label}
          </span>
        </button>
      ))}
    </div>
  );
}

const orb = (size: string) => <span className={cn("shrink-0 rounded-full bg-gradient-to-br from-sky-300 to-violet-500", size)} />;
const inputLine = (
  <>
    <span className="h-1.5 flex-1 rounded-full bg-white/20" />
    <span className="size-3 shrink-0 rounded-full bg-white/80" />
  </>
);

/// The open panel, with the orb beside the input or alone above it.
function LayoutPicture({ expanded }: { expanded: boolean }) {
  return (
    <div className="flex h-24 flex-col justify-center gap-3 rounded-[18px] bg-black px-4">
      {expanded && <span className="mx-auto">{orb("block size-8")}</span>}
      <div className="flex items-center gap-2">
        {!expanded && orb("size-4")}
        {inputLine}
      </div>
    </div>
  );
}

/// A screen with the panel on it: hanging from the notch, or sitting on the Dock.
function PositionPicture({ bottom }: { bottom: boolean }) {
  const panel = (
    <div className={cn("flex w-3/5 items-center gap-1.5 bg-black px-2", bottom ? "h-6 rounded-lg" : "h-7 rounded-b-lg")}>
      {orb("size-2.5")}
      <span className="h-1 flex-1 rounded-full bg-white/20" />
    </div>
  );
  return (
    <div className={cn("flex h-24 flex-col items-center overflow-hidden rounded-lg bg-muted ring-1 ring-border", bottom ? "justify-end gap-1 pb-1.5" : "justify-start")}>
      {bottom ? (
        <>
          {panel}
          <div className="flex h-3 items-center gap-1 rounded-md bg-foreground/10 px-1.5">
            {[0, 1, 2, 3, 4].map((i) => (
              <span key={i} className="size-1.5 rounded-sm bg-foreground/25" />
            ))}
          </div>
        </>
      ) : (
        <div className="flex w-full flex-col items-center">
          <span className="h-1.5 w-full bg-foreground/10" />
          <div className="-mt-1.5 flex w-full justify-center">{panel}</div>
        </div>
      )}
    </div>
  );
}

/// The Mac's `notch` is the top of the screen on Linux and Windows, which have none.
const ISLAND_PLACEMENTS = [
  IS_MAC
    ? { id: "notch", label: "Notch", hint: "Hanging from the notch.", picture: <PositionPicture bottom={false} /> }
    : { id: "notch", label: "Top", hint: "At the top of the screen.", picture: <PositionPicture bottom={false} /> },
  IS_MAC
    ? { id: "bottom", label: "Bottom", hint: "Above the Dock.", picture: <PositionPicture bottom /> }
    : { id: "bottom", label: "Bottom", hint: "At the bottom of the screen.", picture: <PositionPicture bottom /> },
] as const;
const ISLAND_LAYOUTS = [
  { id: "compact", label: "Compact", hint: "The orb beside the input.", picture: <LayoutPicture expanded={false} /> },
  { id: "expanded", label: "Expanded", hint: "The orb alone, the input under it.", picture: <LayoutPicture expanded /> },
] as const;

/// A global chord, since a screenshot is taken from whatever app is in front.
/// Recorded like the Shortcuts tab's: click, press, Escape backs out and
/// Backspace leaves no chord at all.
function CaptureKeyRow({
  value,
  taken,
  onChange,
}: {
  value: string | undefined;
  /// The island could not register the chord, so pressing it does nothing.
  taken: boolean;
  onChange: (next: string) => void;
}) {
  const id = useId();
  const [recording, setRecording] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const capture = decodeCapture(value);
  const fallback = encodeCapture(DEFAULT_CAPTURE);
  const isDefault = value === undefined || encodeCapture(capture) === fallback;

  return (
    <SettingRow
      id={id}
      icon={<CameraIcon />}
      label="Screenshot key"
      description={
        (refused || taken) && <span className="text-destructive">{refused ?? "Another app already uses this shortcut. Pick another."}</span>
      }
    >
        <span className="flex items-center gap-0.5">
          {!isDefault && (
            <Tooltip>
              <TooltipTrigger asChild>
                <Button variant="ghost" size="icon-xs" aria-label="Reset to default" onClick={() => onChange(fallback)}>
                  <RotateCcw />
                </Button>
              </TooltipTrigger>
              <TooltipContent side="left">Reset to default</TooltipContent>
            </Tooltip>
          )}
          <button
            id={id}
            type="button"
            className={cn(
              "flex h-6 cursor-pointer items-center rounded-md px-1 outline-none focus-visible:ring-3 focus-visible:ring-ring/50",
              recording && "bg-muted",
            )}
            onClick={(e) => {
              e.currentTarget.focus();
              setRecording(true);
              setRefused(null);
            }}
            onBlur={() => setRecording(false)}
            onKeyDown={(e) => {
              if (!recording) return;
              // Stopped here, or the page's Escape listener leaves Settings.
              e.preventDefault();
              e.stopPropagation();
              if (e.key === "Escape") return setRecording(false);
              if (e.key === "Backspace") {
                onChange("none");
                setRecording(false);
                return;
              }
              if (["Meta", "Control", "Alt", "Shift"].includes(e.key)) return;
              const got = captureFrom(e.nativeEvent);
              if ("refused" in got) return setRefused(got.refused);
              onChange(encodeCapture(got.key));
              setRefused(null);
              setRecording(false);
            }}
          >
            {recording ? (
              <span className="text-ui text-muted-foreground">
                Press a shortcut, {IS_MAC ? "⌫" : "Backspace"} for none…
              </span>
            ) : capture ? (
              <KbdGroup>
                {captureCaps(capture).map((cap) => (
                  <Kbd key={cap}>{cap}</Kbd>
                ))}
              </KbdGroup>
            ) : (
              <span className="text-ui text-muted-foreground">Not set</span>
            )}
          </button>
        </span>
    </SettingRow>
  );
}

/// A card of rows, under a quiet heading where the block has no label of its
/// own: the tab's title already names the first card.
function Section({ title, action, children }: { title?: ReactNode; action?: ReactNode; children: ReactNode }) {
  const card = <SettingsCard>{children}</SettingsCard>;
  if (!title) return card;
  return (
    <SettingsSection title={title} action={action}>
      {card}
    </SettingsSection>
  );
}

/// Set and order live in [settingsTabs.ts](../lib/settingsTabs.ts), so a group
/// added later is one id there, one entry here and one body. Icons are Dray's
/// own set from Paper ([DrayIcons](./DrayIcons.tsx)), at the rows' own 14px.
const TAB_LOOKS: Record<SettingsTab, { label: string; Icon: typeof PaletteIcon }> = {
  appearance: { label: "Appearance", Icon: PaletteIcon },
  spaces: { label: "Spaces", Icon: SpacesIcon },
  servers: { label: "Servers", Icon: ServersIcon },
  sandboxes: { label: "Sandboxes", Icon: BoatIcon },
  projects: { label: "Projects", Icon: FolderIcon },
  import: { label: "Import", Icon: DownloadIcon },
  accounts: { label: "Agents", Icon: AgentsIcon },
  cloud: { label: "Cloud", Icon: CloudIcon },
  secrets: { label: "Vault", Icon: VaultIcon },
  transcription: { label: "Transcription", Icon: MicrophoneIcon },
  integrations: { label: "Integrations", Icon: IntegrationsIcon },
  browser: { label: "Browser", Icon: GlobeIcon },
  shortcuts: { label: "Shortcuts", Icon: BoltIcon },
  island: { label: "Island", Icon: ToggleIcon },
  labs: { label: "Labs", Icon: FlaskIcon },
  composer: { label: "Composer", Icon: ChatIcon },
  breaks: { label: "Breaks", Icon: ClockIcon },
  changelog: { label: "Changelog", Icon: ChangelogIcon },
  about: { label: "About", Icon: InfoIcon },
};

export type { SettingsTab };

const SETTINGS_TABS = SETTINGS_TAB_IDS.map((id) => ({ id, ...TAB_LOOKS[id] }));

/// The page's groups as a list down the left, standing where the sidebar
/// stands, with the picked group filling the rest of the window.
///
/// **About holds updates, support and feedback**, which is the one grouping
/// worth arguing about. Each is the app talking about itself rather than doing
/// something for you: which build this is, and how to reach the person who
/// wrote it.
///
/// Bodies are switched, not hidden, unlike the right panel's. There is no
/// scroll position or expensive render to preserve here, and mounting them all
/// would have the external-app scan run on every open whichever tab the reader
/// wanted. The pick resets on close, since this only mounts while open.
function SettingsTabs({
  initialTab,
  onClose,
  children,
}: {
  initialTab: SettingsTab;
  onClose: () => void;
  /// Handed a way to switch tab, which About's link to the changelog needs.
  children: (goTo: (tab: SettingsTab) => void) => Record<SettingsTab, ReactNode>;
}) {
  const id = useId();
  const [tab, setTab] = useState<SettingsTab>(initialTab);
  // A route in from outside — the What's new card's View all, the mic's
  // missing model — can land while the page is already open.
  useEffect(() => setTab(initialTab), [initialTab]);
  // State rather than a ref, since a portal needs the node during render and a
  // ref holds nothing on the first one.
  const [slot, setSlot] = useState<HTMLElement | null>(null);
  const [ownTitle, setOwnTitle] = useState(false);

  const index = SETTINGS_TABS.findIndex((t) => t.id === tab);
  const { refs, onKeyDown } = useRovingGroup(SETTINGS_TABS.length, index, (next) =>
    setTab(SETTINGS_TABS[next].id),
  );

  // Focus lands on the picked group, so the arrows work at once and nothing
  // behind the page keeps it.
  useEffect(() => refs.current[index]?.focus(), []); // eslint-disable-line react-hooks/exhaustive-deps

  // On the document, so Escape leaves from wherever focus is, body included.
  // Anything inside that answers Escape itself — a menu, the chord recorder,
  // the space name field — marks the event handled first, and keeps it.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      e.preventDefault();
      onClose();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onClose]);

  // The main window's own shell, so the list sits on the frame where the
  // sidebar does and the page is the raised sheet beside it.
  return (
    <AppShell
      // Up to the window's top: with no tab row there is nothing for the
      // header to hold over the sheet.
      tall
      header={
        <header className="relative flex h-(--titlebar-h) items-center justify-end px-3" data-tauri-drag-region="deep">
          {/* Where the gear that opened this sits: the sidebar's right end. */}
          <div className="absolute top-1/2 right-[calc(100%-15rem+0.5rem)] -translate-y-1/2">
            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  aria-label="Back"
                  onClick={onClose}
                  className="opacity-80 transition-opacity hover:opacity-100"
                >
                  <ArrowLeft className="size-4" />
                </Button>
              </TooltipTrigger>
              <TooltipContent side="right">
                Back
                <Kbd>Esc</Kbd>
              </TooltipContent>
            </Tooltip>
          </div>
          <WindowControls padded />
        </header>
      }
      sidebar={
        // Scrolls, since the account card above twelve tabs nearly fills a
        // window at its 480px minimum and the shell clips what overflows.
        <aside className="flex min-h-0 w-60 shrink-0 flex-col overflow-y-auto px-2">
          <AccountCard />
          <div
            role="tablist"
            aria-label="Settings"
            aria-orientation="vertical"
            onKeyDown={onKeyDown}
            className="flex flex-col gap-px"
          >
            {SETTINGS_TABS.map(({ id: value, label, Icon }, i) => (
              <TabButton
                key={value}
                ref={(el) => {
                  refs.current[i] = el;
                }}
                role="tab"
                id={`${id}-${value}`}
                aria-selected={tab === value}
                aria-controls={`${id}-panel`}
                tabIndex={tab === value ? 0 : -1}
                active={tab === value}
                onClick={() => setTab(value)}
                className="flex h-7 cursor-pointer items-center gap-1.5 px-1.5 text-left"
              >
                <Icon className="size-3.5 shrink-0" />
                {label}
              </TabButton>
            ))}
          </div>
        </aside>
      }
      footer={null}
    >
      {/* The scroll box spans the sheet so the bar sits at its edge; the text
          inside is capped, since a row stretched across a wide window leaves
          its label and its switch a screen apart. `shrink-0` on the sections,
          since a column flex item shrinks toward its content before the
          container agrees to scroll. */}
      <div className="min-h-0 flex-1 overflow-y-auto">
        {/* Centred: the column is cards now, and cards read as the page rather
            than as rows hung off its left edge. */}
        <div className="mx-auto flex w-full max-w-160 flex-col gap-4 px-8 pt-2 pb-16 [&>*]:shrink-0">
          {/* A tab hangs a header action here through a portal. The slot is
              `contents`, so what lands in it lays out in this row — an action
              takes `ml-auto` to the far end, a back arrow `-order-1` to lead
              the title. */}
          {/* No line under the title: what a tab is for is said in its notes,
              under its cards. */}
          <div className={cn("flex h-8 items-center gap-2", ownTitle && "hidden")}>
            <h1 className="text-lg font-medium tracking-[-0.01em]">{SETTINGS_TABS[index].label}</h1>
            <div ref={setSlot} className="contents" />
          </div>
          <div
            role="tabpanel"
            id={`${id}-panel`}
            aria-labelledby={`${id}-${tab}`}
            className="flex flex-col gap-4 [&>*]:shrink-0"
          >
            <SettingsHeaderSlot.Provider value={slot}>
              <SettingsOwnTitle.Provider value={setOwnTitle}>{children(setTab)[tab]}</SettingsOwnTitle.Provider>
            </SettingsHeaderSlot.Provider>
          </div>
        </div>
      </div>
    </AppShell>
  );
}
