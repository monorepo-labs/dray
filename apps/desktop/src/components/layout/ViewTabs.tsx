import {
  ChatBubbleOvalLeftIcon,
  CommandLineIcon,
  DocumentPlusIcon,
} from "@heroicons/react/16/solid";
import { Folder, Plus, Server, X } from "lucide-react";
import { useEffect, useLayoutEffect, useMemo, useReducer, useRef, useState, useSyncExternalStore } from "react";

import { DrivenBeam } from "@/components/browser/AgentBeam";
import BotAvatar from "@/components/BotAvatar";
import MachineMark from "@/components/MachineMark";
import Favicon, { hostOf } from "@/components/browser/Favicon";
import FileIcon from "@/components/FileIcon";
import { DocTabIcon } from "@/components/DocEditing";
import { filesDocKey } from "@/hooks/useDocs";
import GlobeFilledIcon from "@/components/icons/GlobeFilledIcon";
import Orb from "@/components/Orb";
import { CHAT_MIN } from "@/components/ResizeHandle";
import ShortcutKeys from "@/components/ShortcutKeys";
import TabMenu from "@/components/browser/TabMenu";
import { ContextMenuTrigger } from "@/components/ui/context-menu";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { useDragReorder } from "@/hooks/useDragReorder";
import { useHoverPrefetch } from "@/hooks/useHoverPrefetch";
import { serverName, useServers } from "@/lib/servers";
import { LOCAL, invoke, serverOfSession, type ServerId } from "@/lib/transport";
import { useDigitHotkey, useHotkey } from "@/hooks/useHotkey";
import {
  activateFile,
  closeFile,
  isFolder,
  openFilesFor,
  reopenFile,
  useOpenFiles,
} from "@/hooks/useOpenFiles";
import {
  activateBlankTab,
  activateTab,
  addBlankTab,
  closeBlankTab,
  closeTab,
  leaveBlankTab,
  openInBrowser,
  pageColour,
  setPendingTab,
  stoppedServer,
  useBlankTabs,
  useBrowserTabs,
  useParkedTabs,
  usePendingTab,
  useRecordedTab,
  tint,
  type BrowserTab,
} from "@/lib/browser";

/// A page's name in the row. A stopped dev server's is its address, as its
/// page draws it, where Chromium's error page would title it the host alone.
function pageLabel(page: BrowserTab, browser: string): string {
  const stopped = stoppedServer(page, browser);
  if (stopped) return `localhost:${stopped.port}`;
  return page.error ? "Can't reach page" : page.title || hostOf(page.url);
}
import { seededAvatar } from "@/lib/botAvatar";
import {
  NEW_TASK_ROW,
  closeTerminal,
  focusTerminal,
  isTerminalKey,
  lightTerminal,
  newTerminal,
  openTerminal,
  tabOf,
  terminalLabel,
  unlightTerminal,
  useTerminalTabs,
  type TermTab,
} from "@/lib/terminal";
import { NewTaskIcon } from "@/components/icons/SidebarIcons";
import { lightNewTaskBrowser, useNewTaskBrowser } from "@/lib/newTaskBrowser";
import {
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
} from "@/components/ui/dropdown-menu";
import { tabLabels } from "@/lib/fileTree";
import {
  markClosedSlot,
  moveKey,
  moveLastClosed,
  movedTo,
  popClosedTab,
  pushClosedTab,
  reconcile,
  type TabKey,
} from "@/lib/tabOrder";
import BranchButton from "@/components/layout/BranchButton";
import { SPLITS_PAGES } from "@/lib/platform";
import {
  addSplit,
  isSplit,
  membersOf,
  moveInGroup,
  pruneSplits,
  removeSplit,
  setLitGroup,
  setPaneHeads,
  PANE_MIN,
  setSplitDrag,
  SPLIT_GAP,
  splitTarget,
  useSplitGroups,
  type PaneHead,
  type Side,
  type SplitGroup,
} from "@/lib/splitPanes";
import { cn } from "@/lib/utils";

/// Which view fills the main column.
export const VIEW_TABS = ["chat", "browser", "changes", "files", "terminal"] as const;

/// `pick` is a bot row's Diff or Files tab on a session it picked (#892);
/// `subagent` a subagent's conversation opened from the chat.
export type ViewTab = (typeof VIEW_TABS)[number] | "pick" | "subagent";

/// The pointer crosses this row on its way to everything below it, so a
/// tooltip waits for a hover that means it — the crew's own delay.
const TIP_DELAY = 700;
/// How far the first tab travels from the sheet's edge before its left foot is
/// whole: the sheet's 8px corner and a 10px flare (`--tab-r`), side by side.
const FIRST_CURVE = 18;

/// Where a fresh session's row starts.
const DEFAULT_ORDER: TabKey[] = ["chat", "changes", "files"];

/// Each session's row as the reader arranged it. In memory, like the view tab
/// itself: a restart puts every row back to the default.
// ponytail: module map written during render, idempotent; a store if anything else needs to read it.
const orders = new Map<string, TabKey[]>();

// ponytail: one row is ever mounted (the shown session's), so one slot.
let closeActive: (() => boolean) | null = null;

/// Closes the row's lit tab the way its cross does — moving to whatever sat
/// beside it in the row — for ⌘W, whose binding lives in `App`. False where
/// the lit tab cannot be closed, so the caller can fall through.
export function closeActiveTab(): boolean {
  return closeActive?.() ?? false;
}

export type TurnKind = "changes" | "files" | "terminal";

/// Where the new-tab page's Terminal card can open a shell, the places +'s
/// Terminal submenu lists: the row's own folder, each task tab open in a bot's
/// row, then the home folder of every other machine.
export type TerminalPlace =
  | { kind: "own"; server: ServerId }
  | { kind: "task"; server: ServerId; sessionId: string; title: string; working: boolean }
  | { kind: "machine"; server: ServerId };

/// What the new-tab page may turn its blank into, set by the row since the
/// row's order and its Diff/Files state live here. Keyed on the browser it
/// lists; `shape` is `kinds` and `places` as one string, so the snapshot only
/// moves when they do.
// ponytail: one row mounted, one slot, same as `closeActive`.
let turnSlot: {
  browserId: string;
  shape: string;
  turn: (kind: TurnKind, place?: TerminalPlace) => void;
} | null = null;
const turnListeners = new Set<() => void>();
function setTurnSlot(
  next: { browserId: string; kinds: string; places: TerminalPlace[]; turn: (kind: TurnKind, place?: TerminalPlace) => void } | null,
) {
  const shape = next ? JSON.stringify([next.kinds, next.places]) : "";
  const moved = next?.browserId !== turnSlot?.browserId || shape !== (turnSlot?.shape ?? "");
  turnSlot = next && { browserId: next.browserId, shape, turn: next.turn };
  if (moved) for (const l of turnListeners) l();
}

/// The views a blank tab of `browserId`'s can become, where its terminal can
/// open, and the call that turns the one on screen into one of them in its
/// own slot.
export function useTurnNewTab(browserId: string): {
  kinds: TurnKind[];
  places: TerminalPlace[];
  turn: (kind: TurnKind, place?: TerminalPlace) => void;
} {
  const shape = useSyncExternalStore(
    (l) => {
      turnListeners.add(l);
      return () => turnListeners.delete(l);
    },
    () => (turnSlot?.browserId === browserId ? turnSlot.shape : ""),
  );
  const [kinds, places] = useMemo(
    () => (shape ? (JSON.parse(shape) as [string, TerminalPlace[]]) : ["", []]),
    [shape],
  );
  return {
    kinds: kinds ? (kinds.split(",") as TurnKind[]) : [],
    places,
    turn: (kind, place) => turnSlot?.turn(kind, place),
  };
}

/// Which of Diff and Files the reader has put in a session's row. Both start
/// out, unlike the browser: + adds them, their cross takes them away again.
type Added = { changes: boolean; files: boolean };
const NONE: Added = { changes: false, files: false };
// ponytail: same bargain as `orders`.
const added = new Map<string, Added>();

/// Solid marks, the way a page's favicon is a filled mark rather than a line
/// drawing, in the muted grey every icon here takes.
const MARK = "size-4 shrink-0 text-muted-foreground";
// The project picker's own folder, so a folder means one thing.
const FOLDER = <Folder className="size-3.5 shrink-0 fill-current text-muted-foreground" />;
// Filled, as Diff's and Browser's marks are.
const TERMINAL = <CommandLineIcon className={MARK} />;

