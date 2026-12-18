import { openUrl } from "@tauri-apps/plugin-opener";
import {
  ArrowLeft,
  ArrowRight,
  Check,
  Clock,
  Copy,
  Bug,
  ChevronDown,
  Folder,
  SquareTerminal,
  ExternalLink,
  Globe,
  RotateCcw,
  RotateCw,
  Server,
  Share2,
  Smartphone,
  SquareDashedMousePointer,
  Trash2,
  Unplug,
  X,
} from "lucide-react";
import { DocumentPlusIcon } from "@heroicons/react/16/solid";
import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";

import BotAvatar from "@/components/BotAvatar";
import Favicon, { hostOf } from "@/components/browser/Favicon";
import RecordingNotice from "@/components/browser/RecordingNotice";
import { useMachineLabel, useTurnNewTab, type TerminalPlace, type TurnKind } from "@/components/layout/ViewTabs";
import SessionAvatar from "@/components/SessionAvatar";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import ProfileAvatar from "@/components/browser/ProfileAvatar";
import Spinner from "@/components/ui/spinner";
import { Button, buttonVariants } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useCopied } from "@/hooks/useCopied";
import {
  claimPin,
  claimPresenter,
  pinStillPainted,
  releasePin,
  usePinStill,
  releaseAfterPaint,
  downloadChromium,
  listLocalServers,
  navigate,
  normalizeUrl,
  openDevTools,
  openInBrowser,
  openServer,
  shareReady,
  shareServer,
  pageColour,
  stoppedServer,
  stopShare,
  trackBrowserOpen,
  pickElement,
  removeCustomDevice,
  saveCustomDevice,
  setUrlDraft,
  useOpeningUrl,
  useBlankTabs,
  setResponsive,
  useOpenError,
  useResponsive,
  setViewport,
  snapshotPainted,
  browserHistory,
  setSuggesting,
  useBrowserSnapshot,
  useBrowserTabs,
  useChromium,
  useCustomDevices,
  usePendingTab,
  useUrlDraft,
  usePicking,
  useRecordedTab,
  recordingStart,
  useViewport,
  VIEWPORT_PRESETS,
  OWN_PROFILE,
  pickProfile,
  profileOf,
  usualProfile,
  useBrowserProfiles,
  useSessionSpace,
  type Snapshot as BrowserSnapshot,
  type BrowserTab,
  type Device,
  type LocalServer,
  type StoppedServer,
  type Viewport,
  tint,
} from "@/lib/browser";
import { seededAvatar } from "@/lib/botAvatar";
import { botAt, useBots } from "@/lib/bots";
import { chromiumBusy, chromiumPercent, describeChromium } from "@/lib/chromium";
import { bareUrl, matchHistory, type BrowserVisit } from "@/lib/history";
import { useWindowFocused } from "@/lib/focus";
import { sendToTask } from "@/lib/sendToTask";
import { serverName, useServers } from "@/lib/servers";
import { LOCAL, serverOfPath, serverOfSession } from "@/lib/transport";
import { zoomLevel } from "@/lib/zoom";
import { cn } from "@/lib/utils";
import type { ChromiumStatus, SessionIndexItem } from "@/types/events";

/// The element picker is built and parked: it works, but what it drops into
/// the composer wants a screenshot beside it before it is worth a button.
const PICKER = false;

/// The toolbar sits on the card surface, a step off the ghost hover fill at
/// best, so a hovered button there was invisible. A wash of the foreground
/// instead.
const TOOL_BTN = "hover:bg-foreground/10 aria-expanded:bg-foreground/10";

/// Every tooltip here opens upward. Below the toolbar is the page, a native
/// view nothing in the DOM can draw over, so a tooltip dropped there is a
/// tooltip nobody sees.
const TIP_SIDE = "top" as const;

/// How many of the session's visited pages the empty state lists.
const RECENT = 8;

/// The session's visited pages, read each time `when` turns true. Keyed on
/// the session, so a switch never shows the last session's list for a frame.
function useHistory(sessionId: string, when: boolean): BrowserVisit[] {
  const [read, setRead] = useState<{ sessionId: string; visits: BrowserVisit[] } | null>(null);
  useEffect(() => {
    if (!when) return;
    let live = true;
    void browserHistory(sessionId).then((visits) => live && setRead({ sessionId, visits }));
    return () => {
      live = false;
    };
  }, [sessionId, when]);
  return read?.sessionId === sessionId ? read.visits : [];
}

