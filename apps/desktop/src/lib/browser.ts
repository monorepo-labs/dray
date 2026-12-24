import { invoke, listen, LOCAL, serverOfSession, type ServerId } from "@/lib/transport";
import { IS_MAC } from "@/lib/platform";
import { useSyncExternalStore, type CSSProperties } from "react";

import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { channel } from "@/lib/channel";
import { forgetClosedPage, pushClosedTab } from "@/lib/tabOrder";
import type { BrowserVisit } from "@/lib/history";
import type { ChromiumStatus } from "@/types/events";
import { zoomLevel } from "@/lib/zoom";

/// The in-app browser's frontend half: tabs per session as the backend
/// reports them, and the one rule about who presents the native view.
///
/// Chromium draws straight into the window above the webview, so React
/// cannot compose it. Two panes can show a session's browser — the Browser
/// tab and the right panel's Live slot — and each *claims* the view with its
/// rect; the highest-priority live claim wins and its rect goes to Rust. No
/// claim, or a modal open, hides the view.

export type BrowserTab = {
  id: number;
  url: string;
  title: string;
  favicon: string;
  loading: boolean;
  active: boolean;
  canGoBack: boolean;
  canGoForward: boolean;
  /// The main frame's last load failure, from Chromium's own words.
  error: string | null;
  /// The colour at the top of the page, `rgb(r, g, b)`. Absent from the
  /// headless server and until the first page finishes loading.
  background?: string | null;
};

const EMPTY: BrowserTab[] = [];
const tabsBySession = new Map<string, BrowserTab[]>();
const fetched = new Set<string>();
const { emit: notify, subscribe } = channel<void>();
/// What puts the reader back on a tab they closed, should its page ask and they
/// answer Cancel.
const returns = new Map<number, { sessionId: string; back?: () => void }>();
let started = false;

function start() {
  if (started) return;
  started = true;
  void listen<{ sessionId: string; tabs: BrowserTab[] }>("browser_tabs", (e) => {
    const { sessionId, tabs } = e.payload;
    // A tab arriving is what the new tab on screen was waiting for, whoever
    // opened it — the URL bar, a link in the chat, a popup. It becomes that
    // page; the other blank tabs stay where they are.
    if (tabs.length > (tabsBySession.get(sessionId)?.length ?? 0)) {
      // The blank that asked for it, where one did: the reader may have moved
      // to another blank while Chromium was making the page.
      const b = blanks.get(sessionId);
      const from = submitted.get(sessionId) ?? b?.active ?? null;
      submitted.delete(sessionId);
      if (b && from !== null && b.ids.includes(from)) {
        drafts.delete(`${sessionId}:blank:${from}`);
        blanks.set(sessionId, {
          ids: b.ids.filter((id) => id !== from),
          active: b.active === from ? null : b.active,
        });
      }
      openErrors.delete(sessionId);
      opening.delete(sessionId);
    }
    tabsBySession.set(sessionId, tabs);
    noteFailures(tabs);
    fetched.add(sessionId);
    for (const [id, r] of returns) if (r.sessionId === sessionId && !tabs.some((t) => t.id === id)) returns.delete(id);
    // The reader moving on or off a tab under a shot moves the cover with them.
    // Here rather than at the click: the Rust side has switched by now, so
    // the still is taken of the tab that is really on screen.
    if ([...shooting.values()].some((s) => s.sessionId === sessionId)) present();
    notify();
  });
  void listen<{ sessionId: string; tab: number }>("browser_kept", (e) => tabKept(e.payload.tab));
  void listen<{ sessionId: string; element: PickedElement | null }>("browser_pick", (e) => {
    picking.delete(e.payload.sessionId);
    notify();
    pickHandler?.(e.payload.sessionId, e.payload.element);
  });
  // A ⌘-chord pressed inside the page. Chromium's view has focus, so the
  // document never saw the key; re-raise it as a synthetic event, which is
  // all `useHotkey` needs. Shifted letters arrive upper-cased, as a real
  // event carries them. Off a Mac the accelerator is Ctrl, raised as Ctrl:
  // the digit chords take exactly one of the two, never Meta there. `accel`
  // is off for Linux's Alt+digit, which is a chord without one.
  void listen<{ key: string; code: string; shift: boolean; alt: boolean; ctrl: boolean; accel?: boolean }>("cef_key", (e) => {
    const { key, code, shift, alt, ctrl, accel = true } = e.payload;
    document.dispatchEvent(
      new KeyboardEvent("keydown", {
        key: shift && key.length === 1 ? key.toUpperCase() : key,
        code,
        metaKey: IS_MAC,
        shiftKey: shift,
        altKey: alt,
        ctrlKey: IS_MAC ? ctrl : accel || ctrl,
        bubbles: true,
        cancelable: true,
      }),
    );
  });
  // `dray browser screenshot` opening and closing its shutter. The view
  // hides for the shot and the page's own still stands in its place, so the
  // reflow the capture needs happens where nobody is looking. Nothing is
  // drawn on top of that still: it is the page pixel for pixel, so the
  // whole shot is invisible, which is the point.
  void listen<{ sessionId: string; shooting: boolean; shot: number; tab?: number | null }>("browser_shooting", (e) => {
    const { sessionId, shooting: on, tab = null } = e.payload;
    if (on) shooting.set(e.payload.shot, { sessionId, tab });
    else shooting.delete(e.payload.shot);
    shot = e.payload.shot;
    const winner = presenter();
    // Nothing of this session's page is on screen, so there is no reflow to
    // hide and nothing to wait for. Answered before `present`, which in
    // that case does no work and would leave the shot waiting on a hide
    // that is never going to happen.
    // Nor where the shot is of a tab the reader is not on. A split pane on
    // the shot tab answers once its own still is up, in `presentPins`.
    const pinned = [...pins.values()].some((p) => shotCovers(p.sessionId, p.tab));
    if (on && !pinned && (!shown || winner?.sessionId !== sessionId || !hiding())) shutterReady(shot);
    present();
    notify();
  });
  void listen<{ run: number; tab: number | null; verb: string | null }>("browser_driven", (e) => {
    const { run, tab, verb } = e.payload;
    // Worded after the newest verb still running, so one ending under
    // another hands the tooltip back to the one still going.
    const mark = (id: number, runs: Map<number, string>) => {
      clearTimeout(driven.get(id)?.timer);
      driven.set(id, {
        runs,
        doing: [...runs.values()].at(-1) ?? "Agent is using this tab",
        // A running verb is held until its closing send; the cap is only for
        // one that never arrives, which would otherwise leave the orb forever.
        timer: setTimeout(
          () => {
            driven.delete(id);
            notify();
          },
          runs.size ? RUNNING_CAP : DRIVEN_HOLD,
        ),
      });
    };
    if (verb && tab !== null) {
      mark(tab, new Map(driven.get(tab)?.runs).set(run, `Agent is ${DOING[verb] ?? "using this tab"}`));
    } else {
      // Ends this run's marks wherever they are — a tab it opened that the
      // reader then left included — and nothing another run still holds.
      for (const [id, m] of driven) if (m.runs.delete(run)) mark(id, m.runs);
      if (tab !== null && !driven.get(tab)?.runs.size) mark(tab, new Map());
    }
    notify();
  });
  void listen<{ sessionId: string; tab: number | null }>("browser_recording", (e) => {
    const { sessionId, tab } = e.payload;
    if (tab !== null) {
      recording.set(sessionId, tab);
      if (!recordingSince.has(sessionId)) recordingSince.set(sessionId, Date.now());
    } else {
      recording.delete(sessionId);
      recordingSince.delete(sessionId);
    }
    notify();
  });
  // Whether Chromium is on disk yet. The first read fails in a build without
  // the browser, which leaves `null` and both surfaces silent. The listener
  // is *awaited* before the snapshot is asked for, and the snapshot dropped
  // if an event landed meanwhile: a download finishing inside the round trip
  // is otherwise put back to "downloading" by the older answer, with nothing
  // later to correct it.
  void (async () => {
    let events = 0;
    await listen<ChromiumStatus>("chromium_status", (e) => {
      events++;
      setChromium(e.payload);
    });
    const seen = events;
    const status = await invoke<ChromiumStatus>("chromium_status").catch(() => null);
    if (status && events === seen) setChromium(status);
  })();
  // Radix puts `pointer-events: none` on body while a modal is open — a
  // menu as much as a dialog — and the native view would sit over one that
  // lands on it. `childList` is a submenu portalling in later. The judging
  // is deferred two frames, since the popper is placed a moment after the
  // style lands and an unplaced menu measures off-screen.
  new MutationObserver(() => {
    const blocked = document.body.style.pointerEvents === "none";
    if (blocked !== modalOpen) {
      modalOpen = blocked;
      occluded = null;
      present();
    }
    judgeSoon();
  }).observe(document.body, { attributes: true, attributeFilter: ["style"], childList: true });
}