/// A bot's tasks open in its row, each a tab that shows the task's own chat.
export type TaskTabsProps = {
  /// `machine`: the task's server, marked on its tab where it is not This Mac.
  items: { sessionId: string; title: string; working: boolean; machine: ServerId }[];
  /// The task on screen; while one is, nothing of the bot's own is lit.
  lit: string | null;
  onPick: (sessionId: string) => void;
  onClose: (sessionId: string) => void;
  /// ⌘⇧T: back in the row, the reader left where they are.
  onReopen: (sessionId: string) => void;
};

/// A bot chat's Diff and Files tabs, each on the session its side column
/// picked (#892). + offers both every time, so several of each can be open.
export type PickTabsProps = {
  items: {
    id: string;
    kind: "changes" | "files";
    target: string;
    /// The picked session's title.
    title: string;
    /// Where a Files pick's open files live (`pickFilesKey`).
    filesKey: string;
  }[];
  /// The pick on screen, while the row's view is `pick`.
  lit: string | null;
  /// Diff has a task to show. Files always has the bot's own folder.
  canDiff: boolean;
  onPick: (id: string) => void;
  /// Answers the new pick's id, or null where there was nothing to pick.
  onAdd: (kind: "changes" | "files") => string | null;
  onClose: (id: string) => void;
  /// ⌘⇧T: back in the row on the same session, unlit. Answers the new id.
  onReopen: (kind: "changes" | "files", target: string) => string;
};

/// Subagents opened from the chat, each a tab showing its conversation.
export type SubagentTabsProps = {
  items: { id: string; label: string; working: boolean }[];
  /// The run on screen, while the row's view is `subagent`.
  lit: string | null;
  onPick: (id: string) => void;
  onClose: (id: string) => void;
  /// ⌘⇧T: back in the row, the reader left where they are.
  onReopen: (id: string) => void;
};

type Item = {
  key: TabKey;
  icon: React.ReactNode;
  label: string;
  active: boolean;
  pick: () => void;
  close?: () => void;
  duplicate?: () => void;
  locked?: boolean;
  /// Sized by its own label rather than by the row.
  fixed?: boolean;
  rename?: Rename;
  overlay?: React.ReactNode;
  /// The last file of its view: closing it hands its slot back to the view's
  /// stand-in, which stays lit, rather than moving to a neighbour.
  keepsView?: boolean;
  /// The remote server the tab's session runs on; absent for This Mac.
  machine?: string;
  /// A task's or a bot chat's session, its transcript read on hover.
  prefetch?: string;
  /// A split group, drawn as one tab: its members, lead first.
  group?: Member[];
  /// A browser page's own colour, which its tab wears while lit.
  fill?: string;
};