/// The session's browser: URL bar, navigation, and the page. Its tabs are
/// the titlebar's own row (`ViewTabs`).
///
/// The page is a native view Chromium draws into the window above the
/// webview; nothing here renders it. The stage below reports its rect and
/// Rust moves the view onto it.
export default function BrowserPane({
  sessionId,
  active,
  tab,
  onClose,
  tasks,
  own,
}: {
  sessionId: string;
  active: boolean;
  /// A bot's tasks, where this is the bot's browser: their servers open here.
  tasks?: readonly SessionIndexItem[];
  /// The browser's own session, asked to restart a server it ran.
  own?: SessionIndexItem;
  /// A split pane's one tab, drawn whatever the strip has active. Such a
  /// pane has no device sizes: those are the session's, and its main view's.
  tab?: number;
  /// A split pane's close, at the URL bar's far end: the pane has no header.
  onClose?: () => void;
}) {
  const pinned = tab !== undefined;
  const tabs = useBrowserTabs(sessionId) ?? [];
  const pending = usePendingTab(sessionId) && !pinned;
  const current = pinned
    ? (tabs.find((t) => t.id === tab) ?? null)
    : pending
      ? null
      : (tabs.find((t) => t.active) ?? null);
  const sessionViewport = useViewport(sessionId);
  const viewport = pinned ? null : sessionViewport;
  // Responsive with no size typed is a flag; with one, it is a viewport.
  const sessionResponsive = useResponsive(sessionId);
  const responsive = !pinned && (sessionResponsive || viewport?.preset === "responsive");
  const key = useId();
  const sessionSnapshot = useBrowserSnapshot(sessionId);
  const pinStill = usePinStill(key);
  const snapshot: BrowserSnapshot | null = pinned
    ? pinStill?.url
      ? { sessionId, url: pinStill.url }
      : null
    : sessionSnapshot;
  const onSnapshotPainted = (of: BrowserSnapshot) =>
    pinned ? pinStill && pinStillPainted(key, pinStill) : snapshotPainted(of);
  const recorded = useRecordedTab(sessionId);
  const stageRef = useRef<HTMLDivElement>(null);
  const frameRef = useRef<HTMLDivElement>(null);
  // The empty state stands in for the page: nothing open, or a new tab
  // waiting for its first URL.
  const empty = !current;
  // A dev server gone from under the tab: our page stands in for Chromium's.
  const stopped = current ? stoppedServer(current, sessionId) : null;
  const hidden = empty || stopped !== null;

  useEffect(() => {
    const stage = stageRef.current;
    const release = () => (pinned ? releasePin(key) : releaseAfterPaint(key));
    if (!active || !stage || hidden) {
      release();
      return;
    }
    // The device frame is the page when one is set; the native view cannot
    // be clipped by the DOM, so the frame is sized to fit the stage below.
    const report = () => {
      const rect = (frameRef.current ?? stage).getBoundingClientRect();
      if (tab !== undefined) claimPin(key, { sessionId, tab, rect });
      else claimPresenter(key, { priority: 2, sessionId, rect });
    };
    report();
    const observer = new ResizeObserver(report);
    // A resize alone misses a move: a left panel slides without changing
    // size when the sidebar beside it collapses or is dragged. Whatever
    // moves the stage resizes one of its ancestors' siblings, so watch those.
    for (let el: Element | null = stage; el && el !== document.body; el = el.parentElement) {
      for (const sibling of el.parentElement?.children ?? []) observer.observe(sibling);
    }
    if (frameRef.current) observer.observe(frameRef.current);
    window.addEventListener("resize", report);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", report);
      release();
    };
  }, [sessionId, key, active, hidden, viewport, pinned, tab]);

  // The page's size in responsive mode, which is what Save keeps. In page
  // pixels: the view is placed in window points, so the app's own zoom
  // scales what the page lays out at.
  const [room, setRoom] = useState({ width: 0, height: 0 });
  useEffect(() => {
    const stage = stageRef.current;
    if (!stage) return;
    const read = () =>
      setRoom({
        width: Math.round(stage.clientWidth * zoomLevel()),
        height: Math.round(stage.clientHeight * zoomLevel()),
      });
    read();
    const observer = new ResizeObserver(read);
    observer.observe(stage);
    return () => observer.disconnect();
  }, []);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <Chrome
        sessionId={sessionId}
        current={current && { ...current, background: pageColour(current, sessionId) }}
        pending={pending}
        tab={tab}
        onClose={onClose}
      />
      {!hidden &&
        (responsive ? (
          <SaveSizeBar key={sessionId} sessionId={sessionId} size={viewport ?? room} />
        ) : (
          // Keyed on session and device, so a delete question never carries to
          // another; the pane stays mounted across session switches.
          viewport && <SizeBar key={`${sessionId}:${viewport.preset}`}sessionId={sessionId} viewport={viewport} />
        ))}
      <div
        ref={stageRef}
        className={cn(
          // Bare, so the frame between the page hiding and the next view
          // showing is the sheet the next view sits on, not a flash of the
          // page colour under it.
          "relative min-h-0 flex-1",
          viewport && !hidden && "flex items-start justify-center overflow-hidden bg-surface-raised p-3",
        )}
      >
        {empty && pinned ? (
          <div className="flex h-full items-center justify-center text-ui text-muted-foreground">
            This page was closed.
          </div>
        ) : empty ? (
          <EmptyState sessionId={sessionId} active={active} tasks={tasks} own={own} />
        ) : stopped ? (
          // Keyed on the tab, so another tab's ask in flight never shows here.
          <StoppedPage
            key={`${sessionId}:${current!.id}`}
            sessionId={sessionId}
            active={active}
            tasks={tasks}
            own={own}
            stopped={stopped}
            tab={tab}
          />
        ) : viewport ? (
          // Clamped to the stage on both axes rather than scrolled or scaled:
          // the page is a native view the DOM can neither clip nor shrink,
          // and Chromium would not paint reliably under either (#332).
          <div
            ref={frameRef}
            className="relative shrink-0 rounded-sm shadow-[0_0_0_1px_var(--border)]"
            style={{
              // Device sizes are page pixels, which is what the native view is
              // placed in; the app's own zoom would scale them a second time.
              width: `min(${viewport.width / zoomLevel()}px, 100%)`,
              height: `min(${viewport.height / zoomLevel()}px, 100%)`,
            }}
          >
            <Snapshot of={snapshot} onPainted={onSnapshotPainted} />
          </div>
        ) : (
          <Snapshot of={snapshot} onPainted={onSnapshotPainted} />
        )}
        {current && current.id === recorded && <RecordingNotice since={recordingStart(sessionId)} />}
      </div>
    </div>
  );
}

/// Stands in for the native view while a modal has it hidden, and while a
/// shot is under way. Fills the same rect the view did, so the capture
/// lands with no scaling.
///
/// **A shot draws this and nothing else.** A scrim and a camera sat over it
/// for a while, and they were the only thing anybody could see: the still
/// is the page, pixel for pixel, so freezing it is invisible by
/// construction and anything drawn on top is a flash where there was none.
/// A screenshot is not an event the reader has to be told about — they
/// asked for it, and the file lands in the transcript.
function Snapshot({ of, onPainted }: { of: BrowserSnapshot | null; onPainted: (of: BrowserSnapshot) => void }) {
  if (!of?.url) return null;
  return (
    <img
      src={of.url}
      alt=""
      className="absolute inset-0 h-full w-full"
      onLoad={(e) => {
        void e.currentTarget
          .decode()
          .catch(() => undefined)
          .then(() => onPainted(of));
      }}
    />
  );
}

/// A browser's load line along the toolbar's bottom edge. Chromium reports
/// loading and not how far along it is, so the bar crawls toward 90% and
/// snaps to the end when the load stops. Transitions rather than keyframes,
/// since the finish has to start from wherever the crawl had got to.
function LoadBar({ loading }: { loading: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const bar = ref.current;
    if (!bar) return;
    if (loading) {
      bar.style.transition = "none";
      bar.style.opacity = "1";
      bar.style.transform = "scaleX(0)";
      // Commits the reset, or the crawl starts from where the last load ended.
      void bar.offsetWidth;
      bar.style.transition = "transform 10s cubic-bezier(0.1, 0.7, 0.2, 1)";
      bar.style.transform = "scaleX(0.9)";
    } else {
      bar.style.transition = "transform 200ms ease-out, opacity 300ms ease 200ms";
      bar.style.transform = "scaleX(1)";
      bar.style.opacity = "0";
    }
  }, [loading]);
  return (
    <div
      ref={ref}
      aria-hidden
      className="pointer-events-none absolute inset-x-0 -bottom-px h-0.5 origin-left bg-linear-to-r from-[#a8dde3] to-[#4f8fc6] opacity-0"
    />
  );
}