/// Two frames on, so a popper just portalled in has been placed. Called
/// from every change that could put the view under something: the body
/// mutation, and a claim landing or moving while a modal is already up.
function judgeSoon() {
  if (modalOpen && !occluded) requestAnimationFrame(() => requestAnimationFrame(judgeOcclusion));
}

/// What a modal puts on screen: menus in their popper wrapper, dialogs by
/// their full-window overlay. Anything else open is taken to cover the view.
const OPEN_SURFACES = '[data-radix-popper-content-wrapper], [data-slot$="-overlay"]';

/// Hides the view only where something open lands on it, so a menu opened
/// elsewhere leaves the page live and untouched — the swap to a picture is
/// visible on its own. Escalates only: a submenu closing does not bring the
/// view back under the menu that stays.
function judgeOcclusion() {
  if (!modalOpen || occluded) return;
  // Every view on screen, split panes' too: one hides them all, each behind
  // its own still, which is the page pixel for pixel.
  const views = [presenter()?.rect, ...[...pins.values()].map((p) => p.rect)].filter(
    (r): r is DOMRectReadOnly => !!r,
  );
  if (views.length === 0) return;
  const open = [...document.querySelectorAll(OPEN_SURFACES)];
  occluded =
    open.length === 0 ||
    open.some((el) => {
      const r = el.getBoundingClientRect();
      return views.some(
        (view) => r.left < view.right && r.right > view.left && r.top < view.bottom && r.bottom > view.top,
      );
    });
  present();
}

function fetchTabs(sessionId: string) {
  if (fetched.has(sessionId)) return;
  fetched.add(sessionId);
  void invoke<BrowserTab[]>("browser_tabs", { sessionId })
    .then((tabs) => {
      tabsBySession.set(sessionId, tabs);
      noteFailures(tabs);
      notify();
    })
    .catch(() => fetched.delete(sessionId));
}

/// `null` until the session's first read answers, so a caller acting on a
/// tab *appearing* can tell one from the list just being learned.
export function useBrowserTabs(sessionId: string | null): BrowserTab[] | null {
  start();
  if (sessionId) fetchTabs(sessionId);
  return useSyncExternalStore(subscribe, () =>
    sessionId ? (tabsBySession.get(sessionId) ?? null) : EMPTY,
  );
}

/// Why the last open in a session failed, or `null`. Held here rather than
/// in the pane, so every route that opens — the URL bar, a local server
/// row, a link in the chat — reports through one place, and the next open
/// or a dismissed new tab clears it.
const openErrors = new Map<string, string>();

export function useOpenError(sessionId: string): string | null {
  return useSyncExternalStore(subscribe, () => openErrors.get(sessionId) ?? null);
}

/// For a caller that answers a failed open some other way — the link
/// opener falls back to the system browser — so the pane does not later
/// report a failure that was already handled.
export function clearOpenError(sessionId: string) {
  openErrors.delete(sessionId);
  notify();
}

/// `fromBlank` is the blank tab the URL was typed into, which the page
/// replaces when it arrives.
export function openInBrowser(
  sessionId: string,
  url: string,
  newTab = false,
  fromBlank?: number | null,
  /// A split pane's own tab, loaded in place of the active one.
  tab?: number,
) {
  openErrors.delete(sessionId);
  if (tab !== undefined) {
    notify();
    return invoke("browser_open", { sessionId, url, newTab: false, tab }).catch((e: unknown) => {
      openErrors.set(sessionId, String(e));
      notify();
      throw e;
    });
  }
  if (fromBlank != null) submitted.set(sessionId, fromBlank);
  // A page loading into a tab already there draws its address from Rust at
  // once; one that has to be made first has no tab to draw it on yet.
  // Owned by the blank the page will replace, the same pick the tab's arrival makes.
  if (newTab || !tabsBySession.get(sessionId)?.some((t) => t.active)) {
    opening.set(sessionId, { url, blank: fromBlank ?? blanks.get(sessionId)?.active ?? null });
  }
  notify();
  return invoke("browser_open", { sessionId, url, newTab }).catch((e: unknown) => {
    if (submitted.get(sessionId) === fromBlank) submitted.delete(sessionId);
    if (opening.get(sessionId)?.url === url) opening.delete(sessionId);
    openErrors.set(sessionId, String(e));
    notify();
    throw e;
  });
}

/// Marks the tab active here at once, ahead of the event saying so, or a
/// second ⌘⇧→ pressed before it lands steps from the tab it just left.
export function activateTab(sessionId: string, id: number) {
  const held = tabsBySession.get(sessionId);
  if (held?.some((t) => t.id === id)) {
    tabsBySession.set(sessionId, held.map((t) => ({ ...t, active: t.id === id })));
    notify();
  }
  return invoke("browser_activate", { sessionId, id });
}

/// Moves a tab to place `to` in its session's strip.
///
/// The reply's *order* is applied before this resolves, since the strip drops
/// its drawn order then and the `browser_tabs` event saying the same thing can
/// land after the reply. Order alone, over the tabs already held: which tabs
/// exist is the events' to say, since the reply may be older or newer than the
/// last one to land. A held tab the reply lacks goes last until one does.
export function moveTab(sessionId: string, id: number, to: number) {
  return invoke<BrowserTab[]>("browser_move", { sessionId, id, to }).then((reply) => {
    const place = new Map(reply.map((t, i) => [t.id, i]));
    const held = tabsBySession.get(sessionId) ?? [];
    const rank = (t: BrowserTab) => place.get(t.id) ?? reply.length;
    tabsBySession.set(sessionId, [...held].sort((a, b) => rank(a) - rank(b)));
    notify();
  });
}