/// The titlebar as a browser's tab strip.
///
/// One row the reader arranges however they like: the session's chat, its
/// diff, the browser's pages and the open files are all tabs of it, and any of
/// them can be dragged anywhere. Files with nothing open keeps a stand-in tab
/// so it can still be reached; the browser has none. ⌘1–⌘9 go by position, and +
/// at the end opens a page.
///
/// **It never scrolls.** Tabs shrink together — the active one holds its full
/// width, the rest give way to 100px and past that to an icon — so every tab
/// stays one click away.
export default function ViewTabs({
  sessionId,
  browserId = sessionId,
  title,
  tab,
  onChange,
  branch,
  cwd,
  alignX = 0,
  afterToggle = false,
  rename,
  machine,
  working = false,
  tasks,
  picks,
  subagents,
}: {
  subagents?: SubagentTabsProps;
  /// Whose browser pages the row lists: a bot's tasks share the bot chat's.
  browserId?: string;
  /// A bot chat's Diff and Files picks.
  picks?: PickTabsProps;
  /// A bot chat's open tasks, after everything else in its row.
  tasks?: TaskTabsProps;
  /// Mid-turn: off Chat, the chat tab's icon says so, since the transcript
  /// that would is not on screen.
  working?: boolean;
  sessionId: string;
  /// The session's own title and how to change it; absent where the chat
  /// stands for a group rather than one session.
  rename?: Rename;
  /// The session's branch and directory, drawn at the row's far end.
  branch?: string | null;
  cwd?: string;
  /// Where the sheet starts, from the header's left. The row lines up with it.
  alignX?: number;
  /// The row follows the sidebar toggle directly: sidebar shut, no breadcrumb.
  afterToggle?: boolean;
  /// The chat's tab, which stands for the session: `project / title`.
  title: string;
  /// Which machine the session runs on. This Mac is never named: no name is
  /// what says local.
  machine?: ServerId;
  tab: ViewTab;
  onChange: (tab: ViewTab) => void;
}) {
  // Also read for the re-render: a server renamed moves the name in the tab.
  const machines = useTerminalMachines();
  const machineLabel = useMachineLabel();
  const server = machine && machine !== LOCAL ? serverName(machine) : null;
  const loadedPages = useBrowserTabs(browserId);
  const pages = loadedPages ?? [];
  const pending = usePendingTab(browserId);
  const blanks = useBlankTabs(browserId);
  const parkedPages = useParkedTabs(browserId);
  // The page being recorded cannot be closed; every other tab stays the reader's.
  const recorded = useRecordedTab(browserId);
  const { open: files, active: activeFile } = useOpenFiles(sessionId);
  const terminals = useTerminalTabs(sessionId);
  // The session's own terminal runs on its machine; a home one on this
  // desktop's, or on the task's server where that is another machine.
  const rowServer = serverOfSession(sessionId);
  const terminalOpened = useRef(false);
  // Every pick is a new shell, numbered after the row's others on that machine.
  // `task`: a bot's task open in its row, whose own folder and machine it is,
  // which may be a machine only the bot's server reaches.
  const addTerminal = (server: ServerId, home: boolean, task?: string) => {
    const tab = newTerminal(sessionId, server, home, task);
    terminalOpened.current = true;
    openTerminal(sessionId, tab);
    onChange("terminal");
    return tab;
  };
  const [, bump] = useReducer((n: number) => n + 1, 0);
  const fileLabels = tabLabels(files.map((f) => f.path));
  // A task lit in the row puts every view of the bot's own out of it, though
  // `tab` still says which one the bot's chat goes back to.
  const own: ViewTab | null = tasks?.lit ? null : tab;

  // The view on screen always has its tab, however it was reached — the Diff
  // button in the panel, a file link in the chat — so the row never shows a
  // view with nothing lit for it.
  const shown: Added = {
    changes: (added.get(sessionId) ?? NONE).changes || own === "changes",
    files: (added.get(sessionId) ?? NONE).files || own === "files",
  };
  added.set(sessionId, shown);
  const setShown = (kind: keyof Added, on: boolean) => {
    if (!on) pushClosedTab(sessionId, { key: kind });
    added.set(sessionId, { ...(added.get(sessionId) ?? NONE), [kind]: on });
    bump();
  };
  const newTab = () => {
    onChange("browser");
    setPendingTab(browserId, true);
  };
  // From anywhere, whatever else is open: the chord every browser gives it.
  useHotkey("browser.newTab", newTab);

  const pickPage = (id: number) => {
    onChange("browser");
    setPendingTab(browserId, false);
    // The one already lit too: this is what gives a page the keyboard.
    void activateTab(browserId, id);
  };

  const present: Item[] = [
    {
      key: "chat",
      icon:
        working && own !== "chat" ? (
          <Orb state="working" label="Working" size={16} />
        ) : (
          <ChatBubbleOvalLeftIcon className={MARK} />
        ),
      label: title,
      active: own === "chat",
      pick: () => onChange("chat"),
      rename,
      // A bot's chat, out of view while one of its tasks is lit.
      prefetch: tasks ? sessionId : undefined,
    },
    ...(shown.changes
      ? [
          {
            key: "changes",
            icon: <DocumentPlusIcon className={MARK} />,
            label: "Diff",
            active: own === "changes",
            pick: () => onChange("changes"),
            close: () => setShown("changes", false),
            fixed: true,
          },
        ]
      : []),
    ...pages.map((page) => ({
      key: `page:${page.id}`,
      icon: <Favicon tab={page} />,
      label: pageLabel(page, browserId),
      active: own === "browser" && page.active && !pending,
      overlay: <DrivenBeam tab={page.id} top />,
      fill: pageColour(page, browserId) ?? undefined,
      locked: page.id === recorded,
      pick: () => pickPage(page.id),
      close: () => {
        const lit = own === "browser" && page.active && !pending;
        void closeTab(browserId, page.id, lit ? () => pickPage(page.id) : undefined);
        moveLastClosed(browserId, sessionId);
      },
      duplicate: page.url
        ? () => {
            onChange("browser");
            setPendingTab(browserId, false);
            void openInBrowser(browserId, page.url, true).catch(() => undefined);
          }
        : undefined,
    })),
    ...blanks.ids.map((id) => ({
      key: `blank:${id}`,
      icon: parkedPages[id] ? <Favicon tab={parkedPages[id]} /> : <GlobeFilledIcon className={MARK} />,
      label: parkedPages[id] ? parkedPages[id].title || hostOf(parkedPages[id].url) : "New tab",
      active: own === "browser" && blanks.active === id,
      pick: () => {
        onChange("browser");
        activateBlankTab(browserId, id);
      },
      close: () => {
        closeBlankTab(browserId, id);
        moveLastClosed(browserId, sessionId);
      },
    })),
    ...(files.length === 0 && shown.files
      ? [
          {
            key: "files",
            icon: FOLDER,
            label: "Files",
            active: own === "files",
            pick: () => onChange("files"),
            close: () => setShown("files", false),
            fixed: true,
          },
        ]
      : []),
    ...files.map((file, i) => ({
      key: `file:${file.path}`,
      icon: (
        <DocTabIcon store={filesDocKey(sessionId)} path={file.path}>
          <FileIcon path={file.path} dir={isFolder(file)} className="size-3.5 shrink-0" />
        </DocTabIcon>
      ),
      label: fileLabels[i],
      active: own === "files" && file.path === activeFile,
      pick: () => {
        onChange("files");
        activateFile(sessionId, file.path);
      },
      close: () => closeFile(sessionId, file.path),
      keepsView: files.length === 1,
    })),
    ...terminals.tabs.map((t) => ({
      key: t.key,
      icon: TERMINAL,
      label: taskTerminalLabel(t, tasks?.items),
      active: own === "terminal" && terminals.lit === t.key,
      pick: () => {
        lightTerminal(sessionId, t.key);
        onChange("terminal");
      },
      close: () => closeTerminal(sessionId, t.key),
      machine: t.server !== rowServer ? serverName(t.server) : undefined,
      fixed: true,
    })),
    ...(picks?.items ?? []).flatMap((p): Item[] => {
      const lit = own === "pick" && picks?.lit === p.id;
      const pick = () => picks?.onPick(p.id);
      const standIn: Item = {
        key: `pick:${p.id}`,
        icon: p.kind === "changes" ? <DocumentPlusIcon className={MARK} /> : FOLDER,
        label: p.title,
        active: lit,
        pick,
        close: () => {
          pushClosedTab(sessionId, { key: `pick:${p.id}`, pick: { kind: p.kind, target: p.target } });
          picks?.onClose(p.id);
        },
      };
      if (p.kind === "changes") return [standIn];
      // A Files pick is the Files tab over again: its files are tabs of the
      // row, and the stand-in holds their place while none is open.
      const { open, active } = openFilesFor(p.filesKey);
      if (open.length === 0) return [standIn];
      const labels = tabLabels(open.map((f) => f.path));
      return open.map((file, i) => ({
        key: `pickfile:${p.id}:${file.path}`,
        icon: <FileIcon path={file.path} dir={isFolder(file)} className="size-3.5 shrink-0" />,
        label: labels[i],
        active: lit && file.path === active,
        pick: () => {
          pick();
          activateFile(p.filesKey, file.path);
        },
        close: () => {
          closeFile(p.filesKey, file.path);
          // On the row's own stack, where ⌘⇧T and the slot are read.
          pushClosedTab(sessionId, {
            key: `pickfile:${p.id}:${file.path}`,
            file: { store: p.filesKey, path: file.path },
          });
        },
        keepsView: open.length === 1,
      }));
    }),
    ...(subagents?.items ?? []).map((run) => ({
      key: `subagent:${run.id}`,
      // The chat's own mark: what opens is a conversation, like the chat.
      icon: run.working ? (
        <Orb state="working" variant="gyro" label="Working" size={16} />
      ) : (
        <ChatBubbleOvalLeftIcon className={MARK} />
      ),
      label: run.label,
      active: own === "subagent" && subagents?.lit === run.id,
      pick: () => subagents?.onPick(run.id),
      close: () => {
        pushClosedTab(sessionId, { key: `subagent:${run.id}` });
        subagents?.onClose(run.id);
      },
    })),
    ...(tasks?.items ?? []).map((task) => ({
      key: `task:${task.sessionId}`,
      machine: task.machine !== LOCAL ? serverName(task.machine) : undefined,
      icon: task.working ? (
        <Orb state="working" label="Working" size={16} />
      ) : (
        <BotAvatar seed={task.sessionId} avatar={seededAvatar(task.sessionId)} className="block size-4 shrink-0" />
      ),
      label: task.title,
      active: tasks?.lit === task.sessionId,
      prefetch: task.sessionId,
      pick: () => tasks?.onPick(task.sessionId),
      close: () => {
        pushClosedTab(sessionId, { key: `task:${task.sessionId}` });
        tasks?.onClose(task.sessionId);
      },
    })),
  ];

  const byKey = new Map(present.map((item) => [item.key, item]));
  const order = reconcile(orders.get(sessionId) ?? DEFAULT_ORDER, [
    ...byKey.keys(),
  ]);
  orders.set(sessionId, order);
  // A group is one tab in its lead's slot. Its other members keep their own
  // slots in `order`, so closing a pane puts the tab back where it was; they
  // are only left out of what is drawn.
  const groups = useSplitGroups(sessionId);
  // A pick split out is named by its stand-in even while its files hold its
  // place in the row.
  const headOf = (key: TabKey): PaneHead | null => {
    const item = byKey.get(key);
    if (item) return { icon: item.icon, label: item.label };
    const pick = key.startsWith("pick:") ? picks?.items.find((p) => `pick:${p.id}` === key) : undefined;
    return pick
      ? { icon: pick.kind === "changes" ? <DocumentPlusIcon className={MARK} /> : FOLDER, label: pick.title }
      : null;
  };
  // A member closed from its group's tab closes the tab itself. The lead
  // hands the main view to the next member first, as closing a lit tab hands
  // it to its neighbour.
  const memberClose = (group: SplitGroup, key: TabKey, lit: boolean) => {
    const item = byKey.get(key);
    const pick = key.startsWith("pick:") ? picks?.items.find((p) => `pick:${p.id}` === key) : undefined;
    const close =
      item && !item.locked
        ? item.close
        : pick &&
          (() => {
            pushClosedTab(sessionId, { key, pick: { kind: pick.kind, target: pick.target } });
            picks?.onClose(pick.id);
          });
    if (!close) return undefined;
    const leave = () => {
      removeSplit(sessionId, key);
      // The store hands a lost lead's group to its leftmost card.
      const next = group.keys.find((k) => k !== key);
      if (lit && key === group.lead && next) {
        if (byKey.has(next)) byKey.get(next)!.pick();
        else if (next.startsWith("pick:")) picks?.onPick(next.slice(5));
      }
    };
    // A file with unsaved edits asks first, and stays in the split until told.
    if (key.startsWith("file:")) return () => closeFile(sessionId, key.slice("file:".length), leave);
    return () => {
      leave();
      close();
    };
  };
  const items = order.flatMap((key): Item[] => {
    const item = byKey.get(key)!;
    if (isSplit(sessionId, key)) return [];
    const group = groups.find((g) => g.lead === key);
    if (!group) return [item];
    const members = group.keys.flatMap((k) => {
      const head = headOf(k);
      return head ? [{ key: k, ...head, prefetch: byKey.get(k)?.prefetch, close: memberClose(group, k, item.active) }] : [];
    });
    return [{ key, icon: item.icon, label: item.label, active: item.active, pick: item.pick, group: members }];
  });

  // A member is lit through its group, never alone: one reached some other
  // way — a file link in the chat, a page the agent brought forward — leaves
  // its group for the main view. Only on the change, since the tab dragged out
  // of the view is still lit for the render that splits it.
  const memberActive = (key: TabKey) =>
    key.startsWith("pick:") ? own === "pick" && picks?.lit === key.slice(5) : !!byKey.get(key)?.active;
  const litMembers = useRef(new Set<TabKey>());
  useLayoutEffect(() => {
    const heads = new Map<TabKey, PaneHead>();
    const lit = new Set<TabKey>();
    for (const key of groups.flatMap(membersOf)) {
      const head = headOf(key);
      if (head) heads.set(key, head);
      if (memberActive(key)) lit.add(key);
    }
    // The panes draw the same icon and label their tab did.
    setPaneHeads(sessionId, heads);
    for (const key of lit) if (!litMembers.current.has(key)) removeSplit(sessionId, key);
    litMembers.current = lit;
    // A lead whose tab went — a Files stand-in turned file, a page shut —
    // hands its group to the next member. Not while pages are still loading.
    const dead = new Set(
      groups.map((g) => g.lead).filter((k) => !byKey.has(k) && !(k.startsWith("page:") && loadedPages === null)),
    );
    if (dead.size > 0) pruneSplits(sessionId, (k) => !dead.has(k));
    setLitGroup(sessionId, items.find((item) => item.group && item.active)?.key ?? null);
  });

  // The view a tab dragged out joins: the lit tab's, or its neighbour's where
  // the lit one is the tab being dragged, which hands the view over as
  // closing it would. A blank has no page to sit beside.
  const leadFor = (item: Item) => {
    const lit = items.find((t) => t.active);
    const at = items.indexOf(item);
    const lead = lit === item ? [items[at - 1], items[at + 1], ...items].find((t) => t && t !== item) : lit;
    return lead && !lead.key.startsWith("blank:") ? lead : null;
  };
  // The side the last hover over the main view picked, read on release.
  const dropSide = useRef<Side>("right");
  const splitOut = (item: Item) => {
    const lead = leadFor(item);
    if (!lead) return;
    if (item.active) lead.pick();
    let key = item.key;
    if (key.startsWith("page:")) {
      const page = pages.find((p) => `page:${p.id}` === key);
      const heir = pages.find((p) => p !== page && !isSplit(sessionId, `page:${p.id}`));
      if (page?.active && heir) void activateTab(browserId, heir.id);
    } else if (key.startsWith("pickfile:")) {
      key = `pick:${key.split(":")[1]}`;
    }
    addSplit(sessionId, lead.key, key, dropSide.current);
  };
  // A blank has no page to show; Files with nothing open is a tree whose
  // clicks belong to the main view; a group stays whole.
  const splittable = (item: Item) =>
    !item.group &&
    /^(page:|changes$|file:|task:|pick:|pickfile:)/.test(item.key) &&
    (SPLITS_PAGES || !item.key.startsWith("page:"));

  const drag = useDragReorder(
    items,
    (item) => item.key,
    (item, _, to) => {
      orders.set(
        sessionId,
        movedTo(orders.get(sessionId) ?? order, items, item.key, to),
      );
      bump();
    },
    "x",
    {
      over: (item, at) => {
        const lead = splittable(item) ? leadFor(item) : null;
        const cards = lead ? [...(lead.group?.map((m) => m.key) ?? [lead.key]), item.key] : [];
        // A chat or task card floors at the chat's width, anything else at a pane's.
        const need =
          cards.reduce((w, k) => w + (k === "chat" || k.startsWith("task:") ? CHAT_MIN : PANE_MIN), 0) +
          (cards.length - 1) * SPLIT_GAP;
        const target = at && lead ? splitTarget(at.x, at.y, need) : null;
        if (target) dropSide.current = target.side;
        setSplitDrag(
          target
            ? {
                sessionId,
                key: item.key,
                label: target.room ? (target.side === "left" ? "Split left" : "Split right") : null,
                side: target.side,
              }
            : null,
        );
        return !!target?.room;
      },
      drop: splitOut,
    },
  );

  // The row is pushed right to start where the sheet does. Worked
  // out in CSS from what sits before the row — the header names that as
  // `--tabs-lead` — rather than measured: a layout read on every render forced
  // a full layout each time, and switching sessions renders many times over.
  // The row's `-mx-1` is the floor; its `pl-[3px]` puts the first tab on the
  // sheet's left edge.
  // Every row, not a lone title alone: aligned only when alone, the row slid
  // across on every switch between one tab and several.
  const lone = drag.shown.length === 1;
  // Flush with the sheet at rest, the first tab grows its left foot as soon as
  // a drag moves it: by its own travel, or whole when it steps aside for
  // another tab taking its place. Read off the drag, never a measured gap.
  // The sheet's corner and the flare share the travel 8:10, so the two
  // curves always meet at the floor; both are whole from 18px on.
  const firstOut = !drag.drag
    ? 0
    : drag.drag.from === 0
      ? Math.max(0, drag.drag.d)
      : drag.drag.to === 0
        ? FIRST_CURVE
        : 0;
  useLayoutEffect(() => {
    const k = Math.min(firstOut, FIRST_CURVE) / FIRST_CURVE;
    const root = document.documentElement.style;
    root.setProperty("--first-corner", `${8 * k}px`);
    root.setProperty("--first-flare", `${10 * k}px`);
    return () => {
      root.removeProperty("--first-corner");
      root.removeProperty("--first-flare");
    };
  }, [firstOut]);
  // No entrance: the row is simply there when a task opens, as a browser's is.
  // Right after the sidebar toggle, the first tab sits 3px off it: the same
  // gap the toggle keeps to the sheet's top edge below it. The row starts a
  // further 10px early, padded back, to hold its lit left foot (App.css).
  const align = afterToggle
    ? { marginLeft: "calc(-0.25rem - 13px)", paddingLeft: "13px" }
    : {
        marginLeft:
          alignX > 0 ? `max(-0.25rem, calc(${alignX}px - 0.25rem - var(--tabs-lead)))` : "-0.25rem",
      };

  // The browser view with nothing in the row lit for it — its tab shut by ⌘W
  // or by the agent, leaving only new tabs nobody is on, or nothing at all —
  // moves to the tab that sat beside it, as a browser does. A layout effect,
  // so the unlit view is never painted. Safe against a pick in flight:
  // `activateTab` lights its page at once, before Chromium answers.
  const lastRow = useRef<{ keys: TabKey[]; at: number }>({ keys: [], at: -1 });
  const browserUnlit =
    own === "browser" && loadedPages !== null && !drag.shown.some((item) => item.active);
  useLayoutEffect(() => {
    if (!browserUnlit) {
      lastRow.current = {
        keys: drag.shown.map((item) => item.key),
        at: drag.shown.findIndex((item) => item.active),
      };
      return;
    }
    const { keys, at } = lastRow.current;
    const near = [...keys.slice(0, Math.max(at, 0)).reverse(), ...keys.slice(at + 1)];
    const heir = near.map((key) => drag.shown.find((item) => item.key === key)).find(Boolean);
    (heir ?? drag.shown[0])?.pick();
  });

  // ⌘1–⌘8 by position and ⌘9 the last, every browser's numbering.
  const pickAt = (i: number) => items[i]?.pick();
  useDigitHotkey("tab.pick", (slot) => pickAt(slot === 8 ? items.length - 1 : slot));
  // ⌘⇧[ and ⌘⇧], wrapping at the ends the way a browser's do.
  const step = (delta: number) => {
    const at = items.findIndex((item) => item.active);
    pickAt((at + delta + items.length) % items.length);
  };
  useHotkey("tab.prev", () => step(-1));
  useHotkey("tab.next", () => step(1));

  // ⌘⇧T, every browser's chord. Puts the tab back and leaves the reader where
  // they are; a page comes back parked in a blank and loads when picked, so
  // nothing a recording holds is moved.
  const reopen = () => {
    const entry = popClosedTab(sessionId);
    if (!entry) return;
    let key = entry.key;
    if (entry.pick) {
      if (!picks) return;
      key = `pick:${picks.onReopen(entry.pick.kind, entry.pick.target)}`;
    } else if (entry.file) {
      // Only into the pick still on that target, or it lands in a store
      // nothing draws.
      const store = entry.file.store;
      if (!picks?.items.some((p) => p.filesKey === store)) return;
      reopenFile(store, entry.file.path);
    } else if (key === "changes" || key === "files") setShown(key, true);
    else if (isTerminalKey(key)) {
      const tab = tabOf(sessionId, key);
      if (tab) openTerminal(sessionId, tab, true);
    }
    else if (key.startsWith("file:")) reopenFile(sessionId, key.slice("file:".length));
    else if (key.startsWith("task:")) tasks?.onReopen(key.slice("task:".length));
    else if (key.startsWith("subagent:")) subagents?.onReopen(key.slice("subagent:".length));
    else key = `blank:${addBlankTab(browserId, entry.page)}`;
    if (entry.at !== undefined) {
      orders.set(sessionId, moveKey(orders.get(sessionId) ?? order, key, entry.at));
    }
    bump();
  };
  useHotkey("tab.reopen", reopen);

  // Closing the tab on screen moves to the one beside it in this row, as a
  // browser does, rather than to whatever its own kind would pick.
  // Closing the last file is the exception: Files takes its slot, so the
  // reader stays in that view. A browser tab simply goes.
  const closeAt = (i: number) => {
    const item = drag.shown[i];
    const last = !!item.keepsView;
    if (item.active && !last) {
      [drag.shown[i - 1], drag.shown[i + 1], ...drag.shown].find((t) => t && t !== item)?.pick();
    }
    item.close?.();
    markClosedSlot(sessionId, item.key, i);
  };

  useEffect(() => {
    closeActive = () => {
      const i = drag.shown.findIndex((item) => item.active && (item.close || item.group) && !item.locked);
      if (i === -1) return false;
      const { key, group } = drag.shown[i];
      if (!group) {
        closeAt(i);
        return true;
      }
      // A lit group closes its lead the way the lead's cross does, handing the
      // main view to the next member rather than to a neighbour in the row.
      const close = group.find((m) => m.key === key)?.close;
      close?.();
      return !!close;
    };
    return () => {
      closeActive = null;
    };
  });

  // The new-tab page's Diff and Files cards. The blank on screen becomes the
  // view in its own slot; a view the row already holds is lit instead of
  // doubled, and the blank simply goes.
  const turn = (kind: TurnKind, place?: TerminalPlace) => {
    const blank = blanks.active;
    if (blank === null) return;
    let key: TabKey | null = null;
    if (kind === "terminal") {
      const at = place ?? { kind: "own", server: rowServer };
      key = addTerminal(at.server, at.kind === "machine", at.kind === "task" ? at.sessionId : undefined).key;
    } else if (picks) {
      const id = picks.onAdd(kind);
      if (!id) return;
      key = `pick:${id}`;
    } else {
      if (kind === "changes" ? !shown.changes : !shown.files && files.length === 0) {
        setShown(kind, true);
        key = kind;
      }
      onChange(kind);
    }
    closeBlankTab(browserId, blank, false);
    if (key) {
      const at = `blank:${blank}`;
      orders.set(sessionId, (orders.get(sessionId) ?? order).map((k) => (k === at ? key : k)));
    }
    bump();
  };
  const turnKinds = picks && !picks.canDiff ? "files,terminal" : "changes,files,terminal";
  const terminalPlaces: TerminalPlace[] = [
    { kind: "own", server: rowServer },
    ...(tasks?.items ?? []).map((t): TerminalPlace => ({
      kind: "task",
      server: t.machine,
      sessionId: t.sessionId,
      title: t.title,
      working: t.working,
    })),
    ...machines.filter((m) => m !== rowServer).map((server): TerminalPlace => ({ kind: "machine", server })),
  ];
  useEffect(() => setTurnSlot({ browserId, kinds: turnKinds, places: terminalPlaces, turn }));
  useEffect(() => () => setTurnSlot(null), []);

  // What + can still add. With Diff and Files both in the row it is a plain
  // new-tab button, the one thing left to offer.
  // A bot's row offers Diff and Files every time, each a new pick; its own
  // folder is no repository, so it has no Diff of its own to offer.
  const offer = picks
    ? [
        {
          key: "changes",
          icon: <DocumentPlusIcon className={MARK} />,
          label: "Diff",
          add: () => void picks.onAdd("changes"),
          disabled: !picks.canDiff,
        },
        { key: "files", icon: FOLDER, label: "Files", add: () => void picks.onAdd("files"), disabled: false },
      ]
    : [
    !shown.changes && {
      key: "changes",
      icon: <DocumentPlusIcon className={MARK} />,
      label: "Diff",
      add: () => {
        setShown("changes", true);
        onChange("changes");
      },
      disabled: false,
    },
    !shown.files &&
      files.length === 0 && {
        key: "files",
        icon: FOLDER,
        label: "Files",
        add: () => {
          setShown("files", true);
          onChange("files");
        },
        disabled: false,
      },
  ].filter((o) => !!o);
  // A terminal in the row's own folder on its own machine. Its row also
  // opens one at home on any other machine this desktop reaches, which that
  // machine may not, and, in a bot's row, one for each task tab open there.
  // In a bot's row the Default stays the bot's whichever tab is in front, by
  // design (#2291): a menu that changed with the front tab read as opening
  // the wrong shell, so each task has its own entry instead.
  const elsewhere = machines.filter((m) => m !== rowServer);
  const taskTerminals = tasks?.items ?? [];
  const terminalItem = rowServer === LOCAL ? "Terminal" : `Terminal on ${serverName(rowServer)}`;
  const [plusOpen, setPlusOpen] = useState(false);
  const openOwnTerminal = () => {
    addTerminal(rowServer, false);
    setPlusOpen(false);
  };
  const plusClass =
    "flex size-7 shrink-0 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-foreground/5 hover:text-foreground disabled:opacity-50";

  return (
    // Clips rather than scrolls: past every tab's icon floor there is nothing
    // left to give, and a scrolling row hides tabs the reader cannot see.
    // Full height and inset, so the clip lands past the lit tab's flares and
    // ring rather than on them. The first tab sits on the sheet's left edge,
    // which runs straight up into it while it is lit (`tab-strip`): `pl-[3px]`
    // puts its border, drawn inside the box, in the column the sheet's ring
    // takes just outside the sheet. `data-flush` says the row is lined up
    // with it, which the first tab's flush corner in App.css waits on.
    <div
      ref={drag.list}
      role="tablist"
      className="-mx-1 flex min-w-0 flex-1 items-center gap-0.5 self-stretch overflow-hidden pr-1 pl-[3px]"
      style={align}
      data-flush={alignX > 0 ? "" : undefined}
      data-after-toggle={afterToggle ? "" : undefined}
    >
      {drag.shown.map((item, i) =>
        item.group ? (
          <GroupTab
            key={item.key}
            members={item.group}
            active={item.active}
            onPick={item.pick}
            onMove={(key, to) => {
              moveInGroup(sessionId, item.key, key, to);
              // Cards of one width trade places with no resize, and a page's
              // native view is placed again on a resize alone.
              requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
            }}
            onPointerDown={(e) => drag.start(e, i)}
            transform={drag.offset(i)}
            held={drag.drag?.from === i}
            gliding={!!drag.drag && drag.drag.from !== i}
          />
        ) : (
        <ItemTab
          // Per session, so a rename left open does not follow the reader.
          key={item.key === "chat" ? `chat:${sessionId}` : item.key}
          icon={item.icon}
          overlay={item.overlay}
          fill={item.fill}
          label={item.label}
          active={item.active}
          locked={item.locked}
          fixed={item.fixed}
          onPick={item.pick}
          rename={item.rename}
          machine={item.machine}
          prefetch={item.prefetch}
          onClose={item.close && (() => closeAt(i))}
          onDuplicate={item.duplicate}
          onPointerDown={(e) => drag.start(e, i)}
          transform={drag.offset(i)}
          held={drag.drag?.from === i}
          gliding={!!drag.drag && drag.drag.from !== i}
          // A tab even alone, the way a browser draws one page.
          strip
        />
        ),
      )}
      {/* Last, after every tab, where a browser keeps it. Past the items, so
          the drag hook leaves it alone. */}
      <DropdownMenu open={plusOpen} onOpenChange={setPlusOpen}>
        <DropdownMenuTrigger asChild>
          <button type="button" aria-label="Add a tab" className={plusClass}>
            <Plus className="size-3.5" />
          </button>
        </DropdownMenuTrigger>
        <DropdownMenuContent
          align="start"
          className="w-auto min-w-40"
          // A terminal took focus on open; handed back to + it would turn
          // the reader's first space into this menu again.
          onCloseAutoFocus={(e) => {
            if (terminalOpened.current) {
              e.preventDefault();
              focusTerminal(sessionId);
            }
            terminalOpened.current = false;
          }}
        >
          {offer.map((o) => (
            <DropdownMenuItem key={o.key} disabled={o.disabled} onSelect={o.add}>
              {o.icon}
              {o.label}
            </DropdownMenuItem>
          ))}
          {elsewhere.length > 0 || taskTerminals.length > 0 ? (
            <DropdownMenuSub>
              {/* A button as well: a click or Enter opens the task's own
                  terminal, hover or → the other machines. */}
              <DropdownMenuSubTrigger
                onClick={(e) => {
                  e.preventDefault();
                  openOwnTerminal();
                }}
                onKeyDown={(e) => {
                  if (e.key !== "Enter" && e.key !== " ") return;
                  e.preventDefault();
                  openOwnTerminal();
                }}
              >
                {TERMINAL}
                {terminalItem}
              </DropdownMenuSubTrigger>
              <DropdownMenuSubContent className="min-w-40">
                <DropdownMenuItem onSelect={() => addTerminal(rowServer, false)}>
                  <Server className="size-3.5 shrink-0 text-muted-foreground" />
                  {machineLabel(rowServer)}
                  <span className="ml-auto pl-4 text-muted-foreground">Default</span>
                </DropdownMenuItem>
                {taskTerminals.map((task) => (
                  <DropdownMenuItem
                    key={`task:${task.sessionId}`}
                    onSelect={() => addTerminal(task.machine, false, task.sessionId)}
                  >
                    <BotAvatar
                      seed={task.sessionId}
                      avatar={seededAvatar(task.sessionId)}
                      className="block size-4 shrink-0"
                    />
                    <span className="max-w-32 truncate">{task.title}</span>
                    <span className="ml-auto shrink-0 pl-4 text-muted-foreground">{machineLabel(task.machine)}</span>
                  </DropdownMenuItem>
                ))}
                {elsewhere.map((server) => (
                  <DropdownMenuItem key={server} onSelect={() => addTerminal(server, true)}>
                    <Server className="size-3.5 shrink-0 text-muted-foreground" />
                    {machineLabel(server)}
                  </DropdownMenuItem>
                ))}
              </DropdownMenuSubContent>
            </DropdownMenuSub>
          ) : (
            <DropdownMenuItem onSelect={() => addTerminal(rowServer, false)}>
              {TERMINAL}
              {terminalItem}
            </DropdownMenuItem>
          )}
          <DropdownMenuItem onSelect={newTab}>
            <GlobeFilledIcon className={MARK} />
            Browser
            <ShortcutKeys ids={["browser.newTab"]} className="ml-auto shrink-0 pl-4" />
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      {/* The chords that step the row, said beside it once there is a row to
          step. Wraps rather than shrinks: the zero-width opener holds the
          first line, so a hint that does not fit whole drops to a second
          line the fixed height clips, and no tab gives up width for it. */}
      {!lone && (
        <span className="flex h-7 min-w-0 flex-1 flex-wrap items-center overflow-hidden">
          <span aria-hidden className="h-7" />
          <span className="flex whitespace-nowrap pl-2 opacity-50">
            <ShortcutKeys ids={["tab.prev", "tab.next"]} />
          </span>
        </span>
      )}
      {/* At the row's far end, where it gives way before any tab does. */}
      {server && <RowMachine name={server} />}
      {branch && cwd && (
        <span className={cn("flex min-w-6.5 shrink-[999] pl-2 text-ui animate-in fade-in duration-200", !server && "ml-auto")}>
          <BranchButton branch={branch} cwd={cwd} />
        </span>
      )}
    </div>
  );
}