/// The URL bar, coloured the way Chrome does it: the toolbar takes the card,
/// or the page's own colour, and the URL field is cut into it. Palette rungs, never `--muted` or `--surface-well`:
/// those are washes with no hue, and in light mode they drew a grey bar
/// across a tinted page. The field's rung differs by mode because the ramp
/// does: `--surface-raised` is a clear step below the card in light and
/// all but the same colour in dark, where `--background` is the step.
function Chrome({
  sessionId,
  current,
  pending,
  tab,
  onClose,
}: {
  sessionId: string;
  current: BrowserTab | null;
  pending: boolean;
  /// A split pane's tab: every control acts on it, and the session-wide ones
  /// (picker, device sizes) are left to the main view.
  tab?: number;
  onClose?: () => void;
}) {
  const pinned = tab !== undefined;
  const openError = useOpenError(sessionId);
  const inputRef = useRef<HTMLInputElement>(null);
  const picking = usePicking(sessionId);
  const opening = useOpeningUrl(sessionId);
  const url = current?.url ?? opening ?? "";
  const loading = current ? current.loading : opening !== null;
  const blanks = useBlankTabs(sessionId);
  const draftKey = `${sessionId}:${blanks.active !== null && !pinned ? `blank:${blanks.active}` : `page:${current?.id}`}`;
  // Per tab, as a browser's are: each new tab keeps what was typed into it.
  const draft = useUrlDraft(draftKey);
  const setDraft = (value: string | null) => setUrlDraft(draftKey, value);
  // A new tab is for typing into.
  useEffect(() => {
    if (pending) inputRef.current?.focus();
  }, [pending]);

  // The pages this session visited, matched against what is typed. Read on
  // focus, so a page opened since is in the list next time.
  const [focused, setFocused] = useState(false);
  const [highlight, setHighlight] = useState(-1);
  const [dismissed, setDismissed] = useState(false);
  const history = useHistory(sessionId, focused);
  const matches = draft === null ? [] : matchHistory(history, draft);
  const suggesting = focused && !dismissed && matches.length > 0;
  const picked = suggesting && highlight >= 0 ? matches[highlight] : undefined;
  const listId = useId();
  useEffect(() => {
    setSuggesting(suggesting);
    return () => setSuggesting(false);
  }, [suggesting]);

  const open = (raw: string, newTab: boolean) => {
    const target = normalizeUrl(raw);
    if (!target) return;
    void (pinned ? openInBrowser(sessionId, target, false, null, tab) : openInBrowser(sessionId, target, newTab, blanks.active))
      .then(() => trackBrowserOpen(target))
      .catch(() => undefined);
  };

  return (
    <div className="shrink-0">
      {/* The page's own colour where it has reported one, the way a browser
          tints its toolbar; bare with no page at all. */}
      <div
        className={cn(
          // Ink at low opacity rather than `border-border`, which some themes
          // draw close to the background; under `tint` it flips with the page.
          // `text-foreground` re-resolves the ink here: inherited, `color` is
          // already computed from the page's tokens and `tint` cannot reach it.
          "relative flex h-9 items-center gap-0.5 border-b border-foreground/10 px-1.5 text-foreground",
          current && !current.background && "bg-card",
        )}
        style={current?.background ? tint(current.background) : undefined}
      >
        {/* Keyed, so a tab switch starts its own bar rather than finishing another's. */}
        <LoadBar key={current?.id ?? "new"} loading={loading} />
        <Button
          variant="ghost"
          size="icon-sm"
          className={TOOL_BTN}
          aria-label="Back"
          disabled={!current?.canGoBack}
          onClick={() => void navigate(sessionId, "back", tab)}
        >
          <ArrowLeft className="size-3.5" />
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          className={TOOL_BTN}
          aria-label="Forward"
          disabled={!current?.canGoForward}
          onClick={() => void navigate(sessionId, "forward", tab)}
        >
          <ArrowRight className="size-3.5" />
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          className={TOOL_BTN}
          aria-label={current?.loading ? "Stop" : "Reload"}
          disabled={!current}
          onClick={(e) =>
            void navigate(
              sessionId,
              current?.loading ? "stop" : e.shiftKey ? "hard_reload" : "reload",
              tab,
            )
          }
        >
          {current?.loading ? <X className="size-3.5" /> : <RotateCw className="size-3.5" />}
        </Button>
        <form
          className="relative min-w-0 flex-1"
          onSubmit={(e) => {
            e.preventDefault();
            open(picked?.url ?? draft ?? url, !current);
            setDraft(null);
            inputRef.current?.blur();
          }}
        >
          <input
            ref={inputRef}
            value={draft ?? url}
            placeholder="Search or enter a URL"
            spellCheck={false}
            autoCapitalize="off"
            autoCorrect="off"
            role="combobox"
            aria-expanded={suggesting}
            aria-controls={listId}
            aria-autocomplete="list"
            onChange={(e) => {
              setDraft(e.target.value);
              setHighlight(-1);
              setDismissed(false);
            }}
            onKeyDown={(e) => {
              if (!suggesting) return;
              if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                e.preventDefault();
                const step = e.key === "ArrowDown" ? 1 : -1;
                setHighlight((h) => Math.max(-1, Math.min(matches.length - 1, h + step)));
              } else if (e.key === "Escape") {
                e.preventDefault();
                setDismissed(true);
              }
            }}
            onFocus={(e) => {
              e.target.select();
              setFocused(true);
            }}
            // A page's field goes back to its address; a new tab keeps what
            // was typed into it until it is closed or opened.
            onBlur={() => {
              setFocused(false);
              setHighlight(-1);
              if (current) setDraft(null);
            }}
            className={cn(
              "h-7 w-full rounded-md px-2.5 font-mono text-ui outline-none transition-colors",
              // Bare over a page, so the row reads as the page's own; a wash of
              // the foreground on focus, which `tint` flips to white over a dark
              // page and black over a light one. No hover wash: leaving the
              // field downward lands on the native page view, so the webview
              // never hears the pointer go and `:hover` sticks.
              current
                ? "bg-transparent focus:bg-foreground/10"
                : "bg-surface-raised dark:bg-background",
            )}
          />
          {suggesting && (
            <ul
              id={listId}
              role="listbox"
              className="absolute inset-x-0 top-full z-50 mt-1 overflow-hidden rounded-lg bg-popover p-1 text-ui text-popover-foreground shadow-md ring-1 ring-foreground/10 backdrop-blur-xl"
            >
              {matches.map((visit, i) => (
                <li
                  key={visit.url}
                  role="option"
                  aria-selected={i === highlight}
                  // Down, not click: a click lands after the field's blur has
                  // already put the address back and closed the list.
                  onMouseDown={(e) => {
                    e.preventDefault();
                    open(visit.url, !current);
                    setDraft(null);
                    inputRef.current?.blur();
                  }}
                  onMouseEnter={() => setHighlight(i)}
                  className={cn(
                    "flex cursor-default items-center gap-2 rounded-md px-2 py-1",
                    i === highlight && "bg-accent text-accent-foreground",
                  )}
                >
                  <Favicon tab={visit} />
                  <span className="shrink-0 truncate font-mono">{bareUrl(visit.url)}</span>
                  {visit.title && <span className="min-w-0 truncate text-muted-foreground">{visit.title}</span>}
                </li>
              ))}
            </ul>
          )}
        </form>
        {PICKER && !pinned && (
          <Tooltip>
            <TooltipTrigger asChild>
              <Button
                variant="ghost"
                size="icon-sm"
                aria-label={picking ? "Cancel picking" : "Pick an element for the chat"}
                aria-pressed={picking}
                disabled={!current}
                className={cn(TOOL_BTN, picking && "bg-primary/15 text-primary")}
                onClick={() => void pickElement(sessionId, !picking)}
              >
                <SquareDashedMousePointer className="size-3.5" />
              </Button>
            </TooltipTrigger>
            <TooltipContent side={TIP_SIDE}>
              {picking ? "Click an element, or Esc" : "Pick an element for the chat"}
            </TooltipContent>
          </Tooltip>
        )}
        {!pinned && <ProfileMenu sessionId={sessionId} />}
        {!pinned && <DeviceMenu sessionId={sessionId} disabled={!current} />}
        <Button
          variant="ghost"
          size="icon-sm"
          className={TOOL_BTN}
          aria-label="Developer tools"
          disabled={!current}
          onClick={() => void openDevTools(sessionId, tab)}
        >
          <Bug className="size-3.5" />
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          className={TOOL_BTN}
          aria-label="Open in system browser"
          disabled={!current}
          onClick={() => void openUrl(url).catch(console.error)}
        >
          <ExternalLink className="size-3.5" />
        </Button>
        {/* No tooltip: a cross says what it does. */}
        {onClose && (
          <Button variant="ghost" size="icon-sm" className={TOOL_BTN} onClick={onClose} aria-label="Close pane">
            <X className="size-3.5" />
          </Button>
        )}
      </div>
      {openError && (
        <p className={cn("px-3 pb-1.5 text-ui text-destructive", current && "bg-card")}>{openError}</p>
      )}
    </div>
  );
}