/// A tab's page asked, and the reader answered Cancel.
export function tabKept(id: number) {
  forgetClosedPage(id);
  returns.get(id)?.back?.();
  returns.delete(id);
}

/// Closes a tab. Its page may ask first, and Cancel keeps it: `back` then
/// lights it again, for a caller that moved to the tab beside it.
export function closeTab(sessionId: string, id: number, back?: () => void) {
  const page = tabsBySession.get(sessionId)?.find((t) => t.id === id);
  // Pressed again while its page asks: one entry to reopen, and still the way back.
  forgetClosedPage(id);
  pushClosedTab(sessionId, {
    key: `page:${id}`,
    page: page?.url ? { url: page.url, title: page.title, favicon: page.favicon } : undefined,
  });
  returns.set(id, { sessionId, back: back ?? returns.get(id)?.back });
  return invoke("browser_close", { sessionId, id });
}

/// `tab` is a split pane's own; without it the active tab is meant.
export function navigate(
  sessionId: string,
  action: "back" | "forward" | "reload" | "stop" | "hard_reload",
  tab?: number,
) {
  return invoke("browser_nav", { sessionId, action, tab });
}

export function openDevTools(sessionId: string, tab?: number) {
  return invoke("browser_devtools", { sessionId, tab });
}

// --- Picking an element ------------------------------------------------------

type PickedElement = {
  url: string;
  title: string;
  selector: string;
  tag: string;
  text: string;
  attrs: Record<string, string>;
  rect: { x: number; y: number; width: number; height: number };
  styles: { color: string; background: string; font: string };
};

const picking = new Set<string>();
let pickHandler: ((sessionId: string, element: PickedElement | null) => void) | null = null;

/// `App` installs the one handler, since what a pick *does* — land in the
/// composer — needs the composer.
export function setPickHandler(fn: typeof pickHandler) {
  pickHandler = fn;
}

/// The tab `dray browser record` is recording in each session, as
/// `browser_recording` says. That tab alone is covered and kept from being
/// closed; the reader goes on using the rest.
const recording = new Map<string, number>();

/// When this app first heard of each session's recording. The notice counts
/// from here, not its own mount: the reader can switch off the recorded tab
/// and back, which remounts it.
const recordingSince = new Map<string, number>();

export function useRecordedTab(sessionId: string): number | null {
  return useSyncExternalStore(subscribe, () => recording.get(sessionId) ?? null);
}

export function recordingStart(sessionId: string): number | undefined {
  return recordingSince.get(sessionId);
}

/// Tabs a `dray browser` verb touched within `DRIVEN_HOLD`, keyed by tab id,
/// which is unique across sessions. Held past the verb because the agent
/// thinks between verbs, and a mark that blinks off meanwhile tells the
/// reader the tab is theirs again a moment before the next click lands.
/// `runs` are the verbs still running on the tab — `run` id to its sentence.
const driven = new Map<
  number,
  { runs: Map<number, string>; timer: ReturnType<typeof setTimeout>; doing: string }
>();
const DRIVEN_HOLD = 8000;
/// Past the longest a verb runs: `wait` sleeps 30s at most, a navigation 20s.
const RUNNING_CAP = 60_000;

/// What the agent is doing, by `dray browser` verb. A verb missing here, and
/// the gap between verbs, read as "using this tab".
const DOING: Record<string, string> = {
  open: "opening a page",
  back: "going back",
  forward: "going forward",
  reload: "reloading the page",
  close: "closing the tab",
  tabs: "listing tabs",
  tab_new: "opening a tab",
  tab_switch: "switching tabs",
  tab_close: "closing a tab",
  snapshot: "reading the page",
  click: "clicking",
  dbl_click: "double-clicking",
  focus: "focusing a field",
  hover: "hovering",
  type: "typing",
  fill: "filling a field",
  press: "pressing a key",
  check: "ticking a box",
  uncheck: "unticking a box",
  select: "picking an option",
  scroll: "scrolling",
  scroll_into_view: "scrolling",
  get: "reading the page",
  is: "reading the page",
  wait: "waiting on the page",
  screenshot: "taking a screenshot",
  eval: "running a script",
  console: "reading the console",
  errors: "reading the page's errors",
  set_viewport: "resizing the page",
  set_device: "resizing the page",
  zoom: "zooming",
  record_start: "recording",
  record_stop: "saving a recording",
};

/// The sentence for a tab the agent is driving, or null where it is not.
export function useDriven(tab: number | undefined): string | null {
  return useSyncExternalStore(subscribe, () => (tab === undefined ? null : (driven.get(tab)?.doing ?? null)));
}

/// Read at a keypress, where a hook's copy would be the last render's.
export function recordedTab(sessionId: string): number | null {
  return recording.get(sessionId) ?? null;
}

export function usePicking(sessionId: string): boolean {
  return useSyncExternalStore(subscribe, () => picking.has(sessionId));
}

export function pickElement(sessionId: string, on: boolean) {
  if (on) picking.add(sessionId);
  else picking.delete(sessionId);
  notify();
  return invoke("browser_pick", { sessionId, start: on });
}

/// The block a pick appends to the draft: enough for the agent to find the
/// element in the source without a screenshot.
export function describePick(el: PickedElement): string {
  const attrs = Object.entries(el.attrs)
    .filter(([k]) => k !== "class" || el.attrs.class.length < 80)
    .map(([k, v]) => `${k}="${v}"`)
    .join(" ");
  const text = el.text ? ` "${el.text}"` : "";
  return [
    `Browser element: \`${el.selector}\` on ${el.url}`,
    `<${el.tag}${attrs ? " " + attrs : ""}>${text} · ${el.rect.width}×${el.rect.height} at (${el.rect.x}, ${el.rect.y}) · ${el.styles.font} · ${el.styles.color} on ${el.styles.background}`,
  ].join("\n");
}

// --- The pending new tab -----------------------------------------------------

/// A new tab is nothing until it has a URL: no Chromium browser is made for
/// it, so the pane can draw its own empty state where the page would be
/// (the page is a native view the DOM cannot draw over). As many per session
/// as the reader opens, kept until closed, as a browser keeps them; the one on
/// screen turns into a real tab the moment one arrives.
export type BlankTabs = { ids: number[]; active: number | null };
const NO_BLANKS: BlankTabs = { ids: [], active: null };
const blanks = new Map<string, BlankTabs>();
let nextBlank = 1;
/// The blank whose URL is on its way to being a page, per session.
const submitted = new Map<string, number>();
/// The address of a tab Chromium is still making, per session, so the URL bar
/// shows it from the click rather than from the tab's arrival.
const opening = new Map<string, { url: string; blank: number | null }>();