type Member = { key: TabKey; icon: React.ReactNode; label: string; prefetch?: string; close?: () => void };

/// A split group as one tab: a rounded outline holding its members side by
/// side, each its icon and title, icons alone once a member's slot is too
/// narrow for a word. Picking any part of it picks the group. A drag moves
/// the whole group along the row; ⌥-drag on a member moves it among the
/// others, and its card with it.
function GroupTab({
  members,
  active,
  onPick,
  onMove,
  onPointerDown,
  transform,
  held,
  gliding,
}: {
  members: Member[];
  active: boolean;
  onPick: () => void;
  onMove: (key: TabKey, to: number) => void;
  onPointerDown: (e: React.PointerEvent<HTMLDivElement>) => void;
  transform?: string;
  held: boolean;
  gliding: boolean;
}) {
  const n = members.length;
  const reorder = useDragReorder(members, (m) => m.key, (m, _delta, to) => onMove(m.key, to), "x");
  return (
    <div
      ref={reorder.list}
      role="tab"
      aria-selected={active}
      aria-label={members.map((m) => m.label).join(" and ")}
      tabIndex={0}
      onClick={onPick}
      onKeyDown={(e) => {
        // A member's close button takes its own keys.
        if (e.target !== e.currentTarget) return;
        if (e.key !== "Enter" && e.key !== " ") return;
        e.preventDefault();
        onPick();
      }}
      onPointerDown={onPointerDown}
      // A member's share of what one tab takes, at every width.
      style={{ transform, flexBasis: `${11 * n}rem`, minWidth: active ? `${7 * n}rem` : `${1.75 * n}rem` }}
      data-lit={active ? "" : undefined}
      data-held={held ? "" : undefined}
      // Its outline, at rest, is drawn round the hover pill: `tab-strip`.
      data-group=""
      className={cn(
        "tab-strip relative flex h-8.5 cursor-default items-center self-end text-ui select-none",
        "transition-[color,background-color,min-width] duration-150 ease-out",
        active ? "text-foreground" : "text-muted-foreground hover:text-foreground",
        held && "z-10",
        gliding && "transition-[color,background-color,min-width,transform]",
      )}
    >
      {reorder.shown.map((m, i) => (
        <GroupMember
          key={m.key}
          member={m}
          onReorder={(e) => reorder.start(e, i)}
          transform={reorder.offset(i)}
          held={reorder.drag?.from === i}
          gliding={!!reorder.drag && reorder.drag.from !== i}
        />
      ))}
    </div>
  );
}