/// Device size, picked where the button is: a native `<select>` laid over the
/// icon, so the menu is macOS's own. That is the point of it — an in-app menu
/// lands on the page, and the page is a native view nothing in the DOM draws
/// over, so opening one swapped the page for a picture of it (a flash) and a
/// pick made behind that picture came back with the view at a stale size.
/// A native menu is drawn above everything and touches neither.
///
/// Default clears everything and draws no bar; Responsive fills the pane the
/// same way but puts the bar up, so its size can be saved as a device.
function DeviceMenu({ sessionId, disabled }: { sessionId: string; disabled: boolean }) {
  const viewport = useViewport(sessionId);
  const responsive = useResponsive(sessionId);
  const saved = useCustomDevices();
  const apply = (next: Viewport | null) => setViewport(sessionId, next);
  const option = (d: Device) => (
    <option key={d.id} value={d.id}>
      {d.label}
    </option>
  );

  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <div className="group/device relative">
          <span
            aria-hidden
            className={cn(
              buttonVariants({ variant: "ghost", size: "icon-sm" }),
              "group-hover/device:bg-foreground/10",
              (viewport || responsive) && "bg-foreground/10",
              disabled && "opacity-50",
            )}
          >
            <Smartphone className="size-3.5" />
          </span>
          <select
            aria-label="Device size"
            disabled={disabled}
            value={viewport?.preset ?? (responsive ? "responsive" : "default")}
            onChange={(e) => {
              if (e.target.value === "responsive") return setResponsive(sessionId);
              const d = [...VIEWPORT_PRESETS, ...saved].find((x) => x.id === e.target.value);
              apply(d ? { preset: d.id, width: d.width, height: d.height } : null);
            }}
            className="absolute inset-0 cursor-default appearance-none opacity-0"
          >
            <option value="default">Default</option>
            <option value="responsive">Responsive</option>
            {VIEWPORT_PRESETS.map(option)}
            {/* A disabled row rather than an <optgroup>, which macOS draws
                with its items indented off the rest of the list. */}
            {saved.length > 0 && (
              <option disabled value="">
                Saved
              </option>
            )}
            {saved.map(option)}
          </select>
        </div>
      </TooltipTrigger>
      <TooltipContent side={TIP_SIDE}>Device size</TooltipContent>
    </Tooltip>
  );
}

/// Which profile this session's tabs use, picked the way `DeviceMenu` picks a
/// size and for its reason: a native menu draws over the page's view. Lit
/// where the session is off what its space or the setting would give it.
/// Open tabs move over and reload.
function ProfileMenu({ sessionId }: { sessionId: string }) {
  const state = useBrowserProfiles();
  const space = useSessionSpace(sessionId);
  if (!state) return null;
  const value = profileOf(state, sessionId, space);
  const usual = usualProfile(state, space);

  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <div className="group/profile relative">
          <span
            aria-hidden
            className={cn(
              buttonVariants({ variant: "ghost", size: "icon-sm" }),
              "group-hover/profile:bg-foreground/10",
              value !== usual && "bg-foreground/10",
            )}
          >
            <ProfileAvatar id={value} size={14} className="size-3.5" />
          </span>
          <select
            aria-label="Profile"
            value={value}
            onChange={(e) => void pickProfile(sessionId, e.target.value)}
            className="absolute inset-0 cursor-default appearance-none opacity-0"
          >
            {state.profiles.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
            <option value={OWN_PROFILE}>This task</option>
          </select>
        </div>
      </TooltipTrigger>
      <TooltipContent side={TIP_SIDE}>
        {value === OWN_PROFILE ? "This task's own profile" : `Profile: ${state.profiles.find((p) => p.id === value)?.name}`}
      </TooltipContent>
    </Tooltip>
  );
}

const BAR = "flex h-8 shrink-0 items-center gap-1.5 border-b border-border bg-card px-2 text-ui";

// Wide enough for four digits, with the native stepper off — it sat on the
// digits and stepped by one pixel.
const SIZE_INPUT =
  "h-6 w-16 rounded-md bg-surface-raised dark:bg-background px-2 font-mono text-ui tabular-nums outline-none focus:ring-1 focus:ring-ring [appearance:textfield] [&::-webkit-inner-spin-button]:appearance-none [&::-webkit-outer-spin-button]:appearance-none";

/// A typed size, clamped, or `fallback` where the field holds no number.
function clampSize(raw: string, fallback: number) {
  const n = Math.round(Number(raw));
  return n ? Math.max(200, Math.min(4000, n)) : fallback;
}