/// Only on the blank that asked for it, so another blank stays empty.
export function useOpeningUrl(sessionId: string): string | null {
  return useSyncExternalStore(subscribe, () => {
    const held = opening.get(sessionId);
    return held && held.blank === (blanks.get(sessionId)?.active ?? null) ? held.url : null;
  });
}

/// What is typed into each tab's URL field, keyed `<session>:blank:<id>` or
/// `<session>:page:<id>`. Here rather than in the pane, since the panel and the
/// full view each draw a field and the reader moves between them.
const drafts = new Map<string, string>();

export function useUrlDraft(key: string): string | null {
  return useSyncExternalStore(subscribe, () => drafts.get(key) ?? null);
}

export function setUrlDraft(key: string, value: string | null) {
  if (value === null) drafts.delete(key);
  else drafts.set(key, value);
  notify();
}

function putBlanks(sessionId: string, next: BlankTabs) {
  blanks.set(sessionId, next);
  notify();
}

export function useBlankTabs(sessionId: string): BlankTabs {
  return useSyncExternalStore(subscribe, () => blanks.get(sessionId) ?? NO_BLANKS);
}

/// Whether a blank tab is the one on screen.
export function usePendingTab(sessionId: string): boolean {
  return useSyncExternalStore(subscribe, () => (blanks.get(sessionId)?.active ?? null) !== null);
}

/// On opens another blank tab and shows it; off leaves the blank tabs where
/// they are, for a page to be shown instead.
export function setPendingTab(sessionId: string, on: boolean) {
  const b = blanks.get(sessionId) ?? NO_BLANKS;
  if (on) return putBlanks(sessionId, { ids: [...b.ids, nextBlank], active: nextBlank++ });
  openErrors.delete(sessionId);
  putBlanks(sessionId, { ...b, active: null });
}

/// Leaves the blank on screen for another view, closing one with nothing typed
/// in it and no page on its way.
export function leaveBlankTab(sessionId: string) {
  const id = blanks.get(sessionId)?.active ?? null;
  if (id === null) return;
  const loading = opening.get(sessionId)?.blank === id;
  if (loading || drafts.get(`${sessionId}:blank:${id}`)?.trim()) setPendingTab(sessionId, false);
  else closeBlankTab(sessionId, id, false);
}

/// Adds a blank tab without showing it — or, given a page, a reopened page held
/// unloaded until picked, as a browser restores a tab. Answers its id.
export function addBlankTab(sessionId: string, page?: ParkedPage): number {
  const b = blanks.get(sessionId) ?? NO_BLANKS;
  const id = nextBlank++;
  if (page) setParked(sessionId, id, page);
  putBlanks(sessionId, { ids: [...b.ids, id], active: b.active });
  return id;
}

/// Reopened pages not yet loaded, per session, keyed by the blank holding them.
export type ParkedPage = { url: string; title: string; favicon: string };
const NO_PARKED: Record<number, ParkedPage> = {};
const parked = new Map<string, Record<number, ParkedPage>>();

function setParked(sessionId: string, id: number, page: ParkedPage | null) {
  const { [id]: _, ...rest } = parked.get(sessionId) ?? NO_PARKED;
  parked.set(sessionId, page ? { ...rest, [id]: page } : rest);
}

/// Drops a deleted session's parked pages.
export function forgetParkedTabs(sessionId: string) {
  parked.delete(sessionId);
}

export function useParkedTabs(sessionId: string): Record<number, ParkedPage> {
  return useSyncExternalStore(subscribe, () => parked.get(sessionId) ?? NO_PARKED);
}

export function activateBlankTab(sessionId: string, id: number) {
  const b = blanks.get(sessionId) ?? NO_BLANKS;
  openErrors.delete(sessionId);
  putBlanks(sessionId, { ...b, active: id });
  // Picking a parked page is what loads it, into the blank it sits in.
  const page = parked.get(sessionId)?.[id];
  if (page) {
    setParked(sessionId, id, null);
    void openInBrowser(sessionId, page.url, true, id).catch(() => undefined);
  }
}

/// `remember: false` is a blank turned into another view: it was never
/// closed, so ⌘⇧T has nothing to bring back.
export function closeBlankTab(sessionId: string, id: number, remember = true) {
  const b = blanks.get(sessionId) ?? NO_BLANKS;
  const page = parked.get(sessionId)?.[id];
  if (remember) pushClosedTab(sessionId, { key: `blank:${id}`, page });
  if (page) setParked(sessionId, id, null);
  drafts.delete(`${sessionId}:blank:${id}`);
  if (b.active === id) openErrors.delete(sessionId);
  putBlanks(sessionId, { ids: b.ids.filter((i) => i !== id), active: b.active === id ? null : b.active });
}

// --- Chromium itself ---------------------------------------------------------

/// The framework is downloaded after install, not shipped; until it lands the
/// browser has nothing to draw pages with. `null` is a build with no browser.
let chromium: ChromiumStatus | null = null;

function setChromium(next: ChromiumStatus) {
  chromium = next;
  notify();
}

export function useChromium(): ChromiumStatus | null {
  start();
  return useSyncExternalStore(subscribe, () => chromium);
}

// --- Profiles ----------------------------------------------------------------

export type BrowserProfile = { id: string; name: string };
/// `browser_profiles.rs`'s `Profiles`: the shared profile first, always.
export type BrowserProfiles = {
  perTask: boolean;
  profiles: BrowserProfile[];
  /// Session → a profile's id or `OWN_PROFILE`, where the reader picked one.
  sessions: Record<string, string>;
  /// Space → a profile's id or `OWN_PROFILE`, for its sessions with no pick.
  spaces: Record<string, string>;
};

/// The built-in shared profile, every session's unless the setting or a pick says otherwise.
export const SHARED_PROFILE = "default";
/// A session's pick of a profile of its own.
export const OWN_PROFILE = "task";

/// `null` until read, and for good in a build with no browser.
let profiles: BrowserProfiles | null = null;
let profilesStarted = false;

function startProfiles() {
  if (profilesStarted) return;
  profilesStarted = true;
  // Listener first, then the read, dropped if an event beat it: the
  // `chromium_status` race above.
  void (async () => {
    let events = 0;
    await listen<BrowserProfiles>("browser_profiles", (e) => {
      events++;
      profiles = e.payload;
      notify();
    });
    const seen = events;
    const read = await invoke<BrowserProfiles>("browser_profiles").catch(() => null);
    if (read && events === seen) {
      profiles = read;
      notify();
    }
  })();
}

export function useBrowserProfiles(): BrowserProfiles | null {
  startProfiles();
  return useSyncExternalStore(subscribe, () => profiles);
}

const validProfile = (state: BrowserProfiles, id: string | undefined): id is string =>
  id === OWN_PROFILE || state.profiles.some((p) => p.id === id);

/// Where a session in `space` with no pick of its own opens: the space's
/// profile, else the setting's.
export function usualProfile(state: BrowserProfiles, space: string | null): string {
  const own = space === null ? undefined : state.spaces?.[space];
  if (validProfile(state, own)) return own;
  return state.perTask ? OWN_PROFILE : SHARED_PROFILE;
}