/// One member of a group's tab: its icon and title, and its close cross on
/// hover. A task member reads its transcript once the pointer rests on it.
function GroupMember({
  member: m,
  onReorder,
  transform,
  held,
  gliding,
}: {
  member: Member;
  onReorder: (e: React.PointerEvent<HTMLSpanElement>) => void;
  transform?: string;
  held: boolean;
  gliding: boolean;
}) {
  const hover = useHoverPrefetch(m.prefetch);
  return (
    <span
      onPointerEnter={hover.onPointerEnter}
      onPointerLeave={hover.onPointerLeave}
      onPointerDown={(e) => {
        hover.onPointerDown();
        if (!e.altKey) return;
        // Not the row's drag: this one stays inside the group.
        e.stopPropagation();
        onReorder(e);
      }}
      style={{ transform }}
      className={cn(
        "group/member @container flex h-full min-w-0 flex-1 items-center justify-center gap-1.5 rounded-md pl-2 @[64px]:justify-start",
        m.close ? "pr-1" : "pr-2",
        held && "relative z-10 bg-surface-thumb ring-1 ring-hairline",
        gliding && "transition-transform",
      )}
    >
      {m.icon}
      <span className="min-w-0 flex-1 overflow-hidden whitespace-nowrap mask-[linear-gradient(to_right,black_calc(100%-1.25rem),transparent)] @max-[64px]:hidden">
        {m.label}
      </span>
      {/* On hover alone, the way a background tab's cross is. */}
      {m.close && (
        <button
          type="button"
          aria-label={`Close ${m.label}`}
          // Or the press starts dragging the group.
          onPointerDown={(e) => e.stopPropagation()}
          onClick={(e) => {
            e.stopPropagation();
            m.close?.();
          }}
          className="shrink-0 cursor-pointer rounded-sm p-0.5 text-muted-foreground opacity-0 transition-colors group-hover/member:opacity-100 hover:text-foreground @max-[64px]:hidden"
        >
          <X className="size-3" strokeWidth={2} />
        </button>
      )}
    </span>
  );
}