/// Responsive mode's bar: the page's size, editable, and Save to keep it as
/// a device under a name, or under the size itself. Untouched, the size is
/// the pane's own and follows it; typed into, the page lays out at that.
function SaveSizeBar({
  sessionId,
  size,
}: {
  sessionId: string;
  size: { width: number; height: number };
}) {
  const [width, setWidth] = useState(String(size.width));
  const [height, setHeight] = useState(String(size.height));
  const [name, setName] = useState("");
  // The pane resizing, or a typed size landing, moves the fields with it.
  useEffect(() => {
    setWidth(String(size.width));
    setHeight(String(size.height));
  }, [size.width, size.height]);

  const typed = () => ({
    width: clampSize(width, size.width),
    height: clampSize(height, size.height),
  });
  // On blur and Enter, not per keystroke: clamped per keystroke, the "1" of
  // "1200" became 200 before the rest could be typed.
  const commit = () => {
    const next = typed();
    setWidth(String(next.width));
    setHeight(String(next.height));
    if (next.width !== size.width || next.height !== size.height) {
      setViewport(sessionId, { preset: "responsive", ...next });
    }
  };
  const save = () => {
    const next = typed();
    const device = saveCustomDevice(name, next.width, next.height);
    setViewport(sessionId, { preset: device.id, ...next });
    setName("");
  };
  const onEnter = (action: () => void) => (e: React.KeyboardEvent) => {
    if (e.key === "Enter") action();
  };

  return (
    <div className={BAR}>
      <input
        type="number"
        aria-label="Width"
        value={width}
        onChange={(e) => setWidth(e.target.value)}
        onBlur={commit}
        onKeyDown={onEnter(commit)}
        className={SIZE_INPUT}
      />
      <span className="text-muted-foreground">×</span>
      <input
        type="number"
        aria-label="Height"
        value={height}
        onChange={(e) => setHeight(e.target.value)}
        onBlur={commit}
        onKeyDown={onEnter(commit)}
        className={SIZE_INPUT}
      />
      <input
        aria-label="Name"
        value={name}
        placeholder="Name (optional)"
        spellCheck={false}
        onChange={(e) => setName(e.target.value)}
        onKeyDown={onEnter(save)}
        className="h-6 w-32 min-w-0 rounded-md bg-surface-raised px-2 text-ui outline-none focus:ring-1 focus:ring-ring dark:bg-background"
      />
      <Button variant="ghost" size="sm" className={cn("h-6", TOOL_BTN)} onClick={save}>
        Save
      </Button>
      <Tooltip>
        <TooltipTrigger asChild>
          <Button
            variant="ghost"
            size="icon-sm"
            className={cn("ml-auto", TOOL_BTN)}
            aria-label="Close"
            onClick={() => setViewport(sessionId, null)}
          >
            <X className="size-3.5" />
          </Button>
        </TooltipTrigger>
        <TooltipContent side={TIP_SIDE}>Close</TooltipContent>
      </Tooltip>
    </div>
  );
}

/// The device in use, under the toolbar for as long as one is: its name,
/// its size, rotate, and delete for a saved one.
function SizeBar({ sessionId, viewport }: { sessionId: string; viewport: Viewport }) {
  const saved = useCustomDevices();
  const own = saved.find((d) => d.id === viewport.preset);
  const device = VIEWPORT_PRESETS.find((d) => d.id === viewport.preset) ?? own;
  const [confirming, setConfirming] = useState(false);
  const apply = (next: Viewport | null) => setViewport(sessionId, next);

  if (confirming && own) {
    return (
      <div className={BAR}>
        <span className="min-w-0 truncate">Delete “{own.label}”?</span>
        <Button
          variant="ghost"
          size="sm"
          className="ml-auto h-6 text-destructive hover:bg-destructive/10 hover:text-destructive"
          onClick={() => {
            removeCustomDevice(own.id);
            apply(null);
          }}
        >
          Delete
        </Button>
        <Button
          variant="ghost"
          size="sm"
          className={cn("h-6", TOOL_BTN)}
          autoFocus
          onClick={() => setConfirming(false)}
        >
          Cancel
        </Button>
      </div>
    );
  }

  return (
    <div className={BAR}>
      {device && <span className="min-w-0 truncate">{device.label}</span>}
      <span className="shrink-0 font-mono text-muted-foreground tabular-nums">
        {viewport.width} × {viewport.height}
      </span>
      <Tooltip>
        <TooltipTrigger asChild>
          <Button
            variant="ghost"
            size="icon-sm"
            className={TOOL_BTN}
            aria-label="Rotate"
            onClick={() => apply({ ...viewport, width: viewport.height, height: viewport.width })}
          >
            <RotateCcw className="size-3.5" />
          </Button>
        </TooltipTrigger>
        <TooltipContent side={TIP_SIDE}>Rotate</TooltipContent>
      </Tooltip>
      {own && (
        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              variant="ghost"
              size="icon-sm"
              className={TOOL_BTN}
              aria-label={`Delete ${own.label}`}
              onClick={() => setConfirming(true)}
            >
              <Trash2 className="size-3.5" />
            </Button>
          </TooltipTrigger>
          <TooltipContent side={TIP_SIDE}>Delete this size</TooltipContent>
        </Tooltip>
      )}
      <Tooltip>
        <TooltipTrigger asChild>
          <Button
            variant="ghost"
            size="icon-sm"
            className={cn("ml-auto", TOOL_BTN)}
            aria-label="Close"
            onClick={() => apply(null)}
          >
            <X className="size-3.5" />
          </Button>
        </TooltipTrigger>
        <TooltipContent side={TIP_SIDE}>Close</TooltipContent>
      </Tooltip>
    </div>
  );
}

/// What to open when nothing is: this checkout's dev servers, the session's
/// own marked. Polled while on screen, since a server starting is the
/// moment the list is looked at.
///
/// The panel's is not, and has no row slot to turn.
function EmptyState({
  sessionId,
  active,
  tasks,
  own,
}: {
  sessionId: string;
  active: boolean;
  own?: SessionIndexItem;
  tasks?: readonly SessionIndexItem[];
}) {
  const chromium = useChromium();
  // Nothing to open pages with yet: the download stands where the page would.
  // Diff and Files need no Chromium, so the cards stay above it.
  if (chromium && chromium.state !== "ready") {
    return <ChromiumState status={chromium} cards={<TurnCards sessionId={sessionId} own={own} />} />;
  }
  // Keyed, so one session's servers and its share in flight are never drawn
  // under another: the list is read on a timer and a failed read keeps the old.
  return <Servers key={sessionId} sessionId={sessionId} active={active} tasks={tasks} own={own} />;
}

/// Chromium is fetched after install (see chromium.rs), and this is where the
/// reader watches it land. Failed and removed both offer the download; the
/// bar is only drawn while bytes are moving.
function ChromiumState({ status, cards }: { status: ChromiumStatus; cards?: React.ReactNode }) {
  const percent = chromiumPercent(status);
  return (
    <div className="flex h-full items-center justify-center p-8 text-ui">
      <div className="flex w-full max-w-sm flex-col gap-3">
        {cards}
        <p className="text-muted-foreground">{describeChromium(status)}</p>
        {status.state === "downloading" && (
          <div className="h-1 overflow-hidden rounded-full bg-foreground/20">
            <div
              className="h-full bg-primary transition-[width] duration-300"
              style={{ width: `${percent}%` }}
            />
          </div>
        )}
        {!chromiumBusy(status) && (
          <div>
            <Button variant="outline" size="sm" onClick={() => void downloadChromium()}>
              {status.state === "failed" ? "Retry" : "Download Chromium"}
            </Button>
          </div>
        )}
      </div>
    </div>
  );
}