/// The profile `sessionId`'s tabs are on, as the picker names it: its pick,
/// else its space's, else the setting's. A pick of a deleted profile reads as
/// no pick, as it does in Rust (`Profiles::dir_of`).
export function profileOf(state: BrowserProfiles, sessionId: string, space: string | null = null): string {
  const pick = state.sessions[sessionId];
  return validProfile(state, pick) ? pick : usualProfile(state, space);
}

/// Session → the space it is filed in, as `App` last worked it out. Rust is
/// told too, since a session's space can come from a sibling checkout on
/// another machine and only the app sees every one.
let sessionSpaces: Record<string, string> = {};

/// Records where sessions are filed: a space, or `null` for none. Sessions not
/// named keep what they had, since `App` sees one side of the archived split
/// at a time and a live session out of view is still filed where it was.
export function fileSessionSpaces(changes: Record<string, string | null>) {
  const next = { ...sessionSpaces };
  for (const [id, space] of Object.entries(changes)) {
    if (space === null) delete next[id];
    else next[id] = space;
  }
  const keys = Object.keys(next);
  if (keys.length === Object.keys(sessionSpaces).length && keys.every((k) => next[k] === sessionSpaces[k])) return;
  sessionSpaces = next;
  notify();
  void invoke("browser_session_spaces", { spaces: next }).catch(() => undefined);
}

export function useSessionSpace(sessionId: string): string | null {
  return useSyncExternalStore(subscribe, () => sessionSpaces[sessionId] ?? null);
}

export const setSpaceProfile = (space: string, profile: string | null) =>
  invoke("browser_profile_space", { space, profile });
/// Follows a space's rename, or drops its profile with it (`to` of `null`).
export const renameSpaceProfile = (from: string, to: string | null) =>
  invoke("browser_profile_space_rename", { from, to }).catch(() => undefined);

/// `from` copies that profile's sign-ins, cookies and history; `null` starts empty.
export const createProfile = (name: string, from: string | null = null) =>
  invoke<BrowserProfile>("browser_profile_create", { name, from });
export const renameProfile = (id: string, name: string) => invoke("browser_profile_rename", { id, name });
export const deleteProfile = (id: string) => invoke("browser_profile_delete", { id });
export const setPerTaskProfiles = (on: boolean) => invoke("browser_profile_per_task", { on });
/// A refusal (mid-recording) reports where a failed open does.
export function pickProfile(sessionId: string, profile: string) {
  openErrors.delete(sessionId);
  notify();
  return invoke("browser_profile_pick", { sessionId, profile }).catch((e: unknown) => {
    openErrors.set(sessionId, String(e));
    notify();
  });
}

/// Starts the download, or retries a failed one. The status event answers.
export function downloadChromium() {
  return invoke("chromium_download");
}

export function removeChromium() {
  return invoke("chromium_remove");
}

// --- Local servers -----------------------------------------------------------

/// `share` is the server's public link, where somebody shared it.
export type LocalServer = { port: number; process: string; mine: boolean; share: string | null };

/// Asked of the session's own server, so a remote session lists what runs there.
export function listLocalServers(sessionId: string) {
  return invoke<LocalServer[]>("list_local_servers", { sessionId });
}

/// A public link to one of the session's dev servers, made where it runs. A
/// refusal reports where a failed open does, in `browser`: a bot's, for a task's server.
export function shareServer(sessionId: string, port: number, browser = sessionId) {
  openErrors.delete(browser);
  notify();
  return invoke<string>("share_port", { sessionId, port }).catch((e: unknown) => {
    openErrors.set(browser, String(e));
    notify();
    throw e;
  });
}

/** False where the link must wait on a certificate first, asked of the session's own machine. */
export function shareReady(sessionId: string, port: number) {
  return invoke<boolean>("share_ready", { sessionId, port }, serverOfSession(sessionId)).catch(() => true);
}

export function stopShare(sessionId: string, port: number) {
  return invoke("stop_share", { sessionId, port });
}

const LOOPBACK = new Set(["localhost", "127.0.0.1", "0.0.0.0", "[::1]"]);

/// `url` as this Mac can reach it. The browser is this Mac's, so a remote
/// session's loopback URL names a port on its server, reached through one
/// forwarded over that server's SSH login; anything else is returned as is.
/// `server` is where the URL was printed, the session's own machine unless a
/// terminal on another said it; `sessionId` is only recorded as the port's
/// owner where it runs there.
export async function reachableUrl(
  sessionId: string | null,
  url: string,
  server: ServerId = sessionId ? serverOfSession(sessionId) : LOCAL,
): Promise<string> {
  const owner = sessionId && serverOfSession(sessionId) === server ? sessionId : null;
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return url;
  }
  if (!LOOPBACK.has(u.hostname) || !/^https?:$/.test(u.protocol)) return url;
  const port = Number(u.port) || (u.protocol === "https:" ? 443 : 80);
  if (server === LOCAL) {
    if (owner) servedBy.set(port, { sessionId: owner, port, forwarded: false });
    return url;
  }
  const local = await invoke<number>("forward_port", { server, port }, LOCAL);
  if (owner) servedBy.set(local, { sessionId: owner, port, forwarded: true });
  u.hostname = "localhost";
  u.port = String(local);
  return u.toString();
}

/// Whose server each of this Mac's loopback ports was opened as, and its
/// port where it runs: a forward hides both. Last opener wins, since one
/// machine has one server on a port.
const servedBy = new Map<number, { sessionId: string; port: number; forwarded: boolean }>();

/// What a stopped dev server leaves. Refused where the port is this Mac's own;
/// a forward accepts the connection and drops it once the far end refuses.
const REFUSED = /ERR_CONNECTION_REFUSED$/;
const DROPPED = /ERR_(CONNECTION_REFUSED|EMPTY_RESPONSE|CONNECTION_CLOSED|CONNECTION_RESET)$/;

/// When this app first saw each tab's page fail, by tab id. Kept through a
/// retry's load, so Retry does not restart the clock.
const failedAt = new Map<number, { url: string; at: number; error: string }>();

function noteFailures(tabs: BrowserTab[]) {
  for (const t of tabs) {
    const seen = failedAt.get(t.id);
    if (t.error) {
      failedAt.set(t.id, { url: t.url, at: seen?.url === t.url ? seen.at : Date.now(), error: t.error });
    } else if (!t.loading || seen?.url !== t.url) {
      failedAt.delete(t.id);
    }
  }
}

/// A tab left on a dev server that stopped. `sessionId` runs it, and `null`
/// is a port this app never opened for a session, which nobody can be asked
/// about. `retrying` is a load under way after the failure: the page stays
/// put through it rather than flashing Chromium's own.
export type StoppedServer = { port: number; sessionId: string | null; since: number; retrying: boolean };