/// The row's far end names a remote session's machine; This Mac goes unnamed.
export function RowMachine({ name }: { name: string }) {
  return (
    <span className="ml-auto flex min-w-6.5 shrink-[999] items-center gap-1 overflow-hidden pl-2 text-ui text-muted-foreground animate-in fade-in duration-200">
      <Server className="size-3.5 shrink-0" />
      <span className="truncate">{name}</span>
    </span>
  );
}

/// A page or an open file. Shrinks with the others, the way a browser's tabs
/// do: full width while active, down to 100px for the rest and past that to
/// its icon. A container, so the close cross and the label can answer to the
/// tab's own width.
export function ItemTab({
  icon,
  label,
  active,
  locked = false,
  onPick,
  onClose,
  onDuplicate,
  onPointerDown,
  transform,
  held = false,
  gliding = false,
  fixed = false,
  plain = false,
  strip = false,
  hint,
  rename,
  overlay,
  fill,
  machine,
  prefetch,
}: {
  icon: React.ReactNode;
  /// The remote server the tab's session runs on; absent for This Mac.
  machine?: string;
  /// The session whose transcript a resting pointer reads ahead of the click.
  prefetch?: string;
  /// Drawn over the whole tab, out of the row's flow: the agent's beam.
  overlay?: React.ReactNode;
  /// Worn while lit in the strip, so the tab runs into its page's URL row.
  fill?: string;
  label: string;
  active: boolean;
  /// Not closed, while a recording films it.
  locked?: boolean;
  onPick: () => void;
  /// Absent on the view tabs, which are never closed.
  onClose?: () => void;
  /// A browser page's right-click Duplicate tab.
  onDuplicate?: () => void;
  onPointerDown?: (e: React.PointerEvent<HTMLDivElement>) => void;
  transform?: string;
  held?: boolean;
  gliding?: boolean;
  /// Sized by its own label rather than by the row: Browser, Diff and Files.
  fixed?: boolean;
  /// A delayed tooltip naming the chords that move through this tab's row —
  /// the only place the header says they exist.
  hint?: React.ReactNode;
  /// Drawn as its icon and label alone, with no pill and sized to its label.
  plain?: boolean;
  /// Drawn as a browser's tab in the titlebar strip: lit, it runs down into the
  /// sheet. Off, it is the pill it is elsewhere, the PR toggle's.
  strip?: boolean;
  /// Double-click, or Enter on the active tab, edits this in place of the label.
  rename?: Rename;
}) {
  const pick = onPick;
  const hover = useHoverPrefetch(prefetch);
  const [renaming, setRenaming] = useState(false);
  const lastClick = useRef(-Infinity);
  // Closed by the tab going inactive, not only by blur: the drag hook cancels
  // the press on another tab, so focus never leaves the field.
  if (renaming && !active) setRenaming(false);
  // A lone title is no tab, in the strip or out of it.
  const browserTab = strip && !plain;
  // A div rather than a button, since the close control sits inside it.
  const tab = (
    <ContextMenuTrigger asChild disabled={!onDuplicate || locked}>
    <div
      role="tab"
      aria-selected={active}
      aria-label={label}
      tabIndex={0}
      onClick={(e) => {
        pick?.();
        // Counted here rather than on `dblclick`, which WebKit never fires
        // once the drag hook has cancelled the press's pointerdown.
        // Only presses on a tab already active count, so a double-click
        // that picks a tab does not also start renaming it.
        if (rename && active && e.timeStamp - lastClick.current < 400) setRenaming(true);
        lastClick.current = active ? e.timeStamp : -Infinity;
      }}
      onKeyDown={(e) => {
        // Not a key meant for the close cross inside.
        if (e.target !== e.currentTarget) return;
        if (e.key !== "Enter" && e.key !== " ") return;
        e.preventDefault();
        if (rename && active && e.key === "Enter") setRenaming(true);
        else pick?.();
      }}
      // Middle-click closes. `auxClick`, or a press begun on one tab and
      // released on another closes the wrong one.
      onAuxClick={(e) => {
        if (e.button !== 1 || locked || !onClose) return;
        e.preventDefault();
        onClose();
      }}
      onPointerEnter={hover.onPointerEnter}
      onPointerLeave={hover.onPointerLeave}
      onPointerDown={(e) => {
        hover.onPointerDown();
        onPointerDown?.(e);
      }}
      // Its ink and `--tab-fill` alone: the fill is drawn by `tab-strip`,
      // under the edge its border carries.
      style={{ transform, ...(browserTab && active && fill ? { ...tint(fill), background: undefined } : null) }}
      data-lit={browserTab && active ? "" : undefined}
      data-held={browserTab && held ? "" : undefined}
      className={cn(
        "group relative flex cursor-default items-center gap-1.5 pl-2 text-ui select-none",
        // Down to the strip's floor, so the lit one meets the sheet.
        browserTab ? "tab-strip h-8.5 self-end" : "h-7 rounded-md",
        "transition-[color,background-color,min-width] duration-150 ease-out",
        onClose ? "pr-1" : "pr-2",
        fixed || plain
          ? "shrink-0"
          : // The chat has no icon to shrink to, so it stops at 100px.
            cn(
              "basis-44",
              active ? "min-w-44" : icon ? "min-w-6" : "min-w-[100px]",
            ),
        // Only a tab sized by the row; a container's width ignores its
        // content, which would collapse a fixed one to its padding.
        onClose && !fixed && "@container",
        // Off the strip, raised out of it as the segmented control's thumb is:
        // the browser tab's picture small.
        plain || (browserTab && active)
          ? "text-foreground"
          : !browserTab && (active || held)
          ? "bg-surface-thumb text-foreground shadow-(--shadow-button) ring-1 ring-hairline dark:shadow-none"
          : "text-muted-foreground hover:text-foreground",
        held && "z-10",
        gliding && "transition-[color,background-color,min-width,transform]",
      )}
    >
      {overlay}
      {icon}
      {renaming && rename ? (
        <TitleInput title={rename.title} onSave={rename.save} onDone={() => setRenaming(false)} />
      ) : (
      /* Faded rather than ellipsed, so a cut title still reads as a word. */
      <span
        className={cn(
          "min-w-0 flex-1 overflow-hidden whitespace-nowrap @max-[40px]:hidden",
          // Only where the row can cut it: a fixed label is never short of room.
          !fixed && !plain &&
            "mask-[linear-gradient(to_right,black_calc(100%-1.25rem),transparent)]",
        )}
      >
        {label}
      </span>
      )}
      <MachineMark machine={machine ?? null} className="@max-[100px]:hidden" />
      {/* No tooltip: a cross on a tab says what it does, the way it does in
          every browser. */}
      {onClose && !locked && (
        <button
          type="button"
          aria-label={`Close ${label}`}
          onClick={(e) => {
            // Or closing a background tab would pick it on the way out.
            e.stopPropagation();
            onClose();
          }}
          className={cn(
            "shrink-0 cursor-pointer rounded-sm p-0.5 text-muted-foreground transition-colors hover:text-foreground @max-[100px]:hidden",
            // On hover alone, the lit tab's too: a row of crosses is a row of
            // things to press by accident.
            "opacity-0 group-hover:opacity-100 focus-visible:opacity-100",
          )}
        >
          <X className="size-3" strokeWidth={2} />
        </button>
      )}
    </div>
    </ContextMenuTrigger>
  );
  return (
    <TabMenu onDuplicate={locked ? undefined : onDuplicate}>
      {hint ? (
        <Tooltip delayDuration={TIP_DELAY}>
          <TooltipTrigger asChild>{tab}</TooltipTrigger>
          <TooltipContent side="bottom">{hint}</TooltipContent>
        </Tooltip>
      ) : (
        tab
      )}
    </TabMenu>
  );
}