/// The tab row's own marks, so a card and the tab it turns into match.
const TURN_CARDS: { kind: TurnKind; label: string; icon: React.ReactNode }[] = [
  { kind: "changes", label: "Diff", icon: <DocumentPlusIcon className="size-4 shrink-0 text-muted-foreground" /> },
  { kind: "files", label: "Files", icon: <Folder className="size-3.5 shrink-0 fill-current text-muted-foreground" /> },
  { kind: "terminal", label: "Terminal", icon: <SquareTerminal className="size-4 shrink-0 text-muted-foreground" /> },
];

const CARD =
  "flex flex-col items-start gap-1.5 rounded-lg border border-border px-3 py-2.5 text-left transition-colors hover:bg-foreground/5";

/// Diff, Files and Terminal, for a new tab that wanted a view rather than a page.
/// Clicking one turns this tab into it, in the same slot of the row. The
/// Terminal card's body opens the row's own terminal; its chevron lists every
/// place +'s Terminal submenu does.
function TurnCards({ sessionId, own }: { sessionId: string; own?: SessionIndexItem }) {
  const { kinds, places, turn } = useTurnNewTab(sessionId);
  const cards = TURN_CARDS.filter((c) => kinds.includes(c.kind));
  if (cards.length === 0) return null;
  return (
    <section className={cn("grid gap-2", cards.length === 2 && "grid-cols-2", cards.length > 2 && "grid-cols-3")}>
      {cards.map((c) =>
        c.kind === "terminal" && places.length > 1 ? (
          <TerminalCard key={c.kind} card={c} places={places} own={own} turn={turn} />
        ) : (
          <button key={c.kind} type="button" onClick={() => turn(c.kind)} className={CARD}>
            {/* The two marks differ in size; one box keeps the labels level. */}
            <span className="flex size-4 items-center justify-center">{c.icon}</span>
            {c.label}
          </button>
        ),
      )}
    </section>
  );
}