/// `browser` is the session whose tabs these are, taken as the owner of a
/// port nothing recorded where it runs on this Mac.
export function stoppedServer(tab: BrowserTab, browser: string): StoppedServer | null {
  const failed = failedAt.get(tab.id);
  const retrying = !tab.error && tab.loading && failed?.url === tab.url;
  const error = tab.error ?? (retrying ? failed.error : null);
  if (!error) return null;
  let u: URL;
  try {
    u = new URL(tab.url);
  } catch {
    return null;
  }
  if (!LOOPBACK.has(u.hostname) || u.protocol !== "http:") return null;
  const local = Number(u.port) || 80;
  const served = servedBy.get(local);
  if (!(served?.forwarded ? DROPPED : REFUSED).test(error)) return null;
  const since = failed?.at ?? Date.now();
  if (served) return { port: served.port, sessionId: served.sessionId, since, retrying };
  return { port: local, sessionId: serverOfSession(browser) === LOCAL ? browser : null, since, retrying };
}

/// The colour `tab`'s page shows, which its tab and URL row wear. None under a
/// stopped server's page: Chromium's error page behind it reports its own.
export function pageColour(tab: BrowserTab, browser: string): string | null {
  return stoppedServer(tab, browser) ? null : (tab.background ?? null);
}

/// One of the session's dev servers, opened in this Mac's browser — `browser`'s
/// tabs, which are a bot's for one of its tasks. Forwarded off the session's
/// own machine either way. A failed forward reports where a failed open does.
export function openServer(sessionId: string, port: number, browser = sessionId) {
  openErrors.delete(browser);
  notify();
  return reachableUrl(sessionId, `http://localhost:${port}`).then(
    (url) => openInBrowser(browser, url, true),
    (e: unknown) => {
      openErrors.set(browser, String(e));
      notify();
      throw e;
    },
  );
}

// --- Device viewport ---------------------------------------------------------

/// `preset` is a device id, a built-in one or a saved one.
export type Viewport = { preset: string; width: number; height: number };

export type Device = { id: string; label: string; width: number; height: number };

/// The MacBook Pro sizes are macOS's default scaled resolution, the one a
/// page actually lays out at, not the panel's pixel count.
export const VIEWPORT_PRESETS: readonly Device[] = [
  { id: "iphone-se", label: "iPhone SE", width: 375, height: 667 },
  { id: "iphone-15", label: "iPhone 15", width: 393, height: 852 },
  { id: "pixel-8", label: "Pixel 8", width: 412, height: 915 },
  { id: "ipad-mini", label: "iPad Mini", width: 768, height: 1024 },
  { id: "ipad-air", label: "iPad Air", width: 820, height: 1180 },
  { id: "laptop", label: "Laptop", width: 1280, height: 800 },
  { id: "desktop", label: "Desktop", width: 1440, height: 900 },
  { id: "macbook-pro-14", label: "MacBook Pro 14", width: 1512, height: 982 },
  { id: "macbook-pro-16", label: "MacBook Pro 16", width: 1728, height: 1117 },
  { id: "1080p", label: "1080p", width: 1920, height: 1080 },
  { id: "4k", label: "4K", width: 3840, height: 2160 },
];

/// The reader's saved sizes. A module store rather than `useLocalStorage`,
/// since the panel and the full view each mount the pane and a per-component
/// copy would miss a size saved in the other.
const DEVICES_KEY = "ade.browserDevices";
let customDevices: Device[] = readLocalStorage<Device[]>(DEVICES_KEY, []);

function storeDevices(next: Device[]) {
  customDevices = next;
  writeLocalStorage(DEVICES_KEY, next);
  notify();
}

export function useCustomDevices(): Device[] {
  return useSyncExternalStore(subscribe, () => customDevices);
}

/// A blank name saves under its size.
export function saveCustomDevice(name: string, width: number, height: number): Device {
  const device = {
    id: `custom-${crypto.randomUUID()}`,
    label: name.trim() || `${width} × ${height}`,
    width,
    height,
  };
  storeDevices([...customDevices, device]);
  return device;
}

export function removeCustomDevice(id: string) {
  // Another session may still be on it, which would leave a size the menu cannot name.
  for (const [session, v] of viewportBySession) if (v.preset === id) viewportBySession.delete(session);
  storeDevices(customDevices.filter((d) => d.id !== id));
}

const viewportBySession = new Map<string, Viewport>();

export function useViewport(sessionId: string): Viewport | null {
  return useSyncExternalStore(subscribe, () => viewportBySession.get(sessionId) ?? null);
}

/// `null` is the default: the page fills the pane. Any pick leaves
/// responsive mode, which is a pick of its own.
export function setViewport(sessionId: string, viewport: Viewport | null) {
  if (viewport) viewportBySession.set(sessionId, viewport);
  else viewportBySession.delete(sessionId);
  responsiveSessions.delete(sessionId);
  notify();
}

/// Responsive mode: the page fills the pane as it does by default, with the
/// bar up showing its live size so it can be saved as a device.
const responsiveSessions = new Set<string>();

export function useResponsive(sessionId: string): boolean {
  return useSyncExternalStore(subscribe, () => responsiveSessions.has(sessionId));
}

export function setResponsive(sessionId: string) {
  viewportBySession.delete(sessionId);
  responsiveSessions.add(sessionId);
  notify();
}

// --- Presenting the native view ---------------------------------------------

type Claim = { priority: number; sessionId: string; rect: DOMRectReadOnly };
const claims = new Map<string, Claim>();
let modalOpen = false;
/// Something open lands on the view: `null` until judged for this modal,
/// cleared with it, so this alone says whether the view hides. A view not
/// yet on screen waits for the judgement; one already up stays up, since
/// hiding it and bringing it back is the flash this exists to remove.
let occluded: boolean | null = null;
let shown = false;
let lastSession: string | null = null;

/// A picture of the page drawn in the native view's place while a modal has
/// it hidden, or the pane is a hole for as long as a menu is open. `url` is
/// `null` where the capture failed: the view still hides, over nothing.
/// One object per capture, and callbacks compare against it: two menus in
/// a row over an unchanged page capture the same URL, so a URL cannot tell
/// the first capture's late fallback from the second's image.
export type Snapshot = { sessionId: string; url: string | null };
let snapshot: Snapshot | null = null;
let capturing = false;

/// The sessions whose page `dray browser screenshot` or `record` is laying
/// out at another size, which is a visible reflow in the pane the reader is
/// watching — so the view hides and the page's own still is drawn in its
/// place. The still is what makes it a cover rather than a hole: the shutter
/// opens *before* the override lands, so what is photographed is the page as
/// the reader last saw it, and the swap is invisible. Keyed by shot, since a
/// recording holds its shutter open for its whole length and a screenshot of
/// another tab or session must not close it. Each names the tab it lays out,
/// and only that tab is covered; `null` covers the whole session.
const shooting = new Map<number, { sessionId: string; tab: number | null }>();
/// The newest shot, as `browser_shooting` numbered it.
let shot = 0;

/// The URL bar's suggestion list is open. It drops over the page, and no
/// Radix modal lock is behind it to judge by — the field has to keep taking
/// keys — so it hides the view outright, behind the same picture a menu gets.
let suggesting = false;

export function setSuggesting(on: boolean) {
  if (on === suggesting) return;
  suggesting = on;
  present();
}