type Rename = { title: string; save: (title: string) => void };

/// The title being renamed. Enter or blur saves, Escape cancels, and an empty
/// or unchanged title saves nothing.
function TitleInput({
  title,
  onSave,
  onDone,
}: {
  title: string;
  onSave: (title: string) => void;
  onDone: () => void;
}) {
  // Escape unmounts the field, and a blur fired on the way out would otherwise
  // save what Escape meant to throw away.
  const done = useRef(false);
  const finish = (value: string | null) => {
    if (done.current) return;
    done.current = true;
    const next = value?.trim();
    if (next && next !== title) onSave(next);
    onDone();
  };
  const [value, setValue] = useState(title);

  // Sized by an invisible copy of its own text in the same grid cell, so it
  // opens exactly as wide as the title it replaces. `size` alone counts
  // average glyphs and leaves a gap that pushes the row along.
  return (
    <span className="inline-grid min-w-0 grid-cols-[minmax(0,max-content)]">
      <span aria-hidden className="invisible col-start-1 row-start-1 overflow-hidden whitespace-pre pr-0.5">
        {value}
      </span>
    <input
      autoFocus
      // Or its default 20-character width props the track open.
      size={1}
      value={value}
      onChange={(e) => setValue(e.currentTarget.value)}
      aria-label="Session title"
      // Caret at the end rather than the whole title selected: a rename is
      // usually an edit, and one stray key would otherwise erase the lot.
      onFocus={(e) => e.currentTarget.setSelectionRange(title.length, title.length)}
      onBlur={() => finish(value)}
      // Or a press in the field starts dragging the tab.
      onPointerDown={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        // Typing is kept from the app's bare chords, and Escape from the
        // window: unhandled, it takes a fullscreen window back to windowed.
        // ⌘ chords pass, so ⌘T still opens a tab.
        if (!e.metaKey) e.stopPropagation();
        if (e.key === "Enter") e.currentTarget.blur();
        if (e.key === "Escape") {
          e.preventDefault();
          finish(null);
        }
      }}
      className="col-start-1 row-start-1 w-full min-w-0 bg-transparent text-foreground outline-none"
    />
    </span>
  );
}