/// The Terminal card where a terminal can open in more than one place. The
/// whole card is the menu's trigger, so the menu hangs off the card, but only
/// the chevron (or ↓) opens it; a click or Enter anywhere else opens the
/// row's own terminal, as the card alone did.
function TerminalCard({
  card,
  places,
  own,
  turn,
}: {
  card: (typeof TURN_CARDS)[number];
  places: TerminalPlace[];
  own?: SessionIndexItem;
  turn: (kind: TurnKind, place?: TerminalPlace) => void;
}) {
  const [open, setOpen] = useState(false);
  const picked = useRef(false);
  const machineLabel = useMachineLabel();
  const bots = useBots();
  const bot = own ? botAt(bots, own.cwd) : undefined;
  const onChevron = (e: React.SyntheticEvent) => (e.target as Element).closest("[data-where]") !== null;
  return (
    <DropdownMenu open={open} onOpenChange={setOpen} modal={false}>
      <DropdownMenuTrigger asChild>
        <div
          role="button"
          tabIndex={0}
          onPointerDown={(e) => {
            if (!onChevron(e)) e.preventDefault();
          }}
          onKeyDown={(e) => {
            if (e.key !== "Enter" && e.key !== " ") return;
            if (onChevron(e)) return;
            e.preventDefault();
            turn("terminal");
          }}
          onClick={(e) => {
            if (!onChevron(e)) turn("terminal");
          }}
          className={cn(CARD, "relative cursor-default")}
        >
          <span className="flex size-4 items-center justify-center">{card.icon}</span>
          {card.label}
          <Button
            data-where=""
            variant="ghost"
            size="icon-xs"
            tabIndex={-1}
            aria-label="Where"
            className="absolute top-2 right-2 bg-foreground/10 text-muted-foreground"
          >
            <ChevronDown />
          </Button>
        </div>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        className="w-auto min-w-40"
        // The new terminal takes focus; handed back to a card already gone it
        // would land on the page instead.
        // The card outlives the blank it stood on, so the flag is spent here.
        onCloseAutoFocus={(e) => {
          if (picked.current) e.preventDefault();
          picked.current = false;
        }}
      >
        {places.map((place) => (
          <DropdownMenuItem
            key={place.kind === "task" ? `task:${place.sessionId}` : `${place.kind}:${place.server}`}
            onSelect={() => {
              picked.current = true;
              turn("terminal", place);
            }}
          >
            {place.kind === "own" && bot ? (
              <BotAvatar seed={bot.id} avatar={bot.avatar} className="block size-4 shrink-0" />
            ) : place.kind === "own" && own ? (
              <SessionAvatar sessionId={own.sessionId} />
            ) : place.kind === "task" ? (
              <BotAvatar
                seed={place.sessionId}
                avatar={seededAvatar(place.sessionId)}
                state={place.working ? "working" : undefined}
                className="block size-4 shrink-0"
              />
            ) : (
              <span className="flex size-4 shrink-0 items-center justify-center">
                <Server className="size-3.5 text-muted-foreground" />
              </span>
            )}
            <span className="max-w-32 truncate">
              {place.kind === "own"
                ? (bot?.name ?? own?.title ?? machineLabel(place.server))
                : place.kind === "task"
                  ? place.title
                  : machineLabel(place.server)}
            </span>
            {place.kind === "task" && place.server !== LOCAL && (
              <span className="ml-auto shrink-0 pl-4 text-muted-foreground">{machineLabel(place.server)}</span>
            )}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/// A bot's browser reads at most this many tasks, newest first: each read is a
/// `ps` and two `lsof`s on the task's machine, every five seconds.
const TASK_READS = 12;

/// Whose servers a list holds: the browser's own session, or one of a bot's
/// tasks, whose servers open here though they run in its tree.
type Owner = { sessionId: string; task?: SessionIndexItem };

/// The browser's own session first, then a bot's newest tasks.
function ownersOf(sessionId: string, tasks: readonly SessionIndexItem[] = []): Owner[] {
  return [{ sessionId }, ...tasks.slice(0, TASK_READS).map((task) => ({ sessionId: task.sessionId, task }))];
}

/// Each owner's servers, read every five seconds while `active` and the
/// window frontmost: each read is a `ps` and two `lsof`s, and both mounts of
/// this pane stay mounted while hidden. The second value reads again at once,
/// so a row moves after a share or a stop without waiting a poll.
function useServerLists(owners: Owner[], active: boolean): [ReadonlyMap<string, LocalServer[]>, () => void] {
  const ownerKey = owners.map((o) => o.sessionId).join(" ");
  const [servers, setServers] = useState<ReadonlyMap<string, LocalServer[]>>(new Map());
  const focused = useWindowFocused();
  const polling = active && focused;
  const [reread, setReread] = useState(0);

  useEffect(() => {
    if (!polling) return;
    let live = true;
    const ids = ownerKey.split(" ");
    // Each owner lands on its own reply, so one task's machine going quiet
    // holds back no other list, and is not asked again until it answers. A
    // failed read keeps that owner's last list, as one list always did.
    const asking = new Set<string>();
    const read = () => {
      for (const id of ids) {
        if (asking.has(id)) continue;
        asking.add(id);
        void listLocalServers(id)
          .then(
            (list) => live && setServers((prev) => new Map(prev).set(id, list)),
            () => undefined,
          )
          .finally(() => asking.delete(id));
      }
    };
    read();
    const timer = setInterval(read, 5000);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [ownerKey, polling, reread]);

  return [servers, () => setReread((n) => n + 1)];
}

function Servers({
  sessionId,
  active,
  tasks,
  own,
}: {
  sessionId: string;
  active: boolean;
  own?: SessionIndexItem;
  tasks?: readonly SessionIndexItem[];
}) {
  const owners = ownersOf(sessionId, tasks);
  const [servers, reread] = useServerLists(owners, active);
  const recent = useHistory(sessionId, active).slice(0, RECENT);

  // One column, one left edge: the heading, the rows and the hint all start
  // at the same x, and the column as a whole sits in the middle.
  return (
    // `m-auto` rather than centring the row, so a bot with many tasks
    // scrolls from its first heading instead of clipping it.
    <div className="flex h-full overflow-y-auto p-8 text-ui">
      <div className="m-auto flex w-full max-w-sm flex-col gap-4">
        <TurnCards sessionId={sessionId} own={own} />
        <ServerGroups sessionId={sessionId} owners={owners} servers={servers} reread={reread} />
        {recent.length > 0 && (
          <section className="flex flex-col gap-0.5">
            <h3 className="px-2 pb-1 text-muted-foreground">Recently visited</h3>
            {recent.map((visit) => (
              <button
                key={visit.url}
                type="button"
                onClick={() =>
                  void openInBrowser(sessionId, visit.url, true)
                    .then(() => trackBrowserOpen(visit.url))
                    .catch(() => undefined)
                }
                className="flex min-h-7 min-w-0 items-center gap-2 rounded-md px-2 text-left hover:bg-foreground/5"
              >
                <Favicon tab={visit} />
                <span className="min-w-0 truncate">{visit.title || hostOf(visit.url)}</span>
                <span className="ml-auto min-w-0 max-w-1/2 shrink-0 truncate font-mono text-muted-foreground">
                  {bareUrl(visit.url)}
                </span>
              </button>
            ))}
          </section>
        )}
        <p className="px-2 text-muted-foreground">
          Search or enter a URL above, or open a link from the chat.
        </p>
      </div>
    </div>
  );
}

/// The running servers, a section per owner with any: the new tab's list, and
/// the one under a stopped server's page.
function ServerGroups({
  sessionId,
  owners,
  servers,
  reread,
}: {
  sessionId: string;
  owners: Owner[];
  servers: ReadonlyMap<string, LocalServer[]>;
  reread: () => void;
}) {
  // `owner:port`, since two tasks can each serve the same port in their own tree.
  const [sharing, setSharing] = useState<string | null>(null);
  // A new link waits on its own certificate, a wait of its own.
  const [fetching, setFetching] = useState(false);
  const [copied, copy] = useCopied();

  // The relay takes a moment to attach a link, so the row says so.
  const share = (owner: string, port: number) => {
    setSharing(`${owner}:${port}`);
    void shareReady(owner, port).then((ready) => setFetching(!ready));
    void shareServer(owner, port, sessionId)
      .catch(() => undefined)
      .finally(() => {
        setSharing(null);
        setFetching(false);
        reread();
      });
  };
  const unshare = (owner: string, port: number) =>
    void stopShare(owner, port)
      .catch(() => undefined)
      .finally(reread);

  useServers();
  // Forwarded off the owner's machine, opened in this browser: a bot task's
  // server lands in the bot's row, as its links do.
  const open = (owner: string, port: number) =>
    void openServer(owner, port, sessionId)
      .then(() => trackBrowserOpen("http://localhost"))
      .catch(() => undefined);

  return owners
    .filter((o) => (servers.get(o.sessionId)?.length ?? 0) > 0)
    .map((o) => (
      <section key={o.sessionId} className="flex flex-col gap-1.5">
        <ServersHeading owner={o} />
        {servers.get(o.sessionId)!.map((s) => {
          const key = `${o.sessionId}:${s.port}`;
          return (
            // A bordered card per server, so a link under it reads as part
            // of the same thing rather than as a second row.
            <div key={s.port} className="flex flex-col rounded-lg border border-border">
              <div className="flex min-h-9 items-center gap-1 p-1">
                <button
                  type="button"
                  onClick={() => open(o.sessionId, s.port)}
                  className="flex min-w-0 flex-1 items-center gap-2 px-1.5 py-1 text-left hover:underline"
                >
                  <span className="font-mono">localhost:{s.port}</span>
                  <span className="truncate text-muted-foreground">{s.process}</span>
                  {/* A task's heading already says whose it is. */}
                  {s.mine && !o.task && <span className="ml-auto shrink-0 text-muted-foreground">this session</span>}
                </button>
                {!s.share && (
                  // An icon that slides its name out on hover, and keeps it
                  // out while the link is being made. Max-width rather than
                  // width, which cannot animate to the label's own size.
                  <Button
                    variant="ghost"
                    size="sm"
                    aria-label="Get shareable link"
                    onClick={() => share(o.sessionId, s.port)}
                    disabled={sharing !== null}
                    className={cn("group/share h-7 shrink-0 gap-0 px-[7px] text-ui text-muted-foreground", TOOL_BTN)}
                  >
                    {sharing === key ? <Spinner className="size-3.5" /> : <Share2 className="size-3.5" />}
                    <span className={cn("max-w-0 overflow-hidden whitespace-nowrap opacity-0 transition-[max-width,opacity] duration-200 ease-out group-hover/share:max-w-40 group-hover/share:opacity-100 motion-reduce:transition-none", sharing === key && "max-w-40 opacity-100")}>
                      <span className="block pr-0.5 pl-1.5">
                        {sharing !== key ? "Get shareable link" : fetching ? "Getting a certificate…" : "Creating link…"}
                      </span>
                    </span>
                  </Button>
                )}
              </div>
              {s.share && (
                <SharedLink
                  url={s.share}
                  copied={copied === s.share}
                  onOpen={(external) =>
                    void (external
                      ? openUrl(s.share!)
                      : openInBrowser(sessionId, s.share!, true).then(() => trackBrowserOpen(s.share!))
                    ).catch(() => undefined)
                  }
                  onCopy={() => void copy(s.share!)}
                  onStop={() => unshare(o.sessionId, s.port)}
                />
              )}
            </div>
          );
        })}
      </section>
    ));
}

/// How long ago a server stopped, in the page's own sentence.
function stoppedAgo(since: number): string {
  const mins = Math.floor((Date.now() - since) / 60_000);
  if (mins < 1) return "stopped just now";
  if (mins < 60) return `stopped ${mins} min ago`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `stopped ${hours} hr ago`;
  const days = Math.floor(hours / 24);
  return `stopped ${days} day${days === 1 ? "" : "s"} ago`;
}

/// The page a stopped dev server leaves, in place of Chromium's: whose it was,
/// where it ran and since when, a way to ask for it back, and what still runs.
function StoppedPage({
  sessionId,
  active,
  tasks,
  own,
  stopped,
  tab,
}: {
  sessionId: string;
  active: boolean;
  tasks?: readonly SessionIndexItem[];
  own?: SessionIndexItem;
  stopped: StoppedServer;
  tab?: number;
}) {
  const { port, sessionId: ownerId } = stopped;
  const owners = ownersOf(sessionId, tasks);
  // Read too, though it may run nothing else: its list is how a restart is seen.
  if (ownerId && !owners.some((o) => o.sessionId === ownerId)) owners.push({ sessionId: ownerId });
  const [servers, reread] = useServerLists(owners, active);
  useServers();
  const task = tasks?.find((t) => t.sessionId === ownerId);
  const asked = task ?? (ownerId === own?.sessionId ? own : undefined);
  const server = task ? serverOfPath(task.projectPath) : ownerId ? serverOfSession(ownerId) : LOCAL;
  const [asking, setAsking] = useState<"sending" | "sent" | null>(null);
  const [error, setError] = useState<string | null>(null);

  // Back on the read that first lists it, the page reloads by itself, once:
  // a server listening but still refusing would otherwise reload every poll.
  const back = ownerId !== null && (servers.get(ownerId)?.some((s) => s.port === port) ?? false);
  useEffect(() => {
    if (back) void navigate(sessionId, "reload", tab);
  }, [back, sessionId, tab]);

  const ask = () => {
    if (!asked) return;
    setAsking("sending");
    setError(null);
    sendToTask(asked, `The dev server on localhost:${port} has stopped: nothing answers there. Start it again.`).then(
      () => setAsking("sent"),
      (e: unknown) => {
        setAsking(null);
        setError(e instanceof Error ? e.message : String(e));
      },
    );
  };

  const running = owners.some((o) => (servers.get(o.sessionId)?.length ?? 0) > 0);
  return (
    <div className="flex h-full overflow-y-auto bg-card p-8 text-ui">
      <div className="m-auto flex w-full flex-col items-center gap-5">
        <div className="flex flex-col items-center gap-2 text-center">
          <Unplug className="size-6 text-muted-foreground" />
          <h2 className="text-base font-medium">Nothing is answering on localhost:{port}</h2>
          <div className="flex flex-wrap items-center justify-center gap-x-3 gap-y-1 text-muted-foreground">
            {task && (
              <span className="flex min-w-0 items-center gap-1.5 text-foreground">
                <BotAvatar
                  seed={task.sessionId}
                  avatar={seededAvatar(task.sessionId)}
                  className="block size-3.5 shrink-0"
                />
                <span className="truncate">{task.title}</span>
              </span>
            )}
            <span className="flex items-center gap-1">
              <Server className="size-3.5" />
              {serverName(server)}
            </span>
            <span className="flex items-center gap-1">
              <Clock className="size-3.5" />
              {stoppedAgo(stopped.since)}
            </span>
          </div>
          <div className="flex gap-2 pt-1">
            {asked && (
              <Button size="sm" onClick={ask} disabled={asking !== null}>
                {asking === "sending" && <Spinner className="size-3.5" />}
                {asking === "sent" ? "Asked" : task ? "Ask the task to restart it" : "Ask the agent to restart it"}
              </Button>
            )}
            <Button
              size="sm"
              variant="outline"
              className={TOOL_BTN}
              disabled={stopped.retrying}
              onClick={() => {
                reread();
                void navigate(sessionId, "reload", tab);
              }}
            >
              {stopped.retrying && <Spinner className="size-3.5" />}
              Retry
            </Button>
          </div>
          {error && <p className="text-destructive">{error}</p>}
        </div>
        {running && (
          // 44px on the column's 20px gap: the list sits apart from the
          // buttons, a page of its own below the answer.
          <div className="mt-11 flex w-full max-w-sm flex-col gap-4">
            <ServerGroups sessionId={sessionId} owners={owners} servers={servers} reread={reread} />
          </div>
        )}
      </div>
    </div>
  );
}

/// A list's heading: where the browser's own session runs, or the task's face,
/// title and machine.
function ServersHeading({ owner }: { owner: Owner }) {
  const { task } = owner;
  const server = task ? serverOfPath(task.projectPath) : serverOfSession(owner.sessionId);
  const machine = server === LOCAL ? null : serverName(server);
  if (!task) {
    return <h3 className="px-2 pb-1 text-muted-foreground">{machine ? `Running on ${machine}` : "Running locally"}</h3>;
  }
  return (
    <h3 className="flex min-w-0 items-center gap-1.5 px-2 pb-1 text-muted-foreground">
      <BotAvatar seed={task.sessionId} avatar={seededAvatar(task.sessionId)} className="block size-4 shrink-0" />
      <span className="truncate text-foreground">{task.title}</span>
      {machine && (
        <span className="ml-auto flex shrink-0 items-center gap-1 pl-2">
          <Server className="size-3" />
          {machine}
        </span>
      )}
    </h3>
  );
}

/// A dev server's public link, the lower half of its server's card. The
/// address opens in this session's browser, ⌘-click in the system one — what
/// the modifier means on every other link in the app.
function SharedLink({
  url,
  copied,
  onOpen,
  onCopy,
  onStop,
}: {
  url: string;
  copied: boolean;
  onOpen: (external: boolean) => void;
  onCopy: () => void;
  onStop: () => void;
}) {
  return (
    <div className="flex items-center gap-1.5 border-t border-border p-1 pl-2.5">
      <Globe className="size-3.5 shrink-0 text-muted-foreground" />
      <button
        type="button"
        onClick={(e) => onOpen(e.metaKey)}
        title={url}
        className="min-w-0 flex-1 truncate text-left font-mono hover:underline"
      >
        {hostOf(url)}
      </button>
      <Tooltip>
        <TooltipTrigger asChild>
          <Button variant="ghost" size="icon-xs" aria-label="Copy link" onClick={onCopy}>
            {copied ? <Check /> : <Copy />}
          </Button>
        </TooltipTrigger>
        <TooltipContent>{copied ? "Copied" : "Copy link"}</TooltipContent>
      </Tooltip>
      <Tooltip>
        <TooltipTrigger asChild>
          <Button variant="ghost" size="icon-xs" aria-label="Stop sharing" onClick={onStop}>
            <X />
          </Button>
        </TooltipTrigger>
        <TooltipContent>Stop sharing</TooltipContent>
      </Tooltip>
    </div>
  );
}