/// A tab is held over the main view to split it out. The drop zone is DOM,
/// so every page hides behind its still while it is up.
let dropping = false;

export function setDropping(on: boolean) {
  if (on === dropping) return;
  dropping = on;
  present();
}

/// The pages a session's browser visited, newest first; empty where the
/// read fails or this build has no browser.
export function browserHistory(sessionId: string): Promise<BrowserVisit[]> {
  return invoke<BrowserVisit[]>("browser_history", { sessionId }).catch(() => []);
}

/// Whether the native view is off screen: a modal or the URL bar's list
/// landed on it, or a shot is under way on the session presenting it. One
/// predicate, because the still, the paint callback and the layout call must
/// all agree about it — they each asked `occluded` separately before, which
/// left a shot drawing a still nothing would hide behind.
function hiding(): boolean {
  if (occluded || suggesting || dropping) return true;
  const winner = presenter();
  if (!winner) return false;
  const active = tabsBySession.get(winner.sessionId)?.find((t) => t.active)?.id;
  return [...shooting.values()].some((s) => s.sessionId === winner.sessionId && (s.tab === null || s.tab === active));
}

export function useBrowserSnapshot(sessionId: string): Snapshot | null {
  return useSyncExternalStore(subscribe, () => (snapshot?.sessionId === sessionId ? snapshot : null));
}

/// Captured *before* the view hides, so the pane never blanks; a menu over
/// the page lands a few frames late instead. Capped so a stuck capture
/// cannot leave that menu under the view. WebKit keeps no decoded cache for
/// a data URL, so the hide waits on the mounted `<img>` itself, with a
/// fallback clock for a pane that never mounts one.
function captureSnapshot(sessionId: string) {
  capturing = true;
  const timeout = new Promise<null>((r) => setTimeout(() => r(null), 400));
  void Promise.race([invoke<string>("browser_snapshot", { sessionId }), timeout])
    .catch(() => null)
    .then((url) => {
      capturing = false;
      if (!hiding()) return;
      const taken: Snapshot = { sessionId, url };
      snapshot = taken;
      notify();
      if (url) setTimeout(() => snapshotPainted(taken), 500);
      else present();
    });
}

/// The pane's image is decoded: two frames on so it has painted, then hide.
export function snapshotPainted(of: Snapshot) {
  if (snapshot !== of || !hiding()) return;
  requestAnimationFrame(() => requestAnimationFrame(present));
}

/// Withdraws a pane's claim once the frame replacing it has painted. The view
/// is native, so hiding it is instant while the DOM taking its place can take
/// a few hundred milliseconds to lay out — a long transcript coming back from
/// `display: none` — and the page area sat blank under the URL row meanwhile.
/// A claim made again in between (the same pane re-running its effect) is
/// newer than the one held here, and is left alone.
export function releaseAfterPaint(key: string) {
  const held = claims.get(key);
  if (!held) return;
  requestAnimationFrame(() =>
    requestAnimationFrame(() => {
      if (claims.get(key) === held) claimPresenter(key, null);
    }),
  );
}

/// A pane says "I am showing this session's browser here". `null` withdraws.
export function claimPresenter(key: string, claim: Claim | null) {
  if (claim) claims.set(key, claim);
  else claims.delete(key);
  present();
  judgeSoon();
}

function presenter(): Claim | null {
  let winner: Claim | null = null;
  for (const c of claims.values()) {
    if (c.rect.width > 0 && c.rect.height > 0 && (!winner || c.priority > winner.priority)) winner = c;
  }
  return winner;
}

function present() {
  presentPins();
  const winner = presenter();
  if (winner && modalOpen && occluded === null && !shown) return;
  // A shot hides the view the same way a modal does, and only for the
  // session being photographed: another session's page is not reflowing.
  const hidden = hiding();
  if (winner && !hidden) {
    shown = true;
    lastSession = winner.sessionId;
    const r = winner.rect;
    // The picture stays until the view is back over it, or the pane is a
    // hole for the round trip.
    const held = snapshot;
    // DOM rects are CSS pixels and the native view is placed in window points.
    const z = zoomLevel();
    void invoke("browser_layout", {
      sessionId: winner.sessionId,
      x: r.left * z,
      y: r.top * z,
      width: r.width * z,
      height: r.height * z,
      visible: true,
    })
      .catch(() => undefined)
      .then(() => {
        if (held && snapshot === held && !hiding()) {
          snapshot = null;
          notify();
        }
      });
  } else if (lastSession) {
    // Read now, not when the hide answers: by then the shot this hide is
    // for may be over and `shot` may name the next one.
    const covering = shot;
    // Hold the view up until its picture is in; the capture calls back here.
    if (hidden && winner && !snapshot) {
      if (!capturing) captureSnapshot(winner.sessionId);
      return;
    }
    shown = false;
    // Nothing claims the view, so nothing is drawing the still either — the
    // pane that was is gone. Dropped here because the only other place that
    // clears one is the view coming *back*, which for a withdrawn pane
    // never happens: the picture would sit in memory until the next shot
    // replaced it. Never where a winner remains, since there the still is
    // what is on screen.
    if (!winner && snapshot) {
      snapshot = null;
      notify();
    }
    void invoke("browser_layout", {
      sessionId: lastSession,
      x: 0,
      y: 0,
      width: 0,
      height: 0,
      visible: false,
    })
      .catch(() => undefined)
      // The shot is held until here, so it photographs a page the reader
      // is no longer looking at. Answered after the hide lands, never
      // before: the whole point is that the reflow happens off screen.
      .then(() => shutterReady(covering));
  }
}

// --- Split panes -------------------------------------------------------------

/// A split pane's tab and the rect it is drawn on. Every pin is on screen at
/// once, unlike the claims above, of which one wins.
type Pin = { sessionId: string; tab: number; rect: DOMRectReadOnly };
const pins = new Map<string, Pin>();
/// A pane's still while its view is off screen, keyed like `pins`. `painted`
/// once the picture is up, which is when the view may go.
type PinStill = { url: string | null; painted: boolean };
const pinStills = new Map<string, PinStill>();
const pinCapturing = new Set<string>();
let pinsSent = 0;
// Rust holds the pins past a reload of this page, which forgets the panes;
// left there, a page from the last load stays on screen over whatever loads.
void invoke("browser_pins", { pins: [] }).catch(() => undefined);

/// A shot under way lays out `tab` of `sessionId`.
function shotCovers(sessionId: string, tab: number): boolean {
  return [...shooting.values()].some((s) => s.sessionId === sessionId && (s.tab === null || s.tab === tab));
}

/// The pane's view goes off screen for the same reasons the main one does.
function pinHidden(p: Pin): boolean {
  return !!occluded || suggesting || dropping || shotCovers(p.sessionId, p.tab);
}

/// A split pane says "this tab is drawn here". `null` withdraws it.
export function claimPin(key: string, pin: Pin | null) {
  if (pin) pins.set(key, pin);
  else {
    pins.delete(key);
    pinStills.delete(key);
  }
  presentPins();
  judgeSoon();
}