let hostName: Promise<string> | null = null;

/// A machine as the Terminal submenus list it: this computer by its own name,
/// as its org's server list names it, and `serverName` until that is read.
export function useMachineLabel(): (server: ServerId) => string {
  const [host, setHost] = useState<string | null>(null);
  useEffect(() => {
    hostName ??= invoke<string>("machine_name", {}).catch(() => "");
    let live = true;
    void hostName.then((name) => live && setHost(name || null));
    return () => {
      live = false;
    };
  }, []);
  return (server) => (server === LOCAL && host ? host : serverName(server));
}

/// Machines a terminal can open at home on: this one and every connected
/// server. A cloud task's machine is reached through its task, never from here.
/// A terminal tab's name, with its task's title where it is a task's own held
/// in its bot's row, which also holds the bot's own.
function taskTerminalLabel(tab: TermTab, tasks: { sessionId: string; title: string }[] | undefined): string {
  if (!tab.session) return terminalLabel(tab);
  const title = tasks?.find((t) => t.sessionId === tab.session)?.title;
  return title ? `${terminalLabel(tab)} · ${title}` : terminalLabel(tab);
}

function useTerminalMachines(): ServerId[] {
  const servers = useServers();
  return [
    LOCAL,
    ...servers.filter((s) => (!s.cloud || s.cloudBot) && !s.via && s.status === "connected").map((s) => s.id),
  ];
}

/// The New task page's row: the page itself, then a terminal at the home
/// folder of any machine the reader picks from +, and browser pages. The
/// pages are the coming task's (`newTaskBrowser.ts`); Diff and Files have no
/// task to belong to yet.
export function NewTaskTabs({
  alignX = 0,
  afterToggle = false,
  onChange,
}: {
  alignX?: number;
  afterToggle?: boolean;
  /// The page or one of its terminals came on screen.
  onChange?: () => void;
}) {
  const machines = useTerminalMachines();
  const machineLabel = useMachineLabel();
  const { tabs, lit } = useTerminalTabs(NEW_TASK_ROW);
  const browser = useNewTaskBrowser();
  // The menu hands focus to a terminal as it closes; a browser pick keeps it
  // for the URL bar instead.
  const browserPicked = useRef(false);
  const pages = useBrowserTabs(browser.id) ?? [];
  const blanks = useBlankTabs(browser.id);
  const pending = blanks.active !== null;
  const open = (server: ServerId) => {
    lightNewTaskBrowser(false);
    openTerminal(NEW_TASK_ROW, newTerminal(NEW_TASK_ROW, server, true));
    onChange?.();
  };
  const showBrowser = () => {
    unlightTerminal(NEW_TASK_ROW);
    lightNewTaskBrowser(true);
    onChange?.();
  };
  const newTab = () => {
    if (!pending) setPendingTab(browser.id, true);
    showBrowser();
  };
  useHotkey("browser.newTab", newTab);
  const align = afterToggle
    ? { marginLeft: "calc(-0.25rem - 13px)", paddingLeft: "13px" }
    : {
        marginLeft:
          alignX > 0 ? `max(-0.25rem, calc(${alignX}px - 0.25rem - var(--tabs-lead)))` : "-0.25rem",
      };
  return (
    <div
      role="tablist"
      className="-mx-1 flex min-w-0 flex-1 items-center gap-0.5 self-stretch overflow-hidden pr-1 pl-[3px]"
      style={align}
      data-flush={alignX > 0 ? "" : undefined}
      data-after-toggle={afterToggle ? "" : undefined}
    >
      <ItemTab
        icon={<NewTaskIcon className="size-4 shrink-0 text-muted-foreground" />}
        label="New task"
        active={lit === null && !browser.lit}
        // The width a task's or bot's first tab takes, not its label's.
        strip
        onPick={() => {
          unlightTerminal(NEW_TASK_ROW);
          lightNewTaskBrowser(false);
          onChange?.();
        }}
      />
      {pages.map((page) => (
        <ItemTab
          key={`page:${page.id}`}
          icon={<Favicon tab={page} />}
          label={pageLabel(page, browser.id)}
          active={browser.lit && page.active && !pending}
          strip
          onPick={() => {
            leaveBlankTab(browser.id);
            void activateTab(browser.id, page.id);
            showBrowser();
          }}
          onClose={() => void closeTab(browser.id, page.id)}
        />
      ))}
      {blanks.ids.map((id) => (
        <ItemTab
          key={`blank:${id}`}
          icon={<GlobeFilledIcon className={MARK} />}
          label="New tab"
          active={browser.lit && blanks.active === id}
          strip
          onPick={() => {
            if (blanks.active !== id) {
              leaveBlankTab(browser.id);
              activateBlankTab(browser.id, id);
            }
            showBrowser();
          }}
          // Gone from the store too, or it would turn up as a tab of the task
          // sent from here.
          onClose={() => closeBlankTab(browser.id, id, false)}
        />
      ))}
      {tabs.map((t) => (
        <ItemTab
          key={t.key}
          icon={TERMINAL}
          label={terminalLabel(t)}
          machine={t.server !== LOCAL ? serverName(t.server) : undefined}
          active={lit === t.key && !browser.lit}
          fixed
          strip
          onPick={() => {
            lightNewTaskBrowser(false);
            lightTerminal(NEW_TASK_ROW, t.key);
            onChange?.();
          }}
          onClose={() => closeTerminal(NEW_TASK_ROW, t.key)}
        />
      ))}
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <button
            type="button"
            aria-label="Add a tab"
            className="flex size-7 shrink-0 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-foreground/5 hover:text-foreground"
          >
            <Plus className="size-3.5" />
          </button>
        </DropdownMenuTrigger>
        <DropdownMenuContent
          align="start"
          className="w-auto min-w-40"
          // Into the terminal just opened; handed back to +, a space reopens this.
          onCloseAutoFocus={(e) => {
            e.preventDefault();
            if (!browserPicked.current) focusTerminal(NEW_TASK_ROW);
            browserPicked.current = false;
          }}
        >
          <DropdownMenuItem
            onSelect={() => {
              browserPicked.current = true;
              newTab();
            }}
          >
            <GlobeFilledIcon className={MARK} />
            Browser
          </DropdownMenuItem>
          <DropdownMenuSub>
            <DropdownMenuSubTrigger>
              {TERMINAL}
              Terminal
            </DropdownMenuSubTrigger>
            <DropdownMenuSubContent className="min-w-40">
              {machines.map((server) => (
                <DropdownMenuItem key={server} onSelect={() => open(server)}>
                  <Server className="size-3.5 shrink-0 text-muted-foreground" />
                  {machineLabel(server)}
                </DropdownMenuItem>
              ))}
            </DropdownMenuSubContent>
          </DropdownMenuSub>
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}