/// Withdraws a pin two frames on, unless the pane claimed again meanwhile:
/// an effect re-running drops and makes its claim in one go, and the view
/// would otherwise blink off between the two.
export function releasePin(key: string) {
  const held = pins.get(key);
  if (!held) return;
  requestAnimationFrame(() =>
    requestAnimationFrame(() => {
      if (pins.get(key) === held) claimPin(key, null);
    }),
  );
}

export function usePinStill(key: string): PinStill | null {
  return useSyncExternalStore(subscribe, () => pinStills.get(key) ?? null);
}

/// The pane's picture has decoded: two frames on so it has painted, then the
/// view may go.
export function pinStillPainted(key: string, of: PinStill) {
  if (pinStills.get(key) !== of) return;
  requestAnimationFrame(() =>
    requestAnimationFrame(() => {
      if (pinStills.get(key) !== of) return;
      pinStills.set(key, { ...of, painted: true });
      notify();
      presentPins();
    }),
  );
}

/// The same capture the main view hides behind, per pane.
function capturePin(key: string, p: Pin) {
  pinCapturing.add(key);
  const timeout = new Promise<null>((r) => setTimeout(() => r(null), 400));
  void Promise.race([invoke<string>("browser_snapshot", { sessionId: p.sessionId, tab: p.tab }), timeout])
    .catch(() => null)
    .then((url) => {
      pinCapturing.delete(key);
      const now = pins.get(key);
      if (!now || !pinHidden(now)) return;
      // No picture: the view still goes, over nothing.
      pinStills.set(key, { url, painted: !url });
      notify();
      if (!url) presentPins();
    });
}

/// Sends every pin that should be on screen. A pane that must hide keeps its
/// view up until its still has painted, then drops it; one coming back drops
/// its still only once the view is over it again.
function presentPins() {
  const placed: Pin[] = [];
  for (const [key, p] of pins) {
    if (p.rect.width <= 0 || p.rect.height <= 0) continue;
    if (!pinHidden(p)) {
      placed.push(p);
      continue;
    }
    if (pinStills.get(key)?.painted) continue;
    placed.push(p);
    if (!pinCapturing.has(key) && !pinStills.has(key)) capturePin(key, p);
  }
  // `present` runs on every claim and modal change; with no pane, once is enough.
  const shooting = [...pins.values()].some((p) => shotCovers(p.sessionId, p.tab));
  if (placed.length === 0 && pinsSent === 0 && !shooting) return;
  pinsSent = placed.length;
  const covering = shot;
  const z = zoomLevel();
  void invoke("browser_pins", {
    pins: placed.map((p) => ({
      tab: p.tab,
      x: p.rect.left * z,
      y: p.rect.top * z,
      width: p.rect.width * z,
      height: p.rect.height * z,
    })),
  })
    .catch(() => undefined)
    .then(() => {
      let dropped = false;
      for (const key of pinStills.keys()) {
        const p = pins.get(key);
        if (p && !pinHidden(p)) {
          pinStills.delete(key);
          dropped = true;
        }
      }
      if (dropped) notify();
      // Every pane a shot lays out is off screen now, so it may proceed.
      if (shooting &&!placed.some((p) => shotCovers(p.sessionId, p.tab))) shutterReady(covering);
    });
}

/// Tells shot `of` the page is covered. Also the answer when there is
/// nothing to cover — no pane presenting this session, so no reflow anybody
/// can see — since otherwise every screenshot taken with the browser tab
/// shut would sit out the full timeout for a cover it never needed.
///
/// **Which shot is named, and it has to be.** One shot is answered twice
/// where the pane has nothing to cover: once here, and again when the hide
/// it asked for lands. Unnumbered, that spare answer released the *next*
/// shot before its own still was painted — the reflow, back on screen every
/// other capture. The number is captured where the answer is promised, not
/// read when it arrives, so a hide finishing after its shot is over names
/// the shot it belonged to and releases nothing.
function shutterReady(of: number) {
  void invoke("browser_shutter_ready", { shot: of }).catch(() => undefined);
}

/// What the URL bar opens. A scheme is taken as written; `host:port` looks
/// like a scheme, so a scheme wants its `//`. Loopback hosts and bare
/// addresses read as `http`, since that is what a dev server speaks — on this
/// Mac or on the LAN, where `https` to an address has no certificate to offer.
/// Anything that is not a host — a space in it, or no dot — is a search.
export function normalizeUrl(input: string): string {
  const s = input.trim();
  if (!s) return s;
  if (/^[a-z][a-z0-9+.-]*:\/\//i.test(s) || /^(about|data|mailto|blob|chrome):/i.test(s)) return s;
  const host = s.split(/[/?#]/)[0] ?? "";
  const loopback = /^(localhost|\d{1,3}(\.\d{1,3}){3}|\[::1\])(:\d+)?$/i.test(host);
  if (loopback) return `http://${s}`;
  if (/\s/.test(s) || !host.includes(".")) {
    return `https://www.google.com/search?q=${encodeURIComponent(s)}`;
  }
  return `https://${s}`;
}

/// What a page the reader opened is, for `browser_open`: `localhost` for a dev
/// server — loopback, `.localhost`, `.local` and the private LAN ranges —
/// `site` for any other http(s) page, and `null` for what is no web page at
/// all. Takes a URL as opened, so the URL bar's input goes through
/// [`normalizeUrl`] first.
export function browserTarget(url: string): "localhost" | "site" | null {
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return null;
  }
  if (u.protocol !== "http:" && u.protocol !== "https:") return null;
  const host = u.hostname;
  const dev =
    host === "localhost" ||
    host.endsWith(".localhost") ||
    host.endsWith(".local") ||
    host === "[::1]" ||
    host === "0.0.0.0" ||
    /^(127|10)\.\d+\.\d+\.\d+$/.test(host) ||
    /^192\.168\.\d+\.\d+$/.test(host) ||
    /^172\.(1[6-9]|2\d|3[01])\.\d+\.\d+$/.test(host);
  return dev ? "localhost" : "site";
}

/// Reports a page the reader opened, by [`browserTarget`] alone — never the
/// URL. Only the reader's own entry points call this; an agent's `dray
/// browser` and a page's own navigation go nowhere near it.
export function trackBrowserOpen(url: string) {
  const target = browserTarget(url);
  if (target) void invoke("track_feature", { feature: "browser_open", target }).catch(() => {});
}

/// A surface painted in the page's colour, with the ink tokens flipped to suit
/// it — a black page in light mode would otherwise draw grey on black. The URL
/// row and the lit tab above it both wear it; `--tab-fill` is the tab's.
export function tint(background: string): CSSProperties {
  const [r, g, b] = background.match(/\d+/g)?.map(Number) ?? [255, 255, 255];
  const dark = 0.2126 * r + 0.7152 * g + 0.0722 * b < 140;
  return {
    background,
    ["--card" as string]: background,
    ["--tab-fill" as string]: background,
    ["--foreground" as string]: dark ? "white" : "black",
    ["--muted-foreground" as string]: dark ? "rgb(255 255 255 / 0.6)" : "rgb(0 0 0 / 0.55)",
  };
}
