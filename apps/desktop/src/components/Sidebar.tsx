import { Cog6ToothIcon, FolderIcon, SignalSlashIcon, Square3Stack3DIcon } from "@heroicons/react/16/solid";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import {
  Archive,
  ArchiveRestore,
  Check,
  CheckCheck,
  Circle,
  CircleDashed,
  Ellipsis,
  GitBranchPlus,
  Link2,
  Unlink,
  Pin,
  Plus,
  Search,
  Trash2,
  Undo2,
} from "lucide-react";
import { SubtaskSpinner } from "@/components/SubtaskIcons";
import type { Kids } from "@/lib/crew";
import Orb from "@/components/Orb";
import BotAvatar, { faceOf } from "@/components/BotAvatar";
import { setFaceFinish, setGlossEyes, stepGlossGlow, useFaceFinish, useGlossEyes, useGlossGlow } from "@/lib/faceFinish";
import { TypingDots } from "@/components/chat/BotTranscript";
import { botAt, greetingOf, moveBot, previewLine, type BotEntry } from "@/lib/bots";

import PrStateIcon, { ChecksRunningIcon, prStateLabel } from "@/components/PrStateIcon";
import UpdateRow from "@/components/UpdateRow";
import { setRailSlot } from "@/components/RailPop";
import { IssuesIcon, NewBotIcon, NewTaskIcon, PullsIcon } from "@/components/icons/SidebarIcons";
import PanelLeftIcon from "@/components/icons/PanelLeftIcon";
import { Button } from "@/components/ui/button";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSub,
  ContextMenuSubContent,
  ContextMenuSubTrigger,
  ContextMenuTrigger,
} from "@/components/ui/context-menu";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import ShortcutKeys, { DigitKeys } from "@/components/ShortcutKeys";
import DotTrack from "@/components/DotTrack";
import { HAS_SWIPE, useSwipe } from "@/lib/swipe";
import { playSwipeTick } from "@/lib/tick";
import { Kbd } from "@/components/ui/kbd";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { draftTitle, type Draft } from "@/hooks/useDrafts";
import { useHoverPrefetch } from "@/hooks/useHoverPrefetch";
import { burstConfetti } from "@/lib/confetti";
import type { ManualCheck } from "@/hooks/useUpdater";
import { useDragReorder } from "@/hooks/useDragReorder";
import { startSessionDrag, type DropTarget } from "@/lib/dragSession";
import { basename, isToday, relativeTime } from "@/lib/format";
import { groupName, members, type SplitGroup } from "@/lib/groups";
import { sessionBranch } from "@/lib/pr";
import { checkoutsOf, groupProjects, keyOfPath, leadPath, soleServer } from "@/lib/projectGroups";
import { offlineLine, projectLabel, serverName, shownOffline, useServers } from "@/lib/servers";
import { LOCAL, serverOfPath } from "@/lib/transport";
import { useResizable } from "@/components/ResizeHandle";
import { useJumpDigit } from "@/lib/digitChords";
import type { ShortcutId } from "@/lib/shortcuts";
import { cn } from "@/lib/utils";
import type {
  Bot,
  BotPreview,
  PrMark,
  Project,
  SessionIndexItem,
  SessionStatus,
  UpdateStatus,
} from "@/types/events";

/// The sidebar's search field. Named so ⌘F can reach it from `App`: the chord
/// has to work with the sidebar collapsed, so it lives up there, and `autoFocus`
/// only covers the field being *mounted* by that same press.
export const SEARCH_INPUT_ID = "sidebar-search";

type SidebarProps = {
  // Already scoped to `projectFilter` and to `search` by the caller, so the list
  // and the ⌘⇧↑/↓ walk step through exactly the same rows.
  items: SessionIndexItem[];
  /// The Bots section: every bot with its ongoing chat, if it has one.
  bots?: BotEntry[];
  /// The bot whose first chat the empty composer is aimed at: open, though it
  /// has no chat session yet for `selectedSessionId` to name.
  newBotId?: string;
  onOpenBot?: (bot: Bot) => void;
  onDeleteBot?: (bot: Bot) => void;
  onEditBot?: (bot: Bot) => void;
  onNewBot?: () => void;
  // The live search query. Owned by the caller, because the list it narrows is
  // the caller's — the ⌘⇧↑/↓ walk reads the same array, and a query kept in here
  // would leave the shortcut stepping rows the sidebar no longer draws.
  search: string;
  onSearchChange: (query: string) => void;
  /// Whether the search row is drawn as an input rather than as its button.
  /// Apart from the query itself, since an empty input and the button look the
  /// same and this is only about where the caret is — and owned by the caller
  /// because ⌘F has to open it from a *collapsed* sidebar, which is not
  /// mounted.
  searchOpen: boolean;
  onSearchOpenChange: (open: boolean) => void;
  // The live status of every session the app has heard about this run. Wins over
  // the item's own field, which is only as fresh as the last list fetch.
  statusBySession: Record<string, SessionStatus>;
  /// Sessions working again with replies still unread; a bot row keeps its count.
  unreadWorking: ReadonlySet<string>;
  // Sessions standing still behind a permission request or a question. Kept
  // apart from `statusBySession` rather than folded into it: the backend's
  // status machine still reads these as `in_progress`, and it is right to —
  // the turn is open, it is only the agent that has stopped.
  askingSessions: Set<string>;
  /// Each session's hidden subtasks, which have no row here, for the spinner
  /// that says the session is waiting on one at work.
  subtasks?: ReadonlyMap<string, Kids>;
  /// The pull request this session's branch is marked with — open, draft or
  /// merged — or nothing. A lookup rather than a field on the item, because
  /// pull requests are read per repo and the index knows nothing about them.
  prFor: (repoPath: string, branch: string | null) => PrMark | undefined;
  selectedSessionId: string | null;
  collapsed: boolean;
  onSelect: (sessionId: string) => void;
  /// See `SessionRow`'s own.
  /// The split groups of the active space, drawn as runs of their own ahead
  /// of everything else. Each holds only sessions in `items`.
  groups: SplitGroup[];
  /// A row dropped on the transcript column: `anchor` is the session it landed
  /// beside. Unused in the settled list, where nothing is dragged.
  onDropSession: (target: DropTarget, dropped: string) => void;
  /// The reader has made a group at some point, so the drag needs no teaching.
  splitLearned: boolean;
  onNewSession: () => void;
  /// Opens the issues page in the main column. It is not a session, so it does
  /// not move the selection — coming back from it lands on the session that was
  /// open before.
  onOpenIssues: () => void;
  /// The issues page is the thing on screen, so the row draws as the current
  /// one. Read here rather than derived from the selection, which the page
  /// deliberately leaves alone.
  issuesOpen: boolean;
  /// Opens the pull requests page, the issues page's way.
  onOpenPulls: () => void;
  pullsOpen: boolean;
  /// Saved tasks not yet started, scoped by the caller like `items`. Drawn in
  /// the drafts view alone, grouped under their projects.
  drafts: Draft[];
  /// The list shows drafts in place of sessions — a view of its own, like
  /// settled, rather than rows mixed into the live list.
  draftsShown: boolean;
  onToggleDrafts: () => void;
  /// The draft the new-task composer is showing, lit like a selected row.
  openDraftId: string | null;
  onOpenDraft: (id: string) => void;
  onDeleteDraft: (id: string) => void;
  onSetFlags: (
    sessionId: string,
    flags: { archived?: boolean; pinned?: boolean; aside?: boolean },
  ) => Promise<void>;
  onFork: (sessionId: string, worktree: boolean) => Promise<void>;
  onDelete: (sessionId: string) => Promise<void>;
  onDetach: (sessionId: string) => Promise<void>;
  /// Hands a task to a bot on its own server (#1395): it leaves this list for
  /// the bot's Tasks.
  onAttach?: (sessionId: string, bot: Bot) => Promise<void>;
  /// Puts the unread mark back on a session the reader has already read, so it
  /// rejoins the Completed run.
  onMarkUnread: (sessionId: string) => void;
  /// Which side the rows handed down are from — the side the index was read
  /// for, never the side the toggle was last pressed to. The two differ for the
  /// length of a fetch, and drawing this list by the other one's rules re-keys
  /// almost every row into a run that did not exist: see `archivedShown` in
  /// [`useSessions`].
  archivedShown: boolean;
  /// What the toggle has been set *to*, which moves on the press where
  /// `archivedShown` waits for the read that follows it.
  ///
  /// The toggle's own glyph and label are the only things that read it, and
  /// they have to: the list cannot move until its rows arrive, so with the
  /// control waiting too a press changed nothing on screen for the length of a
  /// fetch and a 499-row mount, which reads as a press that did not register.
  /// Anything else reading it is the remount `archivedShown` exists to avoid.
  archivedRequested: boolean;
  onToggleArchived: () => void;
  /// Already narrowed to the active space by the caller, like `items` — so
  /// everything below reads one list and the filter, the headings and the rows
  /// cannot disagree about which projects exist.
  projects: Project[];
  /// `null` is every project, whatever space it is filed under.
  space: string | null;
  /// Every space there is, for the rail's own switcher: the titlebar's sits
  /// over the sidebar's end, which the rail puts under the traffic lights.
  spaces: string[];
  onSpaceChange: (space: string | null) => void;
  // `null` is every project, and it is the entry the filter opens on.
  projectFilter: string | null;
  onProjectFilterChange: (path: string | null) => void;
  /// Steps the filter one entry, wrapping; a horizontal swipe over the sidebar
  /// calls it once per swipe.
  onStepProjectFilter: (delta: -1 | 1) => void;
  /// Starts a new task with the composer's project picker already on this
  /// project — the only thing a project heading can offer, since the picker is
  /// hidden once a session exists.
  onNewSessionInProject: (projectPath: string) => void;
  updateStatus: UpdateStatus | null;
  // Any session mid-turn on this machine, not just the open one — installing relaunches the
  // whole app.
  updateBlocked: boolean;
  updateManual: ManualCheck;
  onInstallUpdate: () => void;
  /// The rail draws Settings at its foot, since the titlebar gear sits over
  /// the sidebar's end and the rail has no end clear of the traffic lights.
  onOpenSettings: () => void;
};

/// One drawn row: the session, how deep it sits, and the flags its connector
/// rails are drawn from.
type SessionListRow = {
  item: SessionIndexItem;
  /// Levels below the top. 0 is a root and draws no connector at all.
  depth: number;
  /// One entry per level *above* this row, saying whether that level's rail
  /// carries on below it. The last entry is this row's own parent — false there
  /// closes the line at the elbow, so a rail never runs on into an unrelated
  /// session.
  guides: boolean[];
  /// This row opens a rail of its own for the rows under it.
  opens: boolean;
};

/// The order the list is drawn in, with a session spawned by an agent sitting
/// directly under the one that spawned it — and the depth and guide flags each
/// row's rails are drawn from.
///
/// Order and rails come out of this one walk on purpose. Computing the rails
/// separately would let the shape drawn down the left edge disagree with the
/// order the rows are actually in, and a rail pointing at the wrong row says
/// something false about who spawned what.
///
/// A child whose parent is not in `items` is drawn at the top level rather than
/// hidden. That is the ordinary case, not an edge one: the parent may be
/// archived, filtered to another project, or deleted outright, and a row that
/// vanished with it would be unreachable — so it draws as a root, with no rail
/// reaching for a parent that isn't there.
///
/// Depth is drawn rather than flattened: the cap allows a spawned session to
/// spawn, so a grandchild exists, and it hangs off its own parent's rail while
/// that parent still hangs off the root's.
export function sessionRows(items: SessionIndexItem[]): SessionListRow[] {
  const byRecency = (a: SessionIndexItem, b: SessionIndexItem) =>
    Date.parse(b.modified) - Date.parse(a.modified);

  const present = new Set(items.map((i) => i.sessionId));
  const parentOf = (i: SessionIndexItem) =>
    i.parentSessionId && present.has(i.parentSessionId) ? i.parentSessionId : null;

  const children = new Map<string, SessionIndexItem[]>();
  for (const item of items) {
    const parent = parentOf(item);
    if (!parent) continue;
    const group = children.get(parent);
    if (group) group.push(item);
    else children.set(parent, [item]);
  }

  // Depth-first rather than one pass over roots and their direct children: the
  // depth cap allows a spawned session to spawn, so a grandchild exists, and a
  // single pass emitted neither it nor anything below it — the row simply
  // vanished from the sidebar. Pinned by a test.
  const rows: SessionListRow[] = [];
  const seen = new Set<string>();

  const walk = (item: SessionIndexItem, depth: number, guides: boolean[]) => {
    if (seen.has(item.sessionId)) return;
    seen.add(item.sessionId);
    const row: SessionListRow = { item, depth, guides, opens: false };
    rows.push(row);

    // Filtered before the walk, not during it: the last *drawn* child is what
    // closes the rail, and a cycle can leave a listed child already emitted
    // elsewhere — counting it would run the rail on past the row it ends at.
    const kids = (children.get(item.sessionId) ?? [])
      .filter((child) => !seen.has(child.sessionId))
      .sort(byRecency);
    const before = rows.length;
    kids.forEach((child, i) => {
      walk(child, depth + 1, [...guides, i < kids.length - 1]);
    });
    row.opens = rows.length > before;
  };

  for (const root of [...items].filter((i) => !parentOf(i)).sort(byRecency)) {
    walk(root, 0, []);
  }

  // A cycle in the index reaches no root, so its rows are still unemitted here.
  // Appended rather than dropped: the sidebar losing a session is worse than
  // drawing a strange order, and `seen` is what stops the walk itself hanging.
  for (const stranded of [...items].sort(byRecency)) {
    walk(stranded, 0, []);
  }

  return rows;
}

/// One run of rows drawn under a single heading, in the order the sidebar draws
/// them.
///
/// Pinned is a kind of its own rather than another path, because it is the one
/// group that spans projects — a path on it could only be a lie or a null, and
/// either leaves the render guessing which sort of group it is holding.
type SessionGroup =
  | { kind: "pinned"; rows: SessionListRow[] }
  | { kind: "group"; id: number; rows: SessionListRow[] }
  | { kind: "project"; projectPath: string; rows: SessionListRow[] }
  | { kind: "stage"; state: SessionState; rows: SessionListRow[] };

/// What a run of rows is waiting on, strongest first.
///
/// Read off the same pair the sidebar rail and the dock badge already draw from
/// — a session held behind a permission card or a question is `asking` even
/// though the backend still reports it `in_progress`, and it is right to: the
/// turn is open, it is only the agent that has stopped.
/// A session mid-turn is deliberately not a state of its own. It is already
/// saying so on its own row — the working indicator sits where the timestamp
/// would be — and a run of its own moved a row twice for one piece of work,
/// out on send and back on the turn ending.
/// The PR stages read the sidebar's own marks, so they cost no `gh` call. An
/// An open PR — ready to merge or not — is one stage, whether a turn is running
/// or idle; one whose checks are still running sits near the bottom: nothing is
/// asked of the reader until CI answers, and a merged one under that, its work
/// landed, unread or working alike. `aside` is the reader's own "not now",
/// and it sits under everything else.
type SessionState =
  | "asking"
  | "unreadPr"
  | "completed"
  | "pr"
  | "idle"
  | "checks"
  | "merged"
  | "aside";

/// Strongest first, which is also the order the runs are drawn in.
const SESSION_STATES: SessionState[] = [
  "asking",
  "completed",
  "idle",
  "unreadPr",
  "pr",
  "checks",
  "merged",
  "aside",
];

/// Stages whose single-row runs may share a break, each in drawn order.
const SHARED_BREAKS: SessionState[][] = [
  ["asking", "completed"],
  ["unreadPr", "pr", "checks", "merged"],
];

/// Three untouched days set a session aside without being asked.
const ASIDE_AFTER_MS = 3 * 24 * 60 * 60 * 1000;

/// Untouched long enough to count as set aside. Unsetting restamps
/// `modified`, which is what lets an old one come back.
// ponytail: read against the clock at render, so a row crosses the line on
// the next re-render rather than on the minute; a timer if that ever shows.
const stale = (item: SessionIndexItem) =>
  Date.now() - Date.parse(item.modified) > ASIDE_AFTER_MS;

/// The rows drawn in their project's aside run, and everything else.
///
/// Judged per row, so a child can go on its own. A row the reader set aside
/// goes whatever its children are doing — the settle rule, where a parent
/// leaves and its children stay. A stale row stays while anything below it is
/// still moving, since that work hangs off it.
function splitAside(
  items: SessionIndexItem[],
): [aside: SessionIndexItem[], rest: SessionIndexItem[]] {
  const kids = new Map<string, SessionIndexItem[]>();
  for (const item of items) {
    if (!item.parentSessionId) continue;
    const held = kids.get(item.parentSessionId);
    if (held) held.push(item);
    else kids.set(item.parentSessionId, [item]);
  }

  // Whether anything in this subtree is fresh and not set aside. Asked past a
  // set-aside child, so a grandchild still working keeps its grandparent up.
  // Seeded false before the children are asked, so a cycle in the index
  // answers rather than recursing forever.
  const memo = new Map<string, boolean>();
  const moving = (item: SessionIndexItem): boolean => {
    const known = memo.get(item.sessionId);
    if (known !== undefined) return known;
    memo.set(item.sessionId, false);
    const v =
      (!item.aside && !stale(item)) ||
      (kids.get(item.sessionId) ?? []).some(moving);
    memo.set(item.sessionId, v);
    return v;
  };

  const aside: SessionIndexItem[] = [];
  const rest: SessionIndexItem[] = [];
  for (const item of items) (!item.aside && moving(item) ? rest : aside).push(item);
  return [aside, rest];
}

/// How many rows a project needs before it is split at all.
const STATE_SPLIT_MIN = 3;

/// Nests filed into one run per state, the way the live list splits; shared
/// with the bot Tasks tab so both lists break alike. Draw in your own state
/// order, a `h-4 shrink-0` break between runs.
export function stageRuns<S, R>(
  nests: R[][],
  stateOf: (nest: R[]) => S,
  sharedBreaks: S[][],
): Map<S, R[]> {
  const byState = new Map<S, R[]>();
  const file = (state: S, rows: R[]) => byState.set(state, [...(byState.get(state) ?? []), ...rows]);
  // A short list draws as one run. The split earns its break by making a long
  // list quicker to scan, and there is nothing to scan in two rows.
  const flat = nests.flat();
  if (flat.length < STATE_SPLIT_MIN) {
    if (flat.length) file(stateOf(flat), flat);
    return byState;
  }
  for (const nest of nests) file(stateOf(nest), nest);
  // A run of one row between two breaks reads as a heading rather than as a
  // row. So neighbouring single-row stages in one family share a break: the
  // row's own mark — yellow, green, the PR glyph, the checks spinner — tells
  // them apart. A stage with nothing in it is skipped, since on screen its
  // neighbours touch.
  for (const family of sharedBreaks) {
    let into: R[] | undefined;
    for (const state of family) {
      const rows = byState.get(state);
      if (!rows) continue;
      if (rows.length > 1) into = undefined;
      else if (into) {
        into.push(...rows);
        byState.delete(state);
      } else into = rows;
    }
  }
  return byState;
}

/// How many settled rows the window opens by, and opens by again at each edge.
const SETTLED_STEP = 40;

/// What the app has heard about every session this run.
///
/// Optional throughout, and its absence is not a default so much as a different
/// question: the settled list asks "what did I finish", where these runs answer
/// "what is happening now". So it passes none, every row comes back `idle`, and
/// the grouping collapses to the one run per project it replaced.
export type LiveSessions = {
  statusBySession: Record<string, SessionStatus>;
  asking: Set<string>;
  prFor?: (repoPath: string, branch: string | null) => PrMark | undefined;
};

/// Live status wins over the item's own field, which is only as fresh as the
/// last list fetch — but that field is what carries a `completed` across a
/// restart, where the live map is empty.
function sessionState(
  item: SessionIndexItem,
  live?: LiveSessions,
): SessionState {
  if (!live) return "idle";
  if (live.asking.has(item.sessionId)) return "asking";
  const mark = live.prFor?.(item.projectPath, sessionBranch(item));
  const open = mark?.state === "OPEN" ? mark : undefined;
  // A merged PR holds its session whatever the turn says: an unread answer or
  // follow-up work there is minor work on something already landed.
  if (!open && mark?.state === "MERGED") return "merged";
  const status = live.statusBySession[item.sessionId] ?? item.status;
  if (status === "completed") return open ? "unreadPr" : "completed";
  if (!open) return "idle";
  return open.checksState === "RUNNING" ? "checks" : "pr";
}

/// The items that draw in the Pinned group, and everything else.
///
/// A session is pinned-side when it *or an ancestor* is pinned, so a pinned
/// session's children follow it out of its project's run — leaving them behind
/// would split one nest across two headings and draw children under a parent
/// that isn't there.
///
/// What falls out of that rule: the rest is closed under parentage, since
/// nothing with a pinned ancestor can stay in it. So both halves hold whole
/// nests, and [`sessionRows`] draws each half's own roots at depth 0 — a pinned
/// child whose parent stayed behind reaches the Pinned group as a root, with no
/// rail reaching for a row drawn somewhere else entirely.
function splitPinned(
  items: SessionIndexItem[],
): [pinned: SessionIndexItem[], rest: SessionIndexItem[]] {
  const byId = new Map(items.map((i) => [i.sessionId, i]));

  const underPin = (item: SessionIndexItem) => {
    // The reader's own "not now" outranks a pin it only inherits.
    if (item.aside) return false;
    // Guarded like the walk itself: a cycle in the index has to cost a strange
    // grouping, never a hung sidebar.
    const seen = new Set<string>();
    let at: SessionIndexItem | undefined = item;
    while (at && !seen.has(at.sessionId)) {
      if (at.pinned) return true;
      seen.add(at.sessionId);
      at = at.parentSessionId ? byId.get(at.parentSessionId) : undefined;
    }
    return false;
  };

  const pinned: SessionIndexItem[] = [];
  const rest: SessionIndexItem[] = [];
  for (const item of items) (underPin(item) ? pinned : rest).push(item);
  return [pinned, rest];
}

/// [`sessionRows`] gathered into stages — or, in the settled list, under each
/// project — with the reader's own pins led out into a group of their own.
///
/// **Pinned leads, whatever the project order says.** It is the one group built
/// by hand, and a pick that sorted in with the rest would be no easier to find
/// than the rows it was made out of. It spans projects besides, so there is no
/// place in that order for it to take. A pinned session draws there and nowhere
/// else — drawn twice, the reader has to work out which copy is the one they
/// pinned.
///
/// A project filter needs nothing here: the caller narrows `items` before this
/// sees them, so the Pinned group holds that project's pins alone and opens no
/// group at all when it holds none.
///
/// **The live list is one run per [`SessionState`], in that order, across every
/// project and under no heading** — the break between runs is the whole signal.
/// Rows inside a run stay newest-first, and a nest stays whole under its root.
export function sessionGroups(
  items: SessionIndexItem[],
  projects: Project[] = [],
  live?: LiveSessions,
  settled = false,
  splits: SplitGroup[] = [],
): SessionGroup[] {
  // A split group is drawn as its own run, in grid order, and its members
  // nowhere else — not under their project, not under Pinned. Rows only, no
  // rails: a member's children stay under the project, since dragging a parent
  // into a grid did not open its children there. Pulled out first, so a pinned
  // member draws in its group rather than twice.
  const byId = new Map(items.map((i) => [i.sessionId, i]));
  const inSplit = new Set(splits.flatMap((g) => members(g)));
  const splitRuns: SessionGroup[] = splits.flatMap((g) => {
    const rows = members(g)
      .map((id) => byId.get(id))
      .filter((i): i is SessionIndexItem => Boolean(i))
      .map((item) => ({ item, depth: 0, guides: [], opens: false }));
    return rows.length ? [{ kind: "group" as const, id: g.id, rows }] : [];
  });
  const ungrouped = items.filter((i) => !inSplit.has(i.sessionId));

  // A pin is what the reader keeps in reach while they work, so it says nothing
  // in a history — every row there is already done with. Settled draws its pins
  // under their own projects like any other row.
  const [pinned, rest] = settled ? [[], ungrouped] : splitPinned(ungrouped);

  // The settled list is a history, so nothing in it is set aside. Split
  // before the walk, so an aside child whose parent stayed is drawn as a root
  // in its own run rather than reaching for a rail that isn't there.
  const [asideItems, activeItems] = live ? splitAside(rest) : [[], rest];

  // Every subtree the walk emits opens with its own root, so a depth-0 row is
  // where one nest ends and the next begins.
  const nestsOf = (list: SessionIndexItem[]) => {
    const nests: SessionListRow[][] = [];
    for (const row of sessionRows(list)) {
      if (row.depth === 0 || nests.length === 0) nests.push([]);
      nests[nests.length - 1].push(row);
    }
    return nests;
  };

  // A nest takes the strongest state anything in it holds, so a child blocked on
  // a question carries its parent up with it. Ranking on the root alone would
  // leave the run that says "these want you" silent about the only session in it
  // that does.
  const nestState = (nest: SessionListRow[]) =>
    SESSION_STATES[
      Math.min(
        ...nest.map((row) => SESSION_STATES.indexOf(sessionState(row.item, live))),
      )
    ];

  const pinnedRows = sessionRows(pinned);
  const lead: SessionGroup[] = [
    ...splitRuns,
    ...(pinnedRows.length ? [{ kind: "pinned" as const, rows: pinnedRows }] : []),
  ];

  // The settled list is a history, so it keeps one run per project under its
  // heading — the question asked of it is "what did I finish in this repo".
  if (!live) return [...lead, ...projectRuns(nestsOf(rest), projects)];

  // The live list is stages on top, workspace-wide. Split per project, the
  // answer to "what wants me" was scattered under every heading, and past three
  // rows nobody could read it. Rows inside a stage stay newest-first.
  const byState = stageRuns(nestsOf(activeItems), nestState, SHARED_BREAKS);
  const aside = nestsOf(asideItems).flat();
  if (aside.length) byState.set("aside", aside);

  return [
    ...lead,
    ...SESSION_STATES.flatMap((state) => {
      const rows = byState.get(state);
      return rows ? [{ kind: "stage" as const, state, rows }] : [];
    }),
  ];
}

/// The settled list's runs: one per project, under its heading.
///
/// **Order is the project list's own**, not the recency of the sessions inside
/// it, so headings the eye has learned the position of hold still. A project no
/// longer attached goes after the attached ones in first-appearance order —
/// not one shared sentinel, which would let two unattached projects interleave.
///
/// Grouped on the root rather than on the row: a spawned session hangs off its
/// parent wherever its own `projectPath` points, and splitting one nest across
/// two headings would draw a child under a parent that isn't there.
function projectRuns(nests: SessionListRow[][], projects: Project[]): SessionGroup[] {
  const byPath = new Map<string, SessionListRow[]>();
  for (const nest of nests) {
    const path = leadPath(projects, nest[0].item.projectPath);
    byPath.set(path, [...(byPath.get(path) ?? []), ...nest]);
  }
  const seen = new Map([...byPath.keys()].map((path, i) => [path, i]));
  const rank = new Map(projects.map((p, i) => [p.path, i]));
  const place = (path: string) => rank.get(path) ?? projects.length + seen.get(path)!;
  return [...byPath]
    .sort(([a], [b]) => place(a) - place(b))
    .map(([projectPath, rows]) => ({ kind: "project" as const, projectPath, rows }));
}

/// The order alone, for callers that only step through it.
///
/// Exported because the ⌘⇧↑/↓ shortcut walks the same sequence, and a second
/// comparator would let the two disagree about which row is "next" — worse when
/// the sidebar is collapsed and nothing on screen shows the order being walked.
/// Grouped for the same reason: the shortcut has to step past a heading the way
/// the eye does, so it takes the same project list the headings are ordered by —
/// and it steps the pins first, because that is where the eye starts too. Live
/// status rides along for the same reason: a session that just finished moves
/// into its own run on screen, and a walk reading it where it used to be would
/// step past the row the reader is looking at.
export function sortSessions(
  items: SessionIndexItem[],
  projects: Project[] = [],
  live?: LiveSessions,
  settled = false,
  splits: SplitGroup[] = [],
): SessionIndexItem[] {
  return sessionGroups(items, projects, live, settled, splits).flatMap((group) =>
    group.rows.map((row) => row.item),
  );
}

/// A project's drafts, drawn as one run of their own.
type DraftRun = { kind: "drafts"; projectPath: string; drafts: Draft[] };

/// The session runs with each project's drafts placed as the first run under
/// it — where the session will sit once it starts. A project holding drafts
/// and no sessions gets a run of its own at its place in the project order,
/// and an unattached one goes last.
///
/// Apart from [`sessionGroups`] so the ⌘⇧↑/↓ walk, which reads that, steps
/// sessions alone: a draft opens the composer, not a transcript.
export function placeDrafts(
  groups: SessionGroup[],
  drafts: Draft[],
  projects: Project[] = [],
): (SessionGroup | DraftRun)[] {
  const byPath = new Map<string, Draft[]>();
  for (const draft of [...drafts].sort((a, b) => b.created.localeCompare(a.created))) {
    const path = leadPath(projects, draft.projectPath);
    byPath.set(path, [...(byPath.get(path) ?? []), draft]);
  }
  const rank = (path: string) => {
    const i = projects.findIndex((p) => p.path === path);
    return i < 0 ? Infinity : i;
  };
  const run = (projectPath: string): DraftRun => ({
    kind: "drafts",
    projectPath,
    drafts: byPath.get(projectPath)!,
  });

  const withSessions = new Set(
    groups.flatMap((g) => (g.kind === "project" ? [g.projectPath] : [])),
  );
  const alone = [...byPath.keys()]
    .filter((path) => !withSessions.has(path))
    .sort((a, b) => rank(a) - rank(b));
  const placed = new Set<string>();
  const out: (SessionGroup | DraftRun)[] = [];
  for (const group of groups) {
    if (group.kind === "project") {
      while (alone.length && rank(alone[0]) < rank(group.projectPath)) {
        out.push(run(alone.shift()!));
      }
      if (byPath.has(group.projectPath) && !placed.has(group.projectPath)) {
        placed.add(group.projectPath);
        out.push(run(group.projectPath));
      }
    }
    out.push(group);
  }
  return [...out, ...alone.map(run)];
}

/// That same order one run per step, for the chord that walks runs rather than
/// rows: a split group, Pinned, a stage, or a settled project.
export function sessionUnits(
  items: SessionIndexItem[],
  projects: Project[] = [],
  live?: LiveSessions,
  settled = false,
  splits: SplitGroup[] = [],
): SessionIndexItem[][] {
  return sessionGroups(items, projects, live, settled, splits).map((group) =>
    group.rows.map((row) => row.item),
  );
}

/// The rows a query leaves on screen, matched on `title` alone.
///
/// Applied *before* grouping, so a heading only draws where a group still holds
/// a row, and before `sortSessions` flattens the result, so ⌘⇧↑/↓ steps exactly
/// the rows drawn.
///
/// That ordering is what settles the pins too, and it needs no code of its own:
/// [`splitPinned`] sees the narrowed list, so a pin that matches stays in the
/// Pinned group and one that doesn't goes with every other row that didn't
/// match. Moving a matching pin down into its project's run would say the pin
/// had been dropped, and which rows the reader chose is the one thing that
/// group exists to say.
///
/// Substring and case-insensitive, deliberately no more than that. Fuzzy
/// matching ranks, and a ranked list cannot stay in the recency order the rails
/// are drawn from — a child would sit under whatever scored above it rather
/// than under its parent. The titles here are one line of the reader's own
/// words, so a substring finds them.
///
/// A blank query hands the same array back, identity included, so the memo over
/// this holds while nothing is being searched for.
///
/// Narrows what is already on screen: the caller passes the list `projectFilter`
/// and the active/settled split have already scoped, and search never reaches
/// past either.
export function filterSessions(
  items: SessionIndexItem[],
  query: string,
): SessionIndexItem[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return items;
  return items.filter((item) => item.title.toLowerCase().includes(needle));
}

/// Whether a row has a parent to detach from, judged the same way
/// [`sessionRows`] places it — a parent that isn't on screen means the row is
/// drawn at the top level, so the menu item can never offer to cut a link the
/// list doesn't draw.
export function isNested(item: SessionIndexItem, items: SessionIndexItem[]): boolean {
  return Boolean(
    item.parentSessionId && items.some((i) => i.sessionId === item.parentSessionId),
  );
}

/// A bot a row can be handed to, and its machine where that is not the row's.
export type AttachTarget = { bot: Bot; where: string | null };

/// The bots a row can be handed to: every bot with a chat to hang it under,
/// which its server refuses without, on any server. A bot on another machine
/// collects the task's reports from there, so the attach is refused where that
/// machine cannot reach the row's, and says so. The row's own server's come
/// first. None for a settled row or a bot's own chat; a bot's tasks never
/// reach the sidebar.
export function attachTargets(bots: readonly BotEntry[], item: SessionIndexItem): AttachTarget[] {
  if (item.archived || botAt(bots.map((b) => b.bot), item.cwd)) return [];
  const server = serverOfPath(item.cwd);
  const targets = bots
    .filter((b) => b.session)
    .map((b) => {
      const at = serverOfPath(b.bot.path);
      return { bot: b.bot, where: at === server ? null : serverName(at) };
    });
  return [...targets.filter((t) => !t.where), ...targets.filter((t) => t.where)];
}

/// Sidebar toggle. Lives outside `Sidebar` because a collapsed sidebar renders
/// nothing at all — the button has to survive its own pane disappearing, so the
/// app header owns it and its y position never moves.
export function SidebarToggle({ onToggle, className }: { onToggle: () => void; className?: string }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        {/* Held back at rest — it's chrome, not content — and brought to full
            strength under the cursor. */}
        <Button
          variant="ghost"
          size="icon-sm"
          onClick={onToggle}
          aria-label="Toggle sidebar"
          // The chat tab's mark colour, open or shut: the pane itself says
          // which, and a strength flip read backwards on a sidebar kept open.
          className={cn("text-muted-foreground transition-colors hover:text-foreground", className)}
        >
          <PanelLeftIcon className="size-4.5" />
        </Button>
      </TooltipTrigger>
      <TooltipContent side="right">
        Toggle Sidebar
        <ShortcutKeys ids={["sidebar.toggle"]} />
      </TooltipContent>
    </Tooltip>
  );
}

/// Opens the settings page.
///
/// In the titlebar beside the space switcher: settings are app-wide, and every
/// control in the sidebar scopes the list under it.
export function SettingsButton({ onOpen }: { onOpen: () => void }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          variant="ghost"
          size="icon-sm"
          onClick={onOpen}
          aria-label="Settings"
          className="text-muted-foreground transition-colors hover:text-foreground"
        >
          <Cog6ToothIcon className="size-4" />
        </Button>
      </TooltipTrigger>
      <TooltipContent side="right">
        Settings
        <ShortcutKeys ids={["settings"]} />
      </TooltipContent>
    </Tooltip>
  );
}

/// Every space there is, as the switcher walks them. "All" is an entry rather
/// than a special case, so the click and the dots read one list and cannot
/// disagree about what comes next.
function spaceEntries(spaces: string[]): (string | null)[] {
  return [null, ...spaces];
}

/// Which space the whole sidebar is scoped to.
///
/// A switch narrows what is *drawn* and nothing else: every session in every
/// space carries on running, and one that finishes elsewhere simply says
/// nothing until the reader comes back to it. That is the whole feature — the
/// point is a screen somebody else can look at, not a second app.
///
/// Shaped like the project filter below it: the name over a dot track, a click
/// steps to the next one. Two controls scoping the same list should not be two
/// different kinds of control, and the dots say how many spaces there are,
/// which the chevron never did. This sits in the titlebar strip, one line high,
/// where the project filter has a whole band to aim at.
///
/// Switching only. Making a space and filing projects into it live in Settings,
/// since both are things done once and neither belongs in the strip a reader
/// passes through twenty times a day.
///
/// Until the first space exists there is nothing to switch between, so the cycle
/// carries one more entry — New space — which opens that tab's name field on
/// landing. A ＋ standing in the strip for good is a permanent offer to somebody
/// who may never want a space, where an entry is only ever met by a reader who
/// stepped onto it. It drops out the moment a space exists, so ordinary
/// switching can never land on it.
export function SpaceSwitcher({
  spaces,
  value,
  naming,
  onChange,
  onNew,
}: {
  spaces: string[];
  value: string | null;
  /// Whether the name field is up. This is what lights the New space entry:
  /// held here rather than as a click of its own, so cancelling the dialog puts
  /// the switcher back on All Spaces with no state to unwind.
  naming: boolean;
  onChange: (space: string | null) => void;
  onNew: () => void;
}) {
  const offersNew = spaces.length === 0;
  // Two entries with nothing to name yet — the second's label is the only thing
  // that makes it New space rather than a space.
  const entries = offersNew ? [null, null] : spaceEntries(spaces);

  // A space removed elsewhere leaves its name behind in the stored pick, and the
  // dot track needs a real index. All is the fallback `activeSpace` already makes.
  const found = entries.indexOf(value);
  const activeIndex = offersNew ? (naming ? 1 : 0) : found === -1 ? 0 : found;

  const label = (i: number) =>
    offersNew && i === 1 ? "New space" : (entries[i] ?? "All Spaces");

  // Wraps: a click has no direction and no dot to slide, so a dead end at the
  // last space would just look broken. With nothing made yet there is only the
  // one place to go, and the dialog covers the strip once it opens.
  const menu = useHoverMenu();
  const cycle = () => {
    menu.clicked();
    if (offersNew) return onNew();
    onChange(entries[(activeIndex + 1) % entries.length]);
  };

  const face = (
    // No tooltip, unlike the two icon buttons beside it: this one draws its
    // answer in words, so one would only repeat the label. Unselectable because
    // the name is the target's face, not prose.
    <div
      role="button"
      tabIndex={0}
      onClick={cycle}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          cycle();
        }
      }}
      className="group/spaces relative flex cursor-pointer items-center px-1.5 select-none focus-visible:outline-none"
    >
      {/* Every name in one grid cell, all but the current one hidden, so the
          box is as wide as the **longest** name and never a pixel wider.
          That is what makes stepping through smooth: a box that hugs the
          current name resized on every switch, sliding the two icon buttons
          beside it and jumping the dots out from under the word. A fixed width
          fixed that and cost more — it left the name adrift in the middle of
          the strip, since the widest name is usually far short of it. */}
      <span className="grid max-w-28 text-ui">
        {entries.map((_, i) => (
          <span
            key={i}
            aria-hidden={i !== activeIndex}
            className={cn(
              "col-start-1 row-start-1 truncate text-center text-muted-foreground transition-colors group-hover/spaces:text-foreground",
              i !== activeIndex && "invisible",
            )}
          >
            {/* "All Spaces", not "All", to match the project filter's own
                first entry — and it is the longest label a one-space app has,
                which is what stops the box being narrower than the word beside
                it. */}
            {label(i)}
          </span>
        ))}
      </span>
      {/* Out of flow, so the name lines up with what sits beside it; the
          dots hang under it, shown on hover. */}
      <div className="pointer-events-none absolute top-full left-1/2 -translate-x-1/2">
        <DotTrack
          count={entries.length}
          activeIndex={activeIndex}
          className="opacity-0 transition-opacity duration-150 group-hover/spaces:opacity-100"
        />
      </div>
    </div>
  );

  // Nothing to list before the first space, where the click is New space, nor
  // while a few clicks reach every one.
  if (offersNew || spaces.length < SPACE_MENU_FROM) return face;

  // A click steps and resting opens the list, as the project filter does.
  return (
    <DropdownMenu {...menu.root}>
      <DropdownMenuTrigger asChild {...menu.trigger}>
        {face}
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="min-w-52" {...menu.content}>
        <SpaceList spaces={spaces} space={value} onChange={onChange} />
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/// The spaces as a picked-from list, All first, for both switchers' menus.
function SpaceList({
  spaces,
  space,
  onChange,
}: {
  spaces: string[];
  space: string | null;
  onChange: (space: string | null) => void;
}) {
  return (
    // Radix radio values are strings, so All rides on the empty one, as in
    // the project filter's list.
    <DropdownMenuRadioGroup value={space ?? ""} onValueChange={(next) => onChange(next === "" ? null : next)}>
      {spaceEntries(spaces).map((entry) => (
        <DropdownMenuRadioItem key={entry ?? ""} value={entry ?? ""} className="text-ui">
          <span className="truncate">{entry ?? "All Spaces"}</span>
        </DropdownMenuRadioItem>
      ))}
    </DropdownMenuRadioGroup>
  );
}

/// What the dev badge says for a given branch.
///
/// On `main` it stays bare: that is the common case, and naming the default
/// branch is a word the reader skips every time to reach the one that matters.
/// A worktree's branch is already `worktree-<name>`, so the prefix goes and the
/// badge names the tree the way the sidebar and `dray ls` do — stripped after
/// the `main` test, or a tree named `main` would read as no branch at all.
function devBadgeLabel(branch: string | null): string {
  if (branch === null || branch === "" || branch === "main") return "Dev";
  return `Dev · ${branch.replace(/^worktree-/, "")}`;
}

/// Marks a dev build so it can't be mistaken for the installed app, and names
/// the checkout it runs from — with several worktrees open, two dev builds are
/// otherwise identical.
///
/// Gated on `import.meta.env.DEV`, which Vite folds to a constant, so this
/// component and the branch it reads both drop out of a production bundle.
///
/// Muted, and at the sidebar's bottom edge: it marks the build rather than
/// offering anything to act on, so it belongs with the standing information and
/// not beside the app's name, and the orange it wore made the corner's quietest
/// fact its loudest. One line — a long branch truncates rather than pushing the
/// row, with `title` restoring it.
///
/// Beside it, two dev build switches for the bot faces, so a look can be
/// judged in the running app before anyone picks one: the finish, flat or
/// gradient, the gradient's eyes in the dark theme, light or dark, and its
/// glow, now, middle or before.
function DevBadge() {
  const finish = useFaceFinish();
  const eyes = useGlossEyes();
  const glow = useGlossGlow();
  return (
    <div data-rail-hide className="flex shrink-0 items-center gap-2 px-3.5 pb-2 font-mono text-[10px] leading-none text-muted-foreground/60">
      <span title={__DEV_BRANCH__ ?? undefined} className="min-w-0 truncate">
        {devBadgeLabel(__DEV_BRANCH__)}
      </span>
      <button
        type="button"
        onClick={() => setFaceFinish(finish === "flat" ? "gradient" : "flat")}
        className="shrink-0 cursor-pointer underline-offset-2 hover:text-muted-foreground hover:underline"
      >
        Faces: {finish}
      </button>
      <button
        type="button"
        onClick={() => setGlossEyes(eyes === "light" ? "dark" : "light")}
        className="shrink-0 cursor-pointer underline-offset-2 hover:text-muted-foreground hover:underline"
      >
        Eyes: {eyes}
      </button>
      <button
        type="button"
        onClick={stepGlossGlow}
        className="shrink-0 cursor-pointer underline-offset-2 hover:text-muted-foreground hover:underline"
      >
        Glow: {glow}
      </button>
    </div>
  );
}

/// The sidebar's floor and its default, and the width the crew counts on it
/// holding when it judges whether there is room to stand beside the chat.
/// Narrower, the rows' timestamps and marks eat the titles beside them, so a
/// drag under it goes to the rail instead.
export const SIDEBAR_MIN = 240;
/// The icon-only sidebar: the top buttons, the bots and the tasks as icons.
export const SIDEBAR_RAIL = 56;

/// Names a control in the icon rail, where its label is gone; held shut in the
/// full sidebar. One shape either way, so folding the rail mid-click never
/// remounts the button the press landed on.
function RailTip({
  on,
  label,
  keys,
  children,
}: {
  on: boolean;
  label: React.ReactNode;
  keys?: ShortcutId[];
  children: React.ReactElement;
}) {
  return (
    <Tooltip open={on ? undefined : false}>
      <TooltipTrigger asChild>{children}</TooltipTrigger>
      <TooltipContent side="right">
        {label}
        {keys && <ShortcutKeys ids={keys} />}
      </TooltipContent>
    </Tooltip>
  );
}

/// The top strip's buttons, drawn as session rows: see the note where they
/// render. `--rail` (0 full, 1 rail) moves the 16px icon from 6px in to centred
/// in the rail's 40px button, a frame at a time with the edge. The filled icons
/// sit at 80% beside a label and at full strength alone in the rail.
const STRIP =
  "w-full justify-start pr-[calc(6px-6px*var(--rail,0))] pl-[calc(6px+5px*var(--rail,0))] transition-[color,background-color] [&_svg:not([class*='size-'])]:size-4 [&_svg]:opacity-[calc(0.8+0.2*var(--rail,0))] text-ui text-sidebar-foreground/80 hover:bg-sidebar-accent/50 hover:text-sidebar-foreground/80 dark:hover:bg-sidebar-accent/50";

export default function Sidebar({
  items,
  bots = [],
  newBotId,
  onOpenBot,
  onDeleteBot,
  onEditBot,
  onNewBot,
  search,
  onSearchChange,
  searchOpen,
  onSearchOpenChange,
  statusBySession,
  unreadWorking,
  askingSessions,
  subtasks,
  prFor,
  selectedSessionId,
  collapsed,
  onSelect,
  groups: splits,
  onDropSession,
  splitLearned,
  onNewSession,
  onOpenIssues,
  issuesOpen,
  onOpenPulls,
  pullsOpen,
  onSetFlags,
  onFork,
  onDelete,
  onMarkUnread,
  archivedShown,
  archivedRequested,
  onToggleArchived,
  projects,
  space,
  spaces,
  onSpaceChange,
  projectFilter,
  onDetach,
  onAttach,
  onProjectFilterChange,
  onStepProjectFilter,
  onNewSessionInProject,
  updateStatus,
  updateBlocked,
  updateManual,
  onInstallUpdate,
  onOpenSettings,
  drafts,
  openDraftId,
  onOpenDraft,
  onDeleteDraft,
  draftsShown,
  onToggleDrafts,
}: SidebarProps) {
  const { style, handle, width, snap } = useResizable({
    storageKey: "ade.sidebarWidth",
    initial: SIDEBAR_MIN,
    min: SIDEBAR_MIN,
    rail: SIDEBAR_RAIL,
    // The search field needs the full sidebar, so the rail opens out while it
    // is up and folds back when it closes.
    widen: searchOpen,
    edge: "right",
    label: "Resize the sidebar",
    // Dropped while collapsed, which is not an unmount: this component returns
    // `null` below with its hooks already run, so publishing on mount alone
    // left the panel taking a sidebar's width off its own cap with no sidebar
    // on screen.
    pane: collapsed ? undefined : "sidebar",
  });
  // The full sidebar stays drawn while it folds, clipped by the narrowing
  // aside, and turns into the rail once it lands.
  const iconOnly = width === SIDEBAR_RAIL && snap !== "toRail";
  // How far toward the rail the drawn width is, 0 to 1. The strip's icons take
  // their padding and size from it each frame, so they move in step with the
  // edge rather than on a transition of their own.
  const towardRail = Math.min(1, Math.max(0, (SIDEBAR_MIN - Number(style.width)) / (SIDEBAR_MIN - SIDEBAR_RAIL)));
  // The rail's foot slides in after a fold, never on a launch already there.
  const folded = useRef(false);
  if (snap === "toRail" || snap === "fromRail") folded.current = snap === "toRail";
  // A fold the search field's blur left waiting on the pointer's release.
  const pendingFold = useRef<() => void>(undefined);
  const cancelFold = () => {
    if (pendingFold.current) window.removeEventListener("pointerup", pendingFold.current);
    pendingFold.current = undefined;
  };

  const closeSearch = () => {
    onSearchOpenChange(false);
    onSearchChange("");
  };

  // Recency-ordered, with agent-spawned sessions nested under the one that
  // spawned them, and each row carrying the flags its connector rails are drawn
  // from — then gathered under the project it belongs to, in the project list's
  // own order, so the all-projects view reads as one list per repo and the
  // headings hold still while its sessions work.
  // The settled list is a history, not a worklist, so it asks for no live
  // reading and comes back as one run per project — see [`LiveSessions`].
  const live = useMemo(
    () =>
      archivedShown
        ? undefined
        : { statusBySession, asking: askingSessions, prFor },
    [archivedShown, statusBySession, askingSessions, prFor],
  );
  // No split runs in the settled list, for the reason it draws no Pinned group.
  const groups = useMemo(
    () => sessionGroups(items, projects, live, archivedShown, archivedShown ? [] : splits),
    [items, projects, live, archivedShown, splits],
  );
  const rowCount = useMemo(
    () => groups.reduce((n, group) => n + group.rows.length, 0),
    [groups],
  );

  // The settled list only ever grows, and every row in it mounts a context
  // menu, a PR mark and an orb — so it draws a window that opens as the reader
  // scrolls rather than mounting a whole history at once. The active list is a
  // worklist and stays whole. Paging the read itself would buy nothing: the
  // index is one file parsed whole however few entries are asked for.
  const [settledLimit, setSettledLimit] = useState(SETTLED_STEP);
  const listRef = useRef<HTMLDivElement>(null);
  // Overlay scrollbars (macOS "Automatic") reserve no gutter, so the list
  // needs right padding of its own. Measured when the list mounts, which a
  // collapsed sidebar defers since it renders nothing.
  const [noGutter, setNoGutter] = useState(false);
  useLayoutEffect(() => {
    const el = listRef.current;
    if (el) setNoGutter(el.offsetWidth === el.clientWidth);
  // The rail unmounts the list too, so coming off it measures again.
  }, [collapsed, iconOnly]);
  // Reset on the press, not on the rows landing: the request moves first, so
  // the window is already at its first step by the time the settled rows
  // arrive, and the read's commit draws one step rather than wherever the
  // reader last scrolled to and then a second commit at the step. The scroll
  // offset goes with it, or a shorter list opens clamped to its bottom edge
  // and the observer there opens the next step at once.
  useEffect(() => {
    setSettledLimit(SETTLED_STEP);
    listRef.current?.scrollTo({ top: 0 });
  }, [archivedRequested, search, projectFilter, space]);

  // ⌘⇧↑/↓ steps every row the walk knows about, drawn or not, so a step past
  // the window opens it far enough to draw what it landed on — otherwise the
  // selection moves with nothing in the sidebar saying where to.
  useEffect(() => {
    if (!archivedShown || !selectedSessionId) return;
    let n = 0;
    for (const group of groups) {
      for (const row of group.rows) {
        if (row.item.sessionId === selectedSessionId) {
          if (n >= settledLimit)
            setSettledLimit(Math.ceil((n + 1) / SETTLED_STEP) * SETTLED_STEP);
          return;
        }
        n += 1;
      }
    }
  }, [archivedShown, selectedSessionId, groups, settledLimit]);

  // A prefix of `groups`, so a run keeps its key as the window opens.
  const drawn = useMemo(() => {
    if (!archivedShown || rowCount <= settledLimit) return groups;
    let left = settledLimit;
    const out: SessionGroup[] = [];
    for (const group of groups) {
      if (left <= 0) break;
      out.push(group.rows.length <= left ? group : { ...group, rows: group.rows.slice(0, left) });
      left -= group.rows.length;
    }
    return out;
  }, [groups, archivedShown, settledLimit, rowCount]);
  const more = archivedShown && rowCount > settledLimit;
  const runs = useMemo(
    () => (draftsShown ? placeDrafts([], drafts, projects) : drawn),
    [draftsShown, drawn, drafts, projects],
  );

  // A window the list does not overflow fires no scroll event, so scrolling
  // alone strands every row past the first step on a tall screen — and on a
  // sidebar dragged wider, where the rows the reader can see stay the same but
  // the question is asked again. The observer asks it at every size the list is
  // drawn at, and `settledLimit` in the deps is what lets one step follow
  // another until the list overflows or runs out.
  const openMore = () => {
    const el = listRef.current;
    if (el && el.scrollHeight - el.scrollTop - el.clientHeight < 240)
      setSettledLimit((n) => n + SETTLED_STEP);
  };
  useEffect(() => {
    const el = listRef.current;
    if (!el || !more) return;
    openMore();
    const observer = new ResizeObserver(openMore);
    observer.observe(el);
    return () => observer.disconnect();
  // `iconOnly` too: the rail unmounts the list, and the one drawn after it
  // needs an observer of its own.
  }, [more, settledLimit, iconOnly]);

  // Keys for a run's own break and heading. Rows are keyed by session id
  // alone, as siblings across every run, so these may change freely.
  const groupKeys = useMemo(
    () =>
      runs.map((group) => {
        if (group.kind === "pinned") return "pinned";
        if (group.kind === "group") return `group ${group.id}`;
        if (group.kind === "stage") return `stage ${group.state}`;
        return `${group.kind} ${group.projectPath}`;
      }),
    [runs],
  );

  // A session under a repo nobody attached still has a project, so the folder
  // name stands in rather than the heading being dropped — the row has to sit
  // under something.
  // Read for the re-render alone: a server dropping or coming back moves the
  // dimming on its rows and headings.
  useServers();
  const offline = (path: string) => shownOffline(serverOfPath(path));
  // A heading stands for every checkout of its project. It names a machine only
  // where there is just one to name, and dims only once all of them are gone.
  const headingServer = (path: string) => {
    const checkouts = checkoutsOf(projects, path);
    const server = checkouts.length ? soleServer(checkouts) : serverOfPath(path);
    return server && server !== LOCAL ? serverName(server) : null;
  };
  const headingOffline = (path: string) => {
    const checkouts = checkoutsOf(projects, path);
    return checkouts.length ? checkouts.every((p) => offline(p.path)) : offline(path);
  };

  const projectName = useMemo(() => {
    const named = new Map(projects.map((p) => [p.path, p.name]));
    return (path: string) =>
      named.get(path) ?? basename(path);
  }, [projects]);

  // A filtered list that comes up empty is a different fact from an empty app,
  // and saying "No tasks yet" over a filter reads as data loss. The query leads
  // where there is one: it is the filter the reader is holding in their hands,
  // where the project and the settled split were already on screen.
  const emptyText = draftsShown
    ? search.trim()
      ? `No drafts matching "${search.trim()}".`
      : projectFilter
        ? "No drafts in this project."
        : space
          ? `No drafts in ${space}.`
          : "No drafts yet."
    : search.trim()
    ? `No tasks matching "${search.trim()}".`
    : projectFilter
      ? archivedShown
        ? "Nothing settled in this project."
        : "No tasks in this project."
      : space
        ? archivedShown
          ? `Nothing settled in ${space}.`
          : `No tasks in ${space}.`
        : archivedShown
          ? "Nothing settled yet."
          : "No tasks yet.";

  // The filter is where project grouping went. With no project attached it has
  // nothing to filter, so it goes — unless something it controls is still in
  // force: a stored filter still narrows the list, and its toggles are the only
  // way back from drafts or settled, `archivedShown` included since it lags the
  // request until the read lands. The empty text goes with it, under the bots
  // "No tasks yet." is a line about nothing.
  const filterShown =
    projects.length > 0 || projectFilter !== null || draftsShown || archivedRequested || archivedShown;

  const asideRef = useRef<HTMLElement>(null);
  // The step ticks for itself, in `App`, where the chords land too.
  useSwipe(asideRef, onStepProjectFilter);

  // Collapsed is nothing at all, not a rail. The toggle lives in the app header,
  // which is the one row present either way.
  if (collapsed) return null;

  return (
    <aside
      className={cn(
        "relative flex shrink-0 flex-col",
        // While a rail snap springs, every child keeps the full width and the
        // aside clips it, so rows slide under the edge instead of re-wrapping
        // each frame. No edge mask: at rail width it covered the icons, which
        // flashed back to full strength as the fold landed.
        (snap === "toRail" || snap === "fromRail") &&
          "overflow-hidden [&>:not([role=separator],[data-rail-foot],[data-rail-keep])]:w-60",
        // What the rail drops fades before the narrowing edge could show it cut
        // off behind the icons, and back in on the way out.
        snap === "toRail" && "[&_[data-rail-hide]]:opacity-0 [&_[data-rail-hide]]:transition-opacity [&_[data-rail-hide]]:duration-100",
        snap === "fromRail" && "[&_[data-rail-hide]]:animate-in [&_[data-rail-hide]]:fade-in [&_[data-rail-hide]]:duration-300",
      )}
      style={{ ...style, "--rail": towardRail } as React.CSSProperties}
      ref={asideRef}
      // The rail holds no text field and no link, so WebKit's own menu there
      // only ever offers Reload and Inspect. A row's menu has already taken
      // the event by the time it bubbles here.
      onContextMenu={iconOnly ? (e) => e.preventDefault() : undefined}
    >
      {handle}
      {/* All three buttons are drawn as session rows: `/80` text and `--sidebar-accent`
          at half strength under the cursor, which is exactly what an unselected
          row in the list below carries. They were `/70` with `ghost`'s own
          `hover:bg-muted` and `hover:text-foreground`, which made them a second
          kind of control in a pane that is otherwise one list — the fill was a
          different colour from the row directly beneath them and the label
          brightened where a row's does not. The dark hover is named too, since
          `dark:hover:bg-muted/50` on the variant out-specifies an unprefixed
          `hover:` and `tailwind-merge` cannot fold the two together. */}
      {/* Kept to the aside's width through a snap, unlike the list below: its
          icons and highlights track the moving edge rather than being cut off. */}
      <div data-rail-keep className="flex flex-col gap-px px-2 pt-3">
        <RailTip on={iconOnly} label="New Task" keys={["session.new"]}>
          <Button
            variant="ghost"
            size="sm"
            onClick={onNewSession}
            aria-label={iconOnly ? "New Task" : undefined}
            className={STRIP}
          >
            <NewTaskIcon />
            {!iconOnly && <>
              <span data-rail-hide className="flex flex-1 items-center">
                New Task
                <ShortcutKeys ids={["session.new"]} className="ml-auto" />
              </span>
            </>}
          </Button>
        </RailTip>

        {/* Under New Task, because it is the other way a task starts — an
            issue is a task somebody already wrote down. Drawn whether or not a
            tracker is connected: the page's own empty state is where connecting
            is offered, and a row that only appears once you have found the
            settings page can only be found by people who did not need it. */}
        <RailTip on={iconOnly} label="Issues" keys={["issues.open"]}>
          <Button
            variant="ghost"
            size="sm"
            onClick={onOpenIssues}
            data-active={issuesOpen || undefined}
            aria-label={iconOnly ? "Issues" : undefined}
            className={cn(
              STRIP,
              "data-[active]:bg-sidebar-accent data-[active]:text-sidebar-accent-foreground",
            )}
          >
            <IssuesIcon />
            {!iconOnly && <>
              <span data-rail-hide className="flex flex-1 items-center">
                Issues
                <ShortcutKeys ids={["issues.open"]} className="ml-auto" />
              </span>
            </>}
          </Button>
        </RailTip>

        {/* Under Issues: where the work those tasks became waits to land.
            Drawn whether or not `gh` works, for the Issues row's reason — the
            page's empty state is where the cure is offered. */}
        <RailTip on={iconOnly} label="Pull requests" keys={["pulls.open"]}>
          <Button
            variant="ghost"
            size="sm"
            onClick={onOpenPulls}
            data-active={pullsOpen || undefined}
            aria-label={iconOnly ? "Pull requests" : undefined}
            className={cn(
              STRIP,
              "data-[active]:bg-sidebar-accent data-[active]:text-sidebar-accent-foreground",
            )}
          >
            <PullsIcon />
            {!iconOnly && <>
              <span data-rail-hide className="flex flex-1 items-center">
                Pull requests
                <ShortcutKeys ids={["pulls.open"]} className="ml-auto" />
              </span>
            </>}
          </Button>
        </RailTip>

        <RailTip on={iconOnly} label="New bot">
          <Button
            variant="ghost"
            size="sm"
            onClick={onNewBot}
            aria-label={iconOnly ? "New bot" : undefined}
            className={STRIP}
          >
            <NewBotIcon />
            {!iconOnly && <span data-rail-hide>New bot</span>}
          </Button>
        </RailTip>
      </div>

      {/* Above the project filter: a bot belongs to no project, it hands work
          to any of them. No heading — the face on a row is what says it is a
          bot. New bot sits in the strip above, beside the other ways in. */}
      {bots.length > 0 && <BotList
        bots={bots}
        statusBySession={statusBySession}
        unreadWorking={unreadWorking}
        askingSessions={askingSessions}
        selectedSessionId={selectedSessionId}
        newBotId={newBotId}
        onOpenBot={onOpenBot}
        onDeleteBot={onDeleteBot}
        onEditBot={onEditBot}
        iconOnly={iconOnly}
      />}

      {/* The rail draws the same runs as the list, one icon per row: no
          headings and no lineage, the break between runs is the grouping. */}
      {iconOnly ? <>
        {filterShown && <div className="mt-4 flex justify-center px-2">
          <ProjectFilter
            iconOnly
            projects={projects}
            value={projectFilter}
            onChange={onProjectFilterChange}
          />
        </div>}
        {/* The list's own ref and scroll handler, so the settled window opens
            as the rail scrolls just as it does in the list. */}
        <div
          ref={listRef}
          onScroll={more ? openMore : undefined}
          className="scrollbar-none flex min-h-0 flex-1 flex-col gap-px overflow-y-auto px-2 pt-1 pb-3"
        >
          {runs.flatMap((group, index) => [
            index > 0 && <div key={`gap ${groupKeys[index]}`} aria-hidden className="h-4 shrink-0" />,
            ...(group.kind === "drafts"
              ? group.drafts.map((draft) => (
                  <RailTask
                    key={draft.id}
                    label={draftTitle(draft)}
                    active={draft.id === openDraftId}
                    onOpen={() => onOpenDraft(draft.id)}
                    menu={(trigger) => <DraftMenu onDelete={() => onDeleteDraft(draft.id)}>{trigger}</DraftMenu>}
                  />
                ))
              : group.rows.map(({ item, depth }) => {
                  const status = statusBySession[item.sessionId] ?? item.status;
                  const aside = !archivedShown && ((group.kind === "stage" && group.state === "aside") || item.aside);
                  const gone = offline(item.cwd);
                  return (
                    <RailTask
                      key={item.sessionId}
                      sessionId={item.sessionId}
                      label={item.title}
                      // Its last status is all a dropped server left, so the
                      // dot claims no work, as the row's orb does not.
                      status={gone && status === "in_progress" ? "idle" : status}
                      asking={askingSessions.has(item.sessionId)}
                      active={item.sessionId === selectedSessionId}
                      dim={aside ? "opacity-30" : ((archivedShown && !isToday(item.modified)) || gone) ? "opacity-50" : undefined}
                      onOpen={() => void onSelect(item.sessionId)}
                      menu={(trigger) => (
                        <SessionMenu
                          item={item}
                          status={status}
                          aside={aside}
                          nested={isNested(item, items)}
                          inheritsPin={group.kind === "pinned" && depth > 0 && !item.pinned}
                          onSetFlags={onSetFlags}
                          onFork={onFork}
                          onDelete={onDelete}
                          onDetach={onDetach}
                          attachBots={onAttach && attachTargets(bots, item)}
                          onAttach={onAttach}
                          onMarkUnread={onMarkUnread}
                          rail
                        >
                          {trigger}
                        </SessionMenu>
                      )}
                    />
                  );
                })),
          ])}
        </div>
      </> : <>
      {filterShown && <div data-rail-hide className="mt-4 flex items-start justify-between py-1 pr-2 pl-3">
        <ProjectFilter
          projects={projects}
          value={projectFilter}
          onChange={onProjectFilterChange}
        />

        <div className="flex items-center gap-0.5">
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label="Search"
            aria-pressed={searchOpen}
            // Keeps the field's focus, or its blur would close an empty
            // search and this click would open it straight back up.
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => (searchOpen ? closeSearch() : onSearchOpenChange(true))}
            className="text-muted-foreground hover:text-foreground"
          >
            <Search />
          </Button>

          {/* Same bargain as settled beside it: the glyph names where the press
              goes, so it swaps to `Undo2` while the drafts are what is shown.
              A dashed circle, Linear's backlog shape in lucide's stroke: not yet on
              anybody's list is what a draft is. */}
          <Tooltip delayDuration={700}>
            <TooltipTrigger asChild>
              <Button
                variant="ghost"
                size="icon-xs"
                aria-label={draftsShown ? "Show active" : "Show drafts"}
                onClick={onToggleDrafts}
                className="text-muted-foreground hover:text-foreground"
              >
                {draftsShown ? <Undo2 /> : <CircleDashed />}
              </Button>
            </TooltipTrigger>
            <TooltipContent side="bottom">
              {draftsShown ? "Show active" : "Show drafts"}
            </TooltipContent>
          </Tooltip>

          {/* The icon names the destination, not the current view: `CheckCheck`
              (the row control's single `Check`, doubled — every settled one) goes
              to the settled list, `Undo2` comes back. A pressed state on one icon
              can't say that on its own, so the glyph swaps instead. */}
          <Tooltip delayDuration={700}>
            <TooltipTrigger asChild>
              <Button
                variant="ghost"
                size="icon-xs"
                aria-label={archivedRequested ? "Show active" : "Show settled"}
                onClick={onToggleArchived}
                className="text-muted-foreground hover:text-foreground"
              >
                {archivedRequested ? <Undo2 /> : <CheckCheck />}
              </Button>
            </TooltipTrigger>
            <TooltipContent side="bottom">
              {archivedRequested ? "Show active" : "Show settled"}
            </TooltipContent>
          </Tooltip>
        </div>
      </div>}

      {/* Opened by the search button beside Drafts, or ⌘F. Bare on purpose: a
          fill, a border or a focus ring would draw a second kind of control
          over a pane that is otherwise one list. */}
      {searchOpen && <div data-rail-hide className="px-2">
        <div className="group flex h-7 w-full items-center gap-1 border border-transparent px-1.5 text-ui">
          <input
            autoFocus
            id={SEARCH_INPUT_ID}
            type="text"
            value={search}
            placeholder="Search"
            aria-label="Search tasks"
            onChange={(e) => onSearchChange(e.target.value)}
            // Escape is the way out, and it takes the query with it: leaving
            // a filter behind an input that has closed would hide rows with
            // nothing on screen saying why.
            onKeyDown={(e) => {
              if (e.key !== "Escape") return;
              e.preventDefault();
              closeSearch();
            }}
            // Only where there is nothing to lose. Clicking away from a query
            // that is narrowing the list is not a request to drop it.
            //
            // Closing moves everything under a press that took the focus —
            // the field's own row goes, and over the rail the sidebar folds —
            // so the close waits for the release: the click then lands on
            // what was pressed.
            // Focus coming back takes it away, or a query typed after a Tab
            // out would be closed over by the next click, still filtering.
            onFocus={cancelFold}
            onBlur={() => {
              if (search) return;
              cancelFold();
              const fold = () => {
                pendingFold.current = undefined;
                onSearchOpenChange(false);
              };
              pendingFold.current = fold;
              window.addEventListener("pointerup", fold, { once: true });
            }}
            className="min-w-0 flex-1 bg-transparent outline-none placeholder:text-muted-foreground"
          />
          {/* Esc only while focused and holding a query, the one state it does
              something in. CSS rather than a `focused` state: the browser
              already knows. */}
          {search && (
            <Kbd className="hidden group-focus-within:inline-flex">Esc</Kbd>
          )}
        </div>
      </div>}

      {/* With classic scrollbars the reserved gutter is the right-hand spacing,
          and the rows balance the track's extra width with `pr-0.5`. Overlay
          scrollbars reserve none, so the list takes `pr-2` to match above. */}
      <div
        data-rail-hide
        ref={listRef}
        className={cn(
          "scrollbar-overlay flex min-h-0 flex-1 flex-col gap-px overflow-y-auto pb-3 pl-2",
          noGutter ? "pr-2" : "pr-0",
        )}
        // Nearing the bottom opens the settled window further. Bound to the
        // container that already scrolls rather than to a sentinel row and an
        // observer, which is one more thing to mount per step.
        onScroll={more ? openMore : undefined}
      >
        {runs.length === 0 ? (
          // A typed query still gets its answer: silence there reads as broken.
          (filterShown || search.trim()) && <p className="px-2 py-6 text-ui text-muted-foreground">{emptyText}</p>
        ) : (
          runs.flatMap((group, index) => {
            // A project heading is drawn only where the list spans projects:
            // under a filter the label above already names the one project
            // every row belongs to, and a heading repeating it would be a
            // second copy of the same fact. Pinned is never dropped — it names
            // a set the reader made themselves, which nothing else on screen
            // says. Word only, no icon and no count, like the project headings
            // it sits above. A stage names nothing: the break is the signal.
            const underProject = group.kind === "project" || group.kind === "drafts";

            const heading =
              group.kind === "pinned"
                ? "Pinned"
                : group.kind === "group"
                  ? groupName(group)
                  : underProject && projectFilter === null
                  ? projectName(group.projectPath)
                  : null;

            // One flat list of siblings rather than a fragment per run, so a
            // row keeps its key across runs: a session changing stage moves,
            // where under a fragment it — and every row whose run was rekeyed —
            // remounted, closing an open menu and re-running the active row's
            // `scrollIntoView`.
            const key = groupKeys[index];
            return [
              // The first run sits under the filter's own row, which already
              // carries the gap. `shrink-0` is load-bearing: a bare height in a
              // flex column shrinks to nothing the moment the list overflows,
              // so the break between runs vanished on exactly the long sidebar
              // it exists for. Every row beside it is held up by its own `min-h`.
              index > 0 && <div key={`gap ${key}`} aria-hidden className="h-4 shrink-0" />,

              heading !== null && (
                  // A project heading is a way in to that project: clicking it
                  // opens the empty composer already pointed there. Pinned is
                  // not — it spans projects, so there is nothing to point at.
                  <HeadingRow
                    key={`heading ${key}`}
                    onClick={
                      underProject
                        ? () => onNewSessionInProject(group.projectPath)
                        : undefined
                    }
                    label={heading}
                    server={underProject ? headingServer(group.projectPath) : null}
                    offline={underProject && headingOffline(group.projectPath)}
                  />
                ),

                ...(group.kind === "drafts" ? group.drafts.map((draft) => (
                  <DraftRow
                    key={draft.id}
                    draft={draft}
                    active={draft.id === openDraftId}
                    onOpen={onOpenDraft}
                    onDelete={onDeleteDraft}
                  />
                )) : []),

                ...(group.kind !== "drafts" ? group.rows.map(({ item, depth, guides, opens }) => (
                  <SessionRow
                    key={item.sessionId}
                    item={item}
                    depth={depth}
                    guides={guides}
                    opens={opens}
                    status={statusBySession[item.sessionId] ?? item.status}
                    asking={askingSessions.has(item.sessionId)}
                    kids={archivedShown ? undefined : subtasks?.get(item.sessionId)}
                    pr={prFor(item.projectPath, sessionBranch(item))}
                    active={item.sessionId === selectedSessionId}
                    // The settled list is a history, and the question asked of it is
                    // "what did I finish today" — so everything older is held back
                    // rather than filtered out. Only there: the active list is a
                    // worklist, where an older row is still open work.
                    // A row on a server that dropped stays listed — its agent
                    // is still running there — and fades with its heading.
                    faded={(archivedShown && !isToday(item.modified)) || offline(item.cwd)}
                    offline={offlineLine(serverOfPath(item.cwd))}
                    // The flag too, for a row drawn in a split group or under a
                    // pinned ancestor, where no aside run holds it.
                    aside={
                      !archivedShown &&
                      ((group.kind === "stage" && group.state === "aside") || item.aside)
                    }
                    // Nothing refreshes marks over here: the archived view asks for
                    // no repos, so its rows draw from a cache nothing will update.
                    // A stale glyph is the accepted trade; a stale *spinner* is not,
                    // since it animates a claim that something is happening now.
                    marksLive={!archivedShown}
                    nested={isNested(item, items)}
                    // A row drawn under Pinned below the top is there because
                    // its parent is — `splitPinned` only carries a nest whole.
                    // Unless it holds a pin of its own as well: that flag is
                    // real and outlives the ancestor's, so hiding the action
                    // there would strand it, and the row would come back pinned
                    // for no reason the reader could see once the ancestor was
                    // unpinned.
                    inheritsPin={
                      group.kind === "pinned" && depth > 0 && !item.pinned
                    }
                    onSelect={onSelect}
                    onDragStart={
                      !archivedShown
                        ? (e) => startSessionDrag(e, item.sessionId, item.title, onDropSession)
                        : undefined
                    }
                    onSetFlags={onSetFlags}
                    onFork={onFork}
                    onDelete={onDelete}
                    onDetach={onDetach}
                    attachBots={onAttach && attachTargets(bots, item)}
                    onAttach={onAttach}
                    onMarkUnread={onMarkUnread}
                  />
                )) : []),
            ];
          })
        )}

        {/* Sits in the list as its last row, so it scrolls away once there are
            enough sessions to push it off — by then the shortcut has been read.
            Pinning it to the sidebar's bottom edge would keep it on screen
            forever, which is a permanent line of chrome for a one-time hint.
            Hidden with only one row: there's nothing to jump or switch to. */}
        {!draftsShown && rowCount > 1 && !more && (
          <ShortcutHint
            selected={selectedSessionId !== null}
            grouped={!archivedShown && splits.length > 0}
            splittable={!archivedShown && !splitLearned}
          />
        )}
      </div>
      </>}

      {/* Outside the scroll container, unlike the shortcut hint above it: that
          is a one-time tip that has earned its way off screen, and this is an
          offer that has to still be there when the list is long. */}
      <UpdateRow
        status={updateStatus}
        blocked={updateBlocked}
        manual={updateManual}
        onInstall={onInstallUpdate}
        iconOnly={iconOnly}
      />

      {/* Under the update row, and last in the column: both are standing
          information, and this is the half nobody is waiting on. */}
      {import.meta.env.DEV && !iconOnly && <DevBadge />}

      {/* Kept through an unfold so it can slide back out, laid over the full
          sidebar's foot rather than pushing it up. */}
      {(iconOnly || snap === "fromRail") && (
        <div
          data-rail-foot
          className={cn(
            "flex shrink-0 flex-col items-center gap-0.5 pb-3",
            folded.current && "animate-in duration-200 fade-in slide-in-from-bottom-3 motion-reduce:animate-none",
            !iconOnly &&
              "pointer-events-none absolute bottom-0 left-0 w-14 animate-out fill-mode-forwards duration-200 fade-out slide-out-to-bottom-3 motion-reduce:hidden",
          )}
        >
          {/* The floating cards land here: pinned bottom-left they would
              cover the chat, the rail being narrower than any of them. */}
          <div ref={iconOnly ? setRailSlot : undefined} className="flex flex-col items-center gap-0.5 empty:hidden" />
          {spaces.length > 0 && <RailSpaces spaces={spaces} space={space} onChange={onSpaceChange} />}
          <SettingsButton onOpen={onOpenSettings} />
        </div>
      )}
    </aside>
  );
}

/// The ⌘⇧↑/↓ and jump hint, laid out on the session rows' own edges so it reads
/// as the last row rather than as a caption under the list.
///
/// With nothing selected both arrows land on the same place — the newest session
/// — so showing the pair would offer a choice that isn't one, and one arrow is
/// drawn.
function ShortcutHint({
  selected,
  grouped,
  splittable,
}: {
  selected: boolean;
  grouped: boolean;
  /// Whether to teach the drag: the live list, and the reader has never made
  /// a group. Off for good after the first one — a tip for something already
  /// learned is chrome.
  splittable: boolean;
}) {
  return (
    <>
      {/* Both ways to move between tasks on one row, at its two ends. No
          label: beside both sets of keys there was room for one word, and the
          keys say it. */}
      <HintRow>
        <ShortcutKeys
          ids={selected ? ["session.prev", "session.next"] : ["session.next"]}
          className={HINT_KEYS}
        />
        <DigitKeys id="session.jump" className={HINT_KEYS} />
      </HintRow>
      {/* The chord steps every heading — projects included — but it is only
          taught where a grid exists. Two chords a keystroke apart in the same
          corner is one too many to read past, and the project jump is the half
          a reader finds by trying the pair they already know. */}
      {grouped && (
        <HintRow label="Switch groups">
          <ShortcutKeys ids={["group.prev", "group.next"]} className={HINT_KEYS} />
        </HintRow>
      )}
      {/* Needs a session selected, since that is what a drop lands beside. */}
      {splittable && selected && (
        // At full strength, unlike the chords above it: those are reminders
        // of something already learned, this is an invitation to try a thing.
        <HintRow label="Drag a task onto the chat to open in split view" className="text-muted-foreground" />
      )}
    </>
  );
}

function HintRow({
  label,
  children,
  className,
}: {
  label?: string;
  children?: React.ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "flex min-h-7 items-center justify-between pr-0.5 pl-2 text-ui text-muted-foreground/60",
        className,
      )}
    >
      {label}
      {children}
    </div>
  );
}

/// Held back from the stock keycap: everywhere else a `Kbd` labels a control
/// the eye is already on, but in a hint row it is the row, so the default fill
/// makes a hint the loudest thing in the list.
///
/// Exported because the composer's update line teaches its chord the same way,
/// and two copies of one hint style is the pair that drifts on whichever one
/// nobody is looking at.
export const HINT_KEYS = "[&_kbd]:bg-muted/40 [&_kbd]:text-muted-foreground/60";

/// From this many projects a hover opens a menu beside the tap's step. Tapping
/// through a long list is a scrub rather than a pick, and the dots stop being
/// countable.
const PROJECT_MENU_FROM = 3;
/// The spaces' own threshold, one higher: there are fewer of them, and
/// stepping through three is still a pick.
const SPACE_MENU_FROM = 4;

/// A group heading, and where the group is a project, the button that starts a
/// task in it. The plus only appears under the cursor: the row is a label first
/// and every heading carrying one at rest would draw more chrome than the
/// sessions beneath it.
/// A bot and the one chat it is: its face, the session row's own rail and orb,
/// and no lineage, PR mark or hover controls.
/// A face with a rounded hole where its badge sits, as a mask: opaque
/// everywhere but the hole, which is the badge's own box grown by `gap`.
/// A mask rather than a ring in a fill, since the sidebar is glass and no fill
/// matches what shows through. Badges hang 2px past the face's lower right.
function cutout(width: number, height: number, face = 40, gap = 2): string {
  const [x, y] = [face + 2 - width - gap, face + 2 - height - gap];
  const [w, h, r] = [width + gap * 2, height + gap * 2, (height + gap * 2) / 2];
  const hole = `M${x + r} ${y}H${x + w - r}A${r} ${r} 0 0 1 ${x + w - r} ${y + h}H${x + r}A${r} ${r} 0 0 1 ${x + r} ${y}Z`;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${face}" height="${face}"><path fill-rule="evenodd" d="M0 0H${face}V${face}H0Z${hole}"/></svg>`;
  return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
}
// The inbox row's 32px face: a dot while it waits on the reader, the unread count after.
const DOT_CUTOUT = cutout(10, 10, 32);
const COUNT_CUTOUT = cutout(16, 16, 32);

/// The bots, in the order the reader dragged them into.
function BotList({
  bots,
  statusBySession,
  unreadWorking,
  askingSessions,
  selectedSessionId,
  newBotId,
  onOpenBot,
  onDeleteBot,
  onEditBot,
  iconOnly,
}: {
  bots: BotEntry[];
  statusBySession: Record<string, SessionStatus>;
  unreadWorking: ReadonlySet<string>;
  askingSessions: ReadonlySet<string>;
  selectedSessionId: string | null | undefined;
  newBotId?: string | null;
  onOpenBot?: (bot: Bot) => void;
  onDeleteBot?: (bot: Bot) => void;
  onEditBot?: (bot: Bot) => void;
  iconOnly: boolean;
}) {
  const { list, shown, drag, start, offset } = useDragReorder(
    bots,
    (b) => b.bot.id,
    (b, _delta, to) => moveBot(b.bot, to),
    "y",
    undefined,
    true,
  );
  return (
    <div ref={list} data-rail-keep className="mt-4 flex flex-col gap-px px-2">
      {shown.map(({ bot, session, preview }, i) => {
        const status = session ? (statusBySession[session.sessionId] ?? session.status) : "idle";
        return <BotRow
          key={bot.id}
          bot={bot}
          preview={preview}
          sessionId={session?.sessionId}
          modified={session?.modified}
          status={status}
          unread={status === "completed" || (!!session && unreadWorking.has(session.sessionId))}
          asking={!!session && askingSessions.has(session.sessionId)}
          active={(!!session && session.sessionId === selectedSessionId) || bot.id === newBotId}
          onOpen={() => onOpenBot?.(bot)}
          onDelete={() => onDeleteBot?.(bot)}
          onEdit={() => onEditBot?.(bot)}
          iconOnly={iconOnly}
          onDragStart={(e) => start(e, i)}
          transform={offset(i)}
          held={drag?.from === i}
          gliding={!!drag && drag.from !== i}
        />;
      })}
    </div>
  );
}

function BotRow({
  bot,
  preview,
  sessionId,
  modified,
  status,
  unread,
  asking,
  active,
  onOpen,
  onDelete,
  onEdit,
  iconOnly = false,
  onDragStart,
  transform,
  held = false,
  gliding = false,
}: {
  bot: Bot;
  /// The rail: the face alone, the name in a tooltip.
  iconOnly?: boolean;
  /// The list's reorder: a press dragged past the dead zone.
  onDragStart?: (e: React.PointerEvent<HTMLElement>) => void;
  transform?: string;
  /// The row in hand, lifted over the rest.
  held?: boolean;
  /// A row sliding aside for the one in hand.
  gliding?: boolean;
  /// The chat's newest line — the reader's own, the bot's reaction, or its
  /// reply — and the replies since the reader last wrote.
  preview?: BotPreview;
  /// Its chat, for the jump digit and the hover read; absent before the first message.
  sessionId?: string;
  modified?: string;
  status: SessionStatus;
  /// Replies wait unread: `completed`, or a turn begun on top of them.
  unread: boolean;
  asking: boolean;
  active: boolean;
  onOpen: () => void;
  onDelete: () => void;
  onEdit: () => void;
}) {
  const digit = useJumpDigit(sessionId ?? "");
  const badge = asking ? "asking" : unread ? "unread" : null;
  const mask = badge === "asking" ? DOT_CUTOUT : badge === "unread" ? COUNT_CUTOUT : undefined;
  // Before its first chat, Dray Bot's greeting is what its chat opens on.
  // A server that words the line sends it plain: cleaning it again would eat
  // the reader's own `*`. An older one sends the raw reply.
  const last = preview?.text || (!sessionId && greetingOf(bot).at(-1));
  const glimpse = last && (preview?.plain && preview.text ? last : previewLine(last));
  const offline = offlineLine(serverOfPath(bot.path));
  const prefetch = useHoverPrefetch(offline ? null : sessionId);

  // StalledTasks' row layout, so a bot and its stalled tasks read alike.
  // The tooltip's root sits outside the menu and its trigger inside, since
  // `asChild` cannot pass a ref through a provider. Held shut off the rail.
  return (
    <Tooltip open={iconOnly ? undefined : false}>
    <ContextMenu>
      <ContextMenuTrigger asChild>
        <TooltipTrigger asChild>
        <button
          type="button"
          onClick={onOpen}
          onPointerEnter={prefetch.onPointerEnter}
          onPointerLeave={prefetch.onPointerLeave}
          onPointerDown={(e) => {
            prefetch.onPointerDown();
            onDragStart?.(e);
          }}
          style={transform ? { transform } : undefined}
          aria-label={iconOnly ? bot.name : undefined}
          className={cn(
            // The drag hook holds back a left press's selection, not a right
            // press's, which WebKit takes as "select this word".
            "group relative flex w-full cursor-pointer touch-none items-center gap-2 rounded-md text-left select-none",
            // One height both ways, so a snap never moves the rows under it.
            "h-11", iconOnly ? "justify-center px-1" : "pr-[5px] pl-1",
            "transition-[color,background-color] focus-visible:ring-2 focus-visible:ring-sidebar-ring focus-visible:outline-none",
            active
              ? "bg-sidebar-accent text-sidebar-accent-foreground"
              : "text-sidebar-foreground/80 hover:bg-sidebar-accent/50",
            offline && "opacity-50",
            // Only the rows making room glide; the one in hand tracks the pointer.
            gliding && "transition-[color,background-color,transform] duration-150 ease-out",
            // Filled while held, or it draws its text over the rows it passes.
            held && "z-10 cursor-grabbing bg-sidebar-accent shadow-(--shadow-button) hover:bg-sidebar-accent",
          )}
        >
          <span className="relative shrink-0">
            <span
              className="block size-8"
              style={
                mask
                  ? { maskImage: mask, WebkitMaskImage: mask, maskRepeat: "no-repeat", WebkitMaskRepeat: "no-repeat" }
                  : undefined
              }
            >
              <BotAvatar
                seed={bot.id}
                avatar={bot.avatar}
                {...faceOf({ busy: status === "in_progress", asking, unread })}
                className="block size-8"
              />
            </span>
            {badge === "asking" && (
              <span
                role="img"
                aria-label="Waiting for you"
                className="absolute -right-0.5 -bottom-0.5 size-2.5 rounded-full bg-accent-command"
              />
            )}
            {badge === "unread" && (
              <span
                role="img"
                aria-label={`${preview?.replies || 1} unread`}
                // One colour for every bot: in the face's own hue it read as part of the face.
                // Dray theme: green in light; red in dark, deeper than its own red, which is too pale under white text.
                className="absolute -right-0.5 -bottom-0.5 flex size-4 items-center justify-center rounded-full bg-foreground text-[10px] leading-none font-semibold text-background tabular-nums [[data-theme=default][data-mode=light]_&]:bg-accent-add [[data-theme=default][data-mode=dark]_&]:bg-[oklch(0.55_0.2_25)] [[data-theme=default]_&]:text-white"
              >
                {preview?.replies || ""}
              </span>
            )}
            {iconOnly && digit && (
              <Kbd className="absolute top-1/2 left-1/2 -translate-1/2">{digit}</Kbd>
            )}
          </span>
          {!iconOnly && <span data-rail-hide className="flex min-w-0 flex-1 flex-col">
            <span className="relative flex items-baseline gap-2">
              <span
                className={cn(
                  "min-w-0 flex-1 truncate text-ui text-sidebar-foreground",
                  unread && "font-medium",
                )}
              >
                {bot.name}
              </span>
              {/* A bot whose server is offline shows the offline mark in the time's place. */}
              {offline ? (
                <span className={cn("flex shrink-0 self-center", digit && "invisible")} title={offline}>
                  <SignalSlashIcon className="size-3.5 text-muted-foreground" aria-label={offline} />
                </span>
              ) : (
                modified && (
                  <span
                    className={cn("shrink-0 text-[11px] text-muted-foreground/70 tabular-nums", digit && "invisible")}
                  >
                    {relativeTime(modified)}
                  </span>
                )
              )}
              {/* Laid over the time, never in its place: the keycap is wider and
                  taller than the time, and swapping them moved the whole row. */}
              {digit && <Kbd className="absolute top-1/2 right-0 -translate-y-1/2">{digit}</Kbd>}
            </span>
            {/* A messenger's typing dots stand in for the last message while it works. */}
            {status === "in_progress" && !asking ? (
              <span className="flex h-[1lh] items-center text-ui">
                <TypingDots small />
              </span>
            ) : (
              glimpse && <span className="truncate text-ui text-foreground/70">{glimpse}</span>
            )}
          </span>}
        </button>
        </TooltipTrigger>
      </ContextMenuTrigger>
      <ContextMenuContent className="w-44">
        <ContextMenuItem className="text-ui" onSelect={onEdit}>
          Edit…
        </ContextMenuItem>
        <ContextMenuItem className="text-ui text-destructive" onSelect={onDelete}>
          Delete bot…
        </ContextMenuItem>
      </ContextMenuContent>
    </ContextMenu>
    <TooltipContent side="right">{bot.name}</TooltipContent>
    </Tooltip>
  );
}

/// A filter's pick on the rail, where its name has no room: the first letter
/// or digit knocked out of a filled square, a 16px glyph like the icons beside it.
function Initial({ name }: { name: string }) {
  return (
    <span className="flex size-4 items-center justify-center rounded-[4px] bg-current">
      <span className="text-[10px] leading-none font-semibold text-background">
        {name.match(/[\p{L}\p{N}]/u)?.[0]?.toUpperCase() ?? "?"}
      </span>
    </span>
  );
}

/// A task on the rail: a status dot in a bot row's box, the title in the
/// tooltip, and the full row's right-click menu through `menu`.
function RailTask({
  sessionId,
  label,
  status = "idle",
  asking = false,
  active,
  dim,
  onOpen,
  menu,
}: {
  /// Wraps the dot in the row's menu, `SessionMenu` or `DraftMenu`. A render
  /// prop because the menu's trigger has to sit inside the tooltip's root.
  menu: (trigger: React.ReactElement) => React.ReactNode;
  /// Absent on a draft, which has no transcript to warm or digit to answer.
  sessionId?: string;
  label: string;
  status?: SessionStatus;
  asking?: boolean;
  active: boolean;
  dim?: string;
  onOpen: () => void;
}) {
  const ref = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (active) ref.current?.scrollIntoView({ block: "nearest" });
  }, [active]);
  const prefetch = useHoverPrefetch(sessionId);
  const digit = useJumpDigit(sessionId ?? "");
  // An asking agent has stopped, so it keeps its yellow mark and no shimmer.
  const working = status === "in_progress" && !asking;

  return (
    <Tooltip>
      {menu(
      <TooltipTrigger asChild>
      <button
        ref={ref}
        type="button"
        onClick={onOpen}
        onPointerEnter={prefetch.onPointerEnter}
        onPointerLeave={prefetch.onPointerLeave}
        onPointerDown={prefetch.onPointerDown}
        aria-label={label}
        className={cn(
          "group/task relative flex h-8 w-full shrink-0 cursor-pointer items-center justify-center rounded-md",
          "transition-[color,background-color,opacity] focus-visible:ring-2 focus-visible:ring-sidebar-ring focus-visible:outline-none",
          active
            ? "bg-sidebar-accent text-sidebar-accent-foreground"
            : cn(
                "text-sidebar-foreground/80 hover:bg-sidebar-accent/50 data-[state=open]:bg-sidebar-accent/50",
                dim && cn(dim, "hover:opacity-100 data-[state=open]:opacity-100"),
              ),
        )}
      >
        {/* One dot that is the status: the full row's yellow and green for
            asking and unread, muted otherwise, and `shimmer-text`'s band
            passing over it while working. */}
        <span
          role="img"
          aria-label={asking ? "Waiting for you" : status === "completed" ? "Unread" : working ? "Working" : undefined}
          className={cn(
            "relative size-2 overflow-hidden rounded-full transition-colors",
            asking
              ? "bg-accent-command"
              : status === "completed"
                ? "bg-accent-add"
                : working || !active
                  ? "bg-muted-foreground/60 group-hover/task:bg-muted-foreground"
                  : "bg-foreground/70",
            digit && "invisible",
          )}
        >
          {working && <span className="shimmer-mask absolute inset-0 bg-foreground" />}
        </span>
        {digit && <Kbd className="absolute top-1/2 left-1/2 -translate-1/2">{digit}</Kbd>}
      </button>
      </TooltipTrigger>,
      )}
      <TooltipContent side="right">{label}</TooltipContent>
    </Tooltip>
  );
}

function HeadingRow({
  onClick,
  label,
  server = null,
  offline = false,
}: {
  onClick?: () => void;
  label: string;
  /// A remote project's server, drawn as a dimmer `-name` suffix so a
  /// hyphenated project still reads as two parts. Null for this Mac's.
  server?: string | null;
  offline?: boolean;
}) {
  // `pr-0.5` is the session rows' own right inset, so the plus lands under their
  // timestamps rather than short of them.
  const shared = cn(
    "flex min-h-6 items-center truncate pr-0.5 pl-2 text-ui text-muted-foreground/70",
    offline && "opacity-50",
  );
  const text = (
    <span className="truncate">
      {label}
      {server !== null && <span className="text-muted-foreground/40">-{server}</span>}
    </span>
  );
  const mark = offline && <span className="ml-2 shrink-0 text-muted-foreground/60">disconnected</span>;

  if (!onClick) {
    return (
      <div className={shared}>
        {text}
        {mark}
      </div>
    );
  }

  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={`New task in ${label}`}
      // Hover stops short of `--foreground`: at full strength the heading became
      // the brightest text in the pane, louder than the sessions it labels.
      className={cn(
        shared,
        "group/heading w-full cursor-pointer text-left transition-colors duration-150 hover:text-foreground/75",
      )}
    >
      {text}
      {mark}
      <Plus className="ml-auto size-3.5 shrink-0 opacity-0 transition-opacity duration-150 group-hover/heading:opacity-100" />
    </button>
  );
}

/// Hover-to-open for a filter's menu whose click does something else (steps to
/// the next pick). Radix only opens on a press, and a pass-by must not open
/// it, so both edges wait a beat. Spread `root` on the `DropdownMenu`,
/// `trigger` on its trigger, `content` on its content; call `clicked` from the
/// click.
function useHoverMenu() {
  const [open, setOpen] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  // Somebody clicking through picks is not asking for the list, so a click
  // holds hover-open off until the pointer leaves and comes back.
  const clicked = useRef(false);
  // A hover-opened list leaves focus where it was: taking it would pull the
  // caret out of a draft the reader is mid-sentence in.
  const byHover = useRef(false);
  useEffect(() => () => clearTimeout(timer.current), []);
  const hover = (next: boolean) => {
    clearTimeout(timer.current);
    if (next && clicked.current) return;
    timer.current = setTimeout(() => {
      if (next) byHover.current = true;
      setOpen(next);
    }, next ? 600 : 200);
  };

  return {
    // Not modal: a modal menu locks pointer events on everything else, so
    // leaving it could never close it.
    root: {
      open,
      // Radix only opens it from the keyboard here, the press being ours.
      onOpenChange: (next: boolean) => {
        if (next) byHover.current = false;
        setOpen(next);
      },
      modal: false,
    },
    trigger: {
      onPointerEnter: () => hover(true),
      onPointerLeave: () => {
        clicked.current = false;
        hover(false);
      },
      // Skips Radix's own toggle on press, so the click is the caller's alone.
      onPointerDown: (e: React.PointerEvent) => e.preventDefault(),
    },
    content: {
      // Focus handed back to the trigger on close opened its tooltip, which
      // then sat there until the pointer left and came back.
      onCloseAutoFocus: (e: Event) => e.preventDefault(),
      // Untyped on purpose: Radix keeps `onOpenAutoFocus` off the public
      // props but spreads it through to the focus scope all the same.
      ...{ onOpenAutoFocus: (e: Event) => byHover.current && e.preventDefault() },
      onPointerEnter: () => clearTimeout(timer.current),
      onPointerLeave: () => hover(false),
    },
    clicked: () => {
      clicked.current = true;
      clearTimeout(timer.current);
      setOpen(false);
    },
  };
}

/// Whether a filter's dots should be showing for a switch: true for a beat
/// after `activeIndex` moves. The dots are the one thing on screen that says
/// which entry of how many, which is exactly what a switch raises, and a chord
/// or swipe moves the filter with the pointer nowhere near it. Skipped on
/// mount, since arriving is not switching — and held as the index last flashed
/// for rather than a "have we mounted" flag, or StrictMode replaying the mount
/// effect over a ref that survives it reads the replay as a switch.
function useFlash(activeIndex: number): boolean {
  const [flashing, setFlashing] = useState(false);
  const flashed = useRef(activeIndex);
  useEffect(() => {
    if (flashed.current === activeIndex) return;
    flashed.current = activeIndex;
    setFlashing(true);
    const done = setTimeout(() => setFlashing(false), 1200);
    return () => clearTimeout(done);
  }, [activeIndex]);
  return flashing;
}

/// The rail's space switcher: a click steps to the next space, as the
/// titlebar's does, and resting on it opens the list, as the project filter's
/// does. The space in force by its initial, the stack icon for All.
function RailSpaces({
  spaces,
  space,
  onChange,
}: {
  spaces: string[];
  space: string | null;
  onChange: (space: string | null) => void;
}) {
  const menu = useHoverMenu();
  const label = space ?? "All Spaces";
  const entries = spaceEntries(spaces);
  const activeIndex = Math.max(0, entries.indexOf(space));
  const flashing = useFlash(activeIndex);
  const cycle = () => {
    menu.clicked();
    onChange(entries[(activeIndex + 1) % entries.length]);
  };
  // The rail project filter's band: the glyph over its dot track.
  const band = (
    <div
      role="button"
      tabIndex={0}
      aria-label={`Space: ${label}`}
      onClick={cycle}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          cycle();
        }
      }}
      className="group/spaces flex w-10 cursor-pointer flex-col items-center gap-1 rounded-md pt-2 pb-1 text-muted-foreground transition-colors select-none hover:bg-sidebar-accent/50 hover:text-foreground focus-visible:ring-2 focus-visible:ring-sidebar-ring focus-visible:outline-none"
    >
      {space === null ? <Square3Stack3DIcon className="size-4" /> : <Initial name={space} />}
      <DotTrack
        count={entries.length}
        activeIndex={activeIndex}
        className={cn(
          "transition-opacity duration-150 group-hover/spaces:opacity-100",
          flashing ? "opacity-100" : "opacity-0",
        )}
      />
    </div>
  );

  if (spaces.length < SPACE_MENU_FROM) return <RailTip on label={label}>{band}</RailTip>;

  return (
    <DropdownMenu {...menu.root}>
      <RailTip on={!menu.root.open} label={label}>
        <DropdownMenuTrigger asChild {...menu.trigger}>
          {band}
        </DropdownMenuTrigger>
      </RailTip>
      <DropdownMenuContent side="right" align="end" className="min-w-52" {...menu.content}>
        <SpaceList spaces={spaces} space={space} onChange={onChange} />
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/// The project filter. The label names the current scope and the dots under it
/// are the map: one per entry, **the active one always in the middle**, so the
/// row slides under a fixed centre rather than a marker travelling along a fixed
/// row. That is what keeps the indicator readable once there are more projects
/// than dots that fit.
///
/// Switching is a tap anywhere over the band, which becomes a menu once there
/// are enough projects to pick from.
function ProjectFilter({
  projects,
  value,
  onChange,
  iconOnly = false,
}: {
  projects: Project[];
  value: string | null;
  onChange: (path: string | null) => void;
  /// The rail's form: a folder for All, the project's initial otherwise, its
  /// name in the tooltip.
  iconOnly?: boolean;
}) {
  // "All" is an entry rather than a special case, so the tap, the dots and
  // the menu all walk one list and can't disagree about what's next.
  const entries = useMemo(
    () => [
      { path: null as string | null, name: "All Projects" },
      ...groupProjects(projects).map((g) => ({
        path: g.checkouts[0].path as string | null,
        name: projectLabel(g.name, soleServer(g.checkouts)),
      })),
    ],
    [projects],
  );

  // A detached project leaves its path behind in the stored filter. Falling back
  // to All is the only honest answer, and the dot track needs a real index.
  const found = entries.findIndex(
    (e) => e.path === value || (e.path && value && keyOfPath(projects, e.path) === keyOfPath(projects, value)),
  );
  const activeIndex = found === -1 ? 0 : found;
  const active = entries[activeIndex];

  const menuMode = entries.length - 1 >= PROJECT_MENU_FROM;

  // Wraps, since a tap has no direction and no dot to slide — a dead end at the
  // last entry would just look broken. Counted from the last entry asked for,
  // not the last one drawn: a switch loads that project's session, and a quick
  // second tap landing before the render read the old index and asked for the
  // same entry again, so it was lost.
  // Expires a second after the last tap, so a move made some other way
  // meanwhile (a chord, a swipe) cannot leave a stale count behind.
  const pending = useRef<number | null>(null);
  const pendingTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => {
    if (pending.current === activeIndex) pending.current = null;
  }, [activeIndex]);
  useEffect(() => () => clearTimeout(pendingTimer.current), []);
  const cycle = () => {
    playSwipeTick();
    const next = ((pending.current ?? activeIndex) + 1) % entries.length;
    pending.current = next;
    clearTimeout(pendingTimer.current);
    pendingTimer.current = setTimeout(() => (pending.current = null), 1000);
    onChange(entries[next].path);
  };

  const flashing = useFlash(activeIndex);

  // The band is the control, not the label: aiming at 20 characters of text
  // is what read as the tap working only sometimes. Nothing inside is a button
  // — one click target, so there is no inner element to swallow a tap or fire
  // twice.
  const band = (
    <div
      role="button"
      tabIndex={0}
      onClick={tap}
      onKeyDown={
        menuMode
          ? undefined
          : (e) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                cycle();
              }
            }
      }
      // The negative margin gives the band height without moving anything:
      // `items-center` keeps the column itself where it was. No focus ring: the
      // band is a strip of empty space, so a box drawn around it reads as a
      // stray frame rather than as the label being focused. Unselectable
      // because the label is the target's face, not prose — a double-click
      // aimed at the band highlighting it is only ever an accident.
      aria-label={iconOnly ? `Project: ${active.name}` : undefined}
      className={cn(
        "group/projects flex cursor-pointer flex-col select-none focus-visible:outline-none",
        iconOnly
          ? "w-full items-center rounded-md pt-2 pb-1 transition-colors hover:bg-sidebar-accent/50 focus-visible:ring-2 focus-visible:ring-sidebar-ring"
          : "-my-1 min-w-0 flex-1 items-start py-1 pl-1",
      )}
    >
      {/* Hugs its own contents, so the dots stay centred under the label rather
          than under the band. */}
      <div className="flex max-w-full flex-col items-center gap-1">
        {/* Lit from the band's hover rather than its own, so reaching anywhere
            on the strip says the strip is what answers. */}
        <span className="flex items-center gap-1 text-ui text-muted-foreground transition-colors group-hover/projects:text-foreground">
          {!iconOnly ? (
            <span className="max-w-40 truncate">{active.name}</span>
          ) : active.path === null ? (
            <FolderIcon className="size-4" />
          ) : (
            <Initial name={active.name} />
          )}
        </span>

        <DotTrack
          count={entries.length}
          activeIndex={activeIndex}
          className={cn(
            "transition-opacity duration-150 group-hover/projects:opacity-100",
            flashing ? "opacity-100" : "opacity-0",
          )}
        />
      </div>
    </div>
  );

  // The chord rides a real tooltip rather than sitting in the band, which is
  // where the rest of the app's chrome keeps one — inline it took width from a
  // project name already truncating at 40 characters, and appearing on hover
  // slid the dots sideways as it arrived.
  //
  // Its own delay, against the provider's zero: everywhere else a tooltip is
  // the only thing a bare icon has to say for itself, where this control names
  // itself on its face. Passing over it on the way to the list below should not
  // put a chip on screen.
  const withHint = (trigger: React.ReactElement) =>
    iconOnly ? (
      // The name alone, the rail's face being an initial. Shut while the menu
      // is open, which lists the same thing where the tip would sit.
      <RailTip on={!menuOpen} label={active.name}>
        {trigger}
      </RailTip>
    ) : entries.length < 2 ? (
      trigger
    ) : (
      <Tooltip delayDuration={400}>
        <TooltipTrigger asChild>{trigger}</TooltipTrigger>
        <TooltipContent side="bottom" align="start" className="flex items-center gap-1.5 px-1.5">
          <ShortcutKeys ids={["filter.prev", "filter.next"]} />
          {HAS_SWIPE && "or swipe anywhere on the sidebar"}
        </TooltipContent>
      </Tooltip>
    );

  const menu = useHoverMenu();
  const menuOpen = menu.root.open;

  // Below the threshold there is no menu, and closing one does nothing.
  function tap() {
    menu.clicked();
    cycle();
  }

  if (!menuMode) return withHint(band);

  const trigger = (
    <DropdownMenuTrigger asChild {...menu.trigger}>
      {band}
    </DropdownMenuTrigger>
  );

  // A tap steps, as below the threshold, and a hover opens the list; the
  // keyboard still opens it through the trigger.
  return (
    <DropdownMenu {...menu.root}>
      {iconOnly ? withHint(trigger) : trigger}
      <DropdownMenuContent
        align="start"
        side={iconOnly ? "right" : undefined}
        className="min-w-52"
        {...menu.content}
      >
        <DropdownMenuRadioGroup
          // Radix radio values are strings, so All rides on the empty one — no
          // path is ever empty, so the two can't collide.
          value={value ?? ""}
          onValueChange={(next) => onChange(next === "" ? null : next)}
        >
          {entries.map((entry) => (
            // Two projects can share a folder name, so the full path is the
            // tooltip rather than the label.
            <DropdownMenuRadioItem
              key={entry.path ?? ""}
              value={entry.path ?? ""}
              title={entry.path ?? undefined}
              className="text-ui"
            >
              <span className="truncate">{entry.name}</span>
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
        {/* The tooltip's hint, moved in here: the menu opens where the tooltip
            would, so the two drawn together covered each other. */}
        <DropdownMenuSeparator />
        <div className="flex flex-col items-start gap-1 px-2 py-1 text-xs text-muted-foreground">
          <ShortcutKeys ids={["filter.prev", "filter.next"]} />
          {HAS_SWIPE && <span>or swipe the sidebar</span>}
        </div>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/// One hover control on a session row. Stops the click from reaching the row's
/// own handler, so acting on a session never also selects it.
export function RowAction({
  label,
  active,
  onClick,
  children,
}: {
  label: string;
  active: boolean;
  onClick: (e: React.MouseEvent<HTMLButtonElement>) => void;
  children: React.ReactNode;
}) {
  return (
    // Delayed, unlike the app's default: the row is swept past on the way to
    // other rows, and a tooltip on every pass reads as noise.
    <Tooltip delayDuration={600}>
      <TooltipTrigger asChild>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label={label}
          aria-pressed={active}
          onClick={(e) => {
            e.stopPropagation();
            onClick(e);
          }}
          className={active ? "text-foreground" : "text-muted-foreground"}
        >
          {children}
        </Button>
      </TooltipTrigger>
      <TooltipContent side="bottom">{label}</TooltipContent>
    </Tooltip>
  );
}

/// The fork submenu's rows, in the order they are drawn. The number key that
/// picks one is its position here — same rule `VIEW_TABS` accelerators follow —
/// so reordering moves the digits with it and there is no second table to fall
/// out of step with the labels.
const FORKS = [
  { label: "Fork in new worktree", worktree: true },
  { label: "Fork here", worktree: false },
] as const;

/// The row's right-click menu. Delete confirms in place — a second surface for
/// two words costs more than it protects, and the menu is already open under the
/// cursor. Both steps live in one `Content` so the menu holds its position
/// across the swap; reanchoring mid-decision would move the target being aimed
/// at.
///
/// `confirming` resets on open rather than on close. The content unmounts either
/// way, but the state lives out here, so without it a cancelled delete would
/// reopen already armed.
///
/// A context menu can't be opened programmatically, so `ContextMenu` takes no
/// `open` — the trigger's own `data-state` is what the row styles off, and there
/// is no second copy of the flag to fall out of step with it. The row's ⋯
/// button reaches it by dispatching a `contextmenu` event instead.
export function RowMenu({
  onFork,
  forkDisabled,
  aside,
  onSetAside,
  onDelete,
  onDetach,
  detachLabel = "Detach from parent",
  attachBots,
  onAttach,
  onMarkUnread,
  onSettle,
  onUnsettle,
  pin,
  children,
}: {
  onFork: (worktree: boolean) => void;
  /// The session's turn is in flight. The CLI forks by reading its transcript,
  /// which a live child is appending to mid-turn, so a fork taken now can
  /// inherit half a turn. `SessionManager::fork` refuses on the same question
  /// (`turn_in_flight`, which is exactly `in_progress`) and nothing wider —
  /// a session still running a background task forks fine.
  forkDisabled: boolean;
  onDelete: () => void;
  /// Absent on a row that isn't nested — there is nothing to detach from, and
  /// a disabled item on every row in the list would be noise rather than a
  /// promise of something coming.
  onDetach?: () => void;
  /// What the parent is called, where "parent" undersells it: a bot.
  detachLabel?: string;
  /// The bots this row can be handed to. Absent or empty draws no item: a
  /// bot's own chat or task, or no bot with a chat.
  attachBots?: AttachTarget[];
  onAttach?: (bot: Bot) => void;
  /// Absent where the mark would say nothing: a settled session is a history
  /// row with no Completed run to rejoin, and one already unread or mid-turn
  /// has nothing to take back.
  onMarkUnread?: () => void;
  /// Absent where the row draws Settle itself, as every full sidebar row does.
  onSettle?: () => void;
  /// Settle's reverse, absent for the same reason.
  onUnsettle?: () => void;
  pin?:{ pinned: boolean; toggle: () => void };
  /// Whether the row reads as set aside, and so which way the item turns.
  /// Absent where the item would move nothing.
  aside?: boolean;
  onSetAside: (aside: boolean) => void;
  children: React.ReactNode;
}) {
  const [confirming, setConfirming] = useState(false);
  // Radix moves DOM focus onto the sub's own content only once the pointer (or
  // an arrow key) actually enters it — hovering the trigger alone opens the
  // submenu but leaves focus behind on the trigger. Reading `open` instead of
  // focus location is what lets a number fire the moment the submenu is drawn,
  // without the cursor ever crossing into it.
  const [forkOpen, setForkOpen] = useState(false);
  // A digit clicks the row rather than calling `onFork` directly, so closing the
  // menu and restoring focus stay Radix's job — picking by key and picking by
  // mouse then cannot end in different states.
  const forkRefs = useRef<(HTMLDivElement | null)[]>([]);

  return (
    <ContextMenu onOpenChange={(open) => open && setConfirming(false)}>
      <ContextMenuTrigger asChild>{children}</ContextMenuTrigger>

      {/* Portaled, so a click in here never reaches the row's select handler. */}
      {/* Fixed rather than fitted, so the frame doesn't resize under the cursor
          when Delete swaps the confirm step in. Set by the longest row it draws
          — 'Detach from parent', not the confirm buttons, which answer a
          question the heading above them has already asked and are one word
          each because of it. */}
      {/*
          The digit listener lives up here rather than on the sub's own content:
          `SubContent` renders through a portal, so a handler placed there only
          ever fires once focus — not just the open submenu — has moved inside
          it. React still delivers the event here through the component tree
          rather than the DOM one, so this fires the instant the submenu opens,
          whether that happened by hover or by keyboard, and no matter which of
          the two elements the key lands on.
      */}
      <ContextMenuContent
        // Wider where one bot is named on its item, so the name has room; still
        // fixed per row, which is what the width is for.
        className={onAttach && attachBots?.length === 1 ? (attachBots[0].where ? "w-64" : "w-56") : "w-40"}
        onKeyDown={(e) => {
          if (!forkOpen) return;
          const picked = forkRefs.current[Number(e.key) - 1];
          if (!picked) return;
          // Holds the digit back from Radix's own typeahead, which would
          // otherwise read it as a search letter and jump focus instead.
          e.preventDefault();
          picked.click();
        }}
      >
        {confirming ? (
          <>
            {/* No title in the copy: the menu opens on the row, which stays on
                screen beside it and already names the session. */}
            <p className="px-1.5 py-1 text-ui text-muted-foreground">
              Are you sure?
            </p>

            {/* Items rather than buttons, so selecting either closes the menu on
                its own — nothing here can reopen it, and a stranded confirm step
                is the one state with no way out but Escape. */}
            <div className="mt-1 flex gap-1">
              <ContextMenuItem className="flex-1 justify-center text-ui">
                Cancel
              </ContextMenuItem>
              <ContextMenuItem
                variant="destructive"
                onSelect={onDelete}
                className="flex-1 justify-center bg-destructive/10 text-ui"
              >
                Delete
              </ContextMenuItem>
            </div>
          </>
        ) : (
          <>
            {/* A submenu because the two forks differ in where the copy
                *runs*, not in what it copies — both carry the whole
                conversation. Flattening them into two top-level items would put
                the rarer choice beside Delete on every row. */}
            <ContextMenuSub onOpenChange={setForkOpen}>
              <ContextMenuSubTrigger
                disabled={forkDisabled}
                className="text-ui"
              >
                <GitBranchPlus />
                Fork
              </ContextMenuSubTrigger>

              {/* Sized by its own rows. Nothing swaps in here, so there is
                  no second layout to hold a width for. */}
              <ContextMenuSubContent>
                {FORKS.map((fork, i) => (
                  <ContextMenuItem
                    key={fork.label}
                    ref={(el) => {
                      forkRefs.current[i] = el;
                    }}
                    className="text-ui"
                    onSelect={() => onFork(fork.worktree)}
                  >
                    {fork.label}
                    <Kbd className="ml-auto">{i + 1}</Kbd>
                  </ContextMenuItem>
                ))}
              </ContextMenuSubContent>
            </ContextMenuSub>

            {pin && (
              <ContextMenuItem className="text-ui" onSelect={pin.toggle}>
                <Pin />
                {pin.pinned ? "Unpin" : "Pin"}
              </ContextMenuItem>
            )}

            {aside !== undefined && (
              <ContextMenuItem className="text-ui" onSelect={() => onSetAside(!aside)}>
                {aside ? <ArchiveRestore /> : <Archive />}
                {aside ? "Bring back" : "Set aside"}
              </ContextMenuItem>
            )}

            {onMarkUnread && (
              <ContextMenuItem className="text-ui" onSelect={onMarkUnread}>
                <Circle />
                Mark unread
              </ContextMenuItem>
            )}

            {onSettle && (
              <ContextMenuItem className="text-ui" onSelect={onSettle}>
                <Check />
                Settle
              </ContextMenuItem>
            )}

            {onUnsettle && (
              <ContextMenuItem className="text-ui" onSelect={onUnsettle}>
                <Undo2 />
                Unsettle
              </ContextMenuItem>
            )}

            {onDetach && (
              <ContextMenuItem className="text-ui" onSelect={onDetach}>
                <Unlink />
                {detachLabel}
              </ContextMenuItem>
            )}

            {/* One bot is a pick already made, so it is named on the item itself. */}
            {onAttach && attachBots?.length === 1 && (
              <ContextMenuItem className="text-ui" onSelect={() => onAttach(attachBots[0].bot)}>
                <Link2 />
                <span className="shrink-0">Attach to</span>
                <AttachBotName target={attachBots[0]} />
              </ContextMenuItem>
            )}

            {onAttach && attachBots && attachBots.length > 1 && (
              <ContextMenuSub>
                <ContextMenuSubTrigger className="text-ui">
                  <Link2 />
                  Attach to bot
                </ContextMenuSubTrigger>
                <ContextMenuSubContent className="max-w-64">
                  {attachBots.map((target) => (
                    <ContextMenuItem key={target.bot.id} className="text-ui" onSelect={() => onAttach(target.bot)}>
                      <AttachBotName target={target} />
                    </ContextMenuItem>
                  ))}
                </ContextMenuSubContent>
              </ContextMenuSub>
            )}

            {/* `preventDefault` holds the menu open — an item select closes it by
                default, which would take the confirm step down with it. */}
            <ContextMenuItem
              variant="destructive"
              className="text-ui"
              onSelect={(e) => {
                e.preventDefault();
                setConfirming(true);
              }}
            >
              <Trash2 />
              Delete
            </ContextMenuItem>
          </>
        )}
      </ContextMenuContent>
    </ContextMenu>
  );
}

/// A bot in the Attach menu: its face and name, and its machine after them
/// where that is not the row's, so two bots of one name tell apart.
function AttachBotName({ target: { bot, where } }: { target: AttachTarget }) {
  return (
    <>
      <BotAvatar seed={bot.id} avatar={bot.avatar} still className="size-4 shrink-0" />
      <span className="truncate">{bot.name}</span>
      {where && <span className="ml-auto shrink-0 pl-2 text-muted-foreground">{where}</span>}
    </>
  );
}

/// Connector geometry, in px from the row's left edge. `RAIL_X` sits just
/// inside the unread rail's own 8px slot, `STEP` is one level of nesting, and
/// `ELBOW` is how far the horizontal reaches before the title starts.
const RAIL_X = 12;
const STEP = 12;
const ELBOW = 10;

/// A saved task, drawn as a session row with its created time. No mark says
/// "draft": the drafts view is the only place one is drawn. No rail and no
/// hover controls, since nothing has run. Delete sits on right-click, asking
/// first the way a session row's does, since the text is the reader's own.
function DraftRow({
  draft,
  active,
  onOpen,
  onDelete,
}: {
  draft: Draft;
  active: boolean;
  onOpen: (id: string) => void;
  onDelete: (id: string) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (active) ref.current?.scrollIntoView({ block: "nearest" });
  }, [active]);

  return (
    <DraftMenu onDelete={() => onDelete(draft.id)}>
      <div
        ref={ref}
        role="button"
        tabIndex={0}
        onClick={() => onOpen(draft.id)}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            onOpen(draft.id);
          }
        }}
        className={cn(
          "relative flex min-h-7 w-full cursor-pointer items-center rounded-md pr-0.5 pl-2 transition-colors select-none",
          "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-sidebar-ring",
          "data-[state=open]:bg-sidebar-accent/50",
          active
            ? "bg-sidebar-accent text-sidebar-accent-foreground"
            : "text-sidebar-foreground/80 hover:bg-sidebar-accent/50",
        )}
      >
        <span className="min-w-0 flex-1 truncate text-ui">{draftTitle(draft)}</span>
        <span className="shrink-0 pl-2 text-ui text-muted-foreground">
          {relativeTime(draft.created)}
        </span>
      </div>
    </DraftMenu>
  );
}

/// A draft's right-click menu: Delete, asking first. Shared by the drafts
/// view's row and the rail's dot.
function DraftMenu({ onDelete, children }: { onDelete: () => void; children: React.ReactNode }) {
  const [confirming, setConfirming] = useState(false);
  return (
    <ContextMenu onOpenChange={(open) => open && setConfirming(false)}>
      <ContextMenuTrigger asChild>{children}</ContextMenuTrigger>
      <ContextMenuContent className="w-40">
        {confirming ? (
          <>
            <p className="px-1.5 py-1 text-ui text-muted-foreground">Are you sure?</p>
            <div className="mt-1 flex gap-1">
              <ContextMenuItem className="flex-1 justify-center text-ui">Cancel</ContextMenuItem>
              <ContextMenuItem
                variant="destructive"
                onSelect={onDelete}
                className="flex-1 justify-center bg-destructive/10 text-ui"
              >
                Delete
              </ContextMenuItem>
            </div>
          </>
        ) : (
          <ContextMenuItem
            variant="destructive"
            className="text-ui"
            onSelect={(e) => {
              e.preventDefault();
              setConfirming(true);
            }}
          >
            <Trash2 />
            Delete
          </ContextMenuItem>
        )}
      </ContextMenuContent>
    </ContextMenu>
  );
}

/// A session's right-click menu, worked out from the row's own state. One
/// place for the full row and the rail's dot, so the two can never offer
/// different verbs on the same session.
function SessionMenu({
  item,
  status,
  aside,
  nested,
  inheritsPin,
  onSetFlags,
  onFork,
  onDelete,
  onDetach,
  attachBots,
  onAttach,
  onMarkUnread,
  rail = false,
  children,
}: Pick<
  React.ComponentProps<typeof SessionRow>,
  | "item"
  | "status"
  | "aside"
  | "nested"
  | "inheritsPin"
  | "onSetFlags"
  | "onFork"
  | "onDelete"
  | "onDetach"
  | "attachBots"
  | "onAttach"
  | "onMarkUnread"
> & {
  /// The rail's dot, which has no room for the row's own Settle button.
  rail?: boolean;
  children: React.ReactNode;
}) {
  return (
    <RowMenu
      onFork={(worktree) => void onFork(item.sessionId, worktree)}
      forkDisabled={status === "in_progress"}
      onDelete={() => void onDelete(item.sessionId)}
      onDetach={nested ? () => void onDetach(item.sessionId) : undefined}
      attachBots={attachBots}
      onAttach={onAttach && ((bot) => void onAttach(item.sessionId, bot))}
      // Never on a settled row, whose list draws no aside run.
      aside={item.archived ? undefined : aside}
      onSetAside={(v) =>
        // Setting aside unpins, or the row would stay up in Pinned.
        void onSetFlags(item.sessionId, v ? { aside: true, pinned: false } : { aside: false })
      }
      // Only a read, finished session can take the mark back: a settled one
      // has left the live list the Completed run lives in, and anything but
      // `idle` is either already unread or still working.
      //
      // `forkFrom` is the third: a fork is lazy, so its row sits at `idle`
      // holding a copied conversation the CLI has not carried out yet and no
      // turn of its own. An unread mark there would put a session that has
      // never run into the Completed run and onto the dock badge. The flag is
      // cleared by the first send, which is also the first turn there is
      // anything to read. Known ceiling: a session whose spawn failed outright
      // sits at `idle` having run nothing either, and the index says nothing
      // that tells it from one that has run and been read.
      onMarkUnread={
        status === "idle" && !item.archived && !item.forkFrom
          ? () => onMarkUnread(item.sessionId)
          : undefined
      }
      // Never mid-turn, for the reason the row's own button is hidden then.
      onSettle={
        rail && !item.archived && status !== "in_progress"
          ? () => void onSetFlags(item.sessionId, { archived: true })
          : undefined
      }
      onUnsettle={rail && item.archived ? () => void onSetFlags(item.sessionId, { archived: false }) : undefined}
      // Absent on a row that follows a pinned ancestor: it sits in Pinned
      // whichever way its own flag reads, so the verb would move nothing and
      // leave a flag behind. Absent on a settled row too, where the list draws
      // no Pinned group.
      pin={
        inheritsPin || item.archived
          ? undefined
          : {
              pinned: !!item.pinned,
              toggle: () =>
                onSetFlags(
                  item.sessionId,
                  item.aside && !item.pinned ? { pinned: true, aside: false } : { pinned: !item.pinned },
                ),
            }
      }
    >
      {children}
    </RowMenu>
  );
}

function SessionRow({
  item,
  depth,
  guides,
  opens,
  status,
  asking,
  kids,
  pr,
  active,
  faded = false,
  offline = null,
  aside = false,
  marksLive = true,
  onSelect,
  onDragStart,
  nested = false,
  inheritsPin = false,
  onSetFlags,
  onFork,
  onDelete,
  onDetach,
  attachBots,
  onAttach,
  onMarkUnread,
}: {
  item: SessionIndexItem;
  /// Levels below the top; 0 draws no connector at all. See [`sessionRows`] —
  /// these three come out of the same walk that ordered the list.
  depth: number;
  guides: boolean[];
  opens: boolean;
  status: SessionStatus;
  asking: boolean;
  /// Its hidden subtasks, drawn as a spinner while any works.
  kids?: Kids;
  /// The pull request this row is marked with, already narrowed to one where
  /// the branch carries several. Undefined covers both "no PR" and "we couldn't
  /// ask" — the mark is decoration, so the two read the same.
  pr?: PrMark;
  active: boolean;
  faded?: boolean;
  /// Its server is not connected, said as the mark's tooltip. The row is what
  /// the server last answered, so nothing on it is live.
  offline?: string | null;
  /// Drawn in its project's set-aside run, or flagged aside itself. Faded
  /// further than `faded`, since the reader asked for it out of the way.
  aside?: boolean;
  /// Something is still refreshing this row's mark. False in the archived view,
  /// which asks for no repos — see the call site.
  marksLive?: boolean;
  onSelect: (sessionId: string) => void;
  /// Warms the row's transcript once the pointer has rested on it, so the click
  /// finds it loaded. Loads without selecting.
  /// Wires the row for dragging onto the transcript column. See `startSessionDrag`.
  onDragStart?: (e: React.PointerEvent<HTMLDivElement>) => void;
  /// This row has a parent in the same list, so 'Detach from parent' is a real
  /// offer. Kept apart from `depth` only because a cyclic index draws a row at
  /// the top level that still has a link worth cutting.
  nested?: boolean;
  /// This row is in the Pinned group through an ancestor *and* carries no pin
  /// of its own. Pinning it would then decide nothing on screen — the row stays
  /// where it is either way — so the action is dropped rather than left
  /// offering a verb that moves nothing and leaves a flag behind. A row holding
  /// its own pin keeps the action whatever its ancestor does: that flag is the
  /// one thing there the reader can still be surprised by later.
  inheritsPin?: boolean;
  onSetFlags: (
    sessionId: string,
    flags: { archived?: boolean; pinned?: boolean; aside?: boolean },
  ) => Promise<void>;
  onFork: (sessionId: string, worktree: boolean) => Promise<void>;
  onDelete: (sessionId: string) => Promise<void>;
  onDetach: (sessionId: string) => Promise<void>;
  attachBots?: AttachTarget[];
  onAttach?: (sessionId: string, bot: Bot) => Promise<void>;
  onMarkUnread: (sessionId: string) => void;
}) {
  // The keyboard shortcut can walk the selection past the fold, and `nearest`
  // means a row selected by click — already in view — doesn't scroll at all.
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (active) ref.current?.scrollIntoView({ block: "nearest" });
  }, [active]);

  const prefetch = useHoverPrefetch(item.sessionId);

  // The rail this row elbows onto is its parent's, one step to the left of the
  // one it opens for its own children.
  const ownRail = RAIL_X + (depth - 1) * STEP;
  const parentCarriesOn = guides[depth - 1] ?? false;
  // The trailing slot is drawing a spinner or an orb rather than a timestamp.
  // An offline row's mark stays under the cursor like the orb does, since its
  // tooltip is the only place the reason is said.
  const live = !!offline || (marksLive && pr?.checksState === "RUNNING") || status === "in_progress";
  // While the jump modifier is held, this row's digit takes the slot.
  const digit = useJumpDigit(item.sessionId);

  return (
    <SessionMenu
      item={item}
      status={status}
      aside={aside}
      nested={nested}
      inheritsPin={inheritsPin}
      onSetFlags={onSetFlags}
      onFork={onFork}
      onDelete={onDelete}
      onDetach={onDetach}
      attachBots={attachBots}
      onAttach={onAttach}
      onMarkUnread={onMarkUnread}
    >
      {/* A button can't nest a button, so the row is a div with a click handler
          and the pin/settle controls are the only real buttons inside it. */}
      <div
        ref={ref}
        role="button"
        tabIndex={0}
        onClick={() => void onSelect(item.sessionId)}
        onPointerEnter={prefetch.onPointerEnter}
        onPointerLeave={prefetch.onPointerLeave}
        onPointerDown={(e) => {
          prefetch.onPointerDown();
          onDragStart?.(e);
        }}
        onKeyDown={(e) => {
          // Keys bubbling up from the hover buttons are theirs: taking Enter
          // here would cancel the button's own click and select the row.
          if (e.target !== e.currentTarget) return;
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            void onSelect(item.sessionId);
          }
        }}
        className={cn(
          // No vertical padding: the 24px hover buttons are the tallest thing in
          // the row, so they'd add to any padding here and make the row grow the
          // moment these controls landed. `min-h` keeps the height when they're
          // the only thing not rendered — an empty row still matches a populated
          // one.
          // No left padding and no `gap`: the unread rail's own 8px slot is the
          // indent that padding used to provide, so the title sits exactly where
          // it always did and the rail can still touch the row's edge. The one
          // gap that remains — title to hover controls — is `pl-2` on that slot.
          "group relative flex min-h-7 w-full cursor-pointer items-center rounded-md pl-0 pr-0.5",
          // Opacity is in the transition list for the faded rows below. It has
          // to ride the same declaration: `transition-colors` and
          // `transition-opacity` both set `transition-property`, so `cn` would
          // merge one away and the row would lose its hover fill animation.
          "transition-[color,background-color,opacity]",
          // Held back rather than hidden, and brought back to full strength the
          // moment the row is reached for — the fade sorts the list at a glance
          // and must not make an old row harder to read once it's the one being
          // used.
          (faded || aside) &&
            !active &&
            "hover:opacity-100 focus-visible:opacity-100 data-[state=open]:opacity-100",
          !active && (aside ? "opacity-30" : faded && "opacity-50"),
          "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-sidebar-ring",
          // `data-state` is the trigger's, set on this element by
          // `ContextMenuTrigger asChild` — an open menu holds the row lit, since
          // the cursor is over the menu rather than the row it belongs to. In the
          // inactive branch only: the selected row's fill is already stronger.
          active
            ? "bg-sidebar-accent text-sidebar-accent-foreground"
            : "text-sidebar-foreground/80 hover:bg-sidebar-accent/50 data-[state=open]:bg-sidebar-accent/50",
        )}
      >
        {/* Two things put a mark here, and both are the reader's to clear: the
            session finished and hasn't been read, or it has stopped and is
            waiting on an answer. Working is shown on the right instead, in place
            of the timestamp — this rail is the "over to you" mark alone, so it
            keeps the left edge it can be scanned down.

            Waiting wins where both could apply, and it is the command yellow
            against the finished green: one is news that will keep, the other is
            an agent standing still until it is dealt with. `--accent-command`
            rather than a fresh amber, so the app keeps to one yellow — it
            already means "this is for you" wherever a slash command is drawn.

            The slot is always here and the rail inside it is what comes and
            goes: a mark that reflows the title would shift the text of a row
            just because its agent finished. A fixed height rather than the row's
            own, so the rail reads the same length whatever the row grows to. */}
        <span className="flex w-2 shrink-0 items-center self-stretch">
          {(asking || status === "completed") && (
            <span
              role="img"
              aria-label={asking ? "Waiting for you" : "Unread"}
              className={cn(
                "h-1.5 w-0.5 rounded-[1px]",
                asking ? "bg-accent-command" : "bg-accent-add",
              )}
            />
          )}
        </span>

        {/* The lineage, drawn as rails: this row elbows onto its parent's, and
            an ancestor's carries straight through to the last row of its
            subtree. Aria-hidden and never a target — it is a picture of the
            list's own shape, and a screen reader reads the rows in the order
            they are drawn anyway.

            Every piece sits on its own pixel and no two overlap.
            `--sidebar-border` is white at 8%, so two segments sharing a column
            stack to ~15% and read as a bright patch halfway down the rail. */}

        {/* One pass-through per ancestor above this row's own parent whose line
            is still open, each on its own column. */}
        {guides.slice(0, -1).map(
          (open, level) =>
            open && (
              <span
                key={level}
                aria-hidden
                className="pointer-events-none absolute top-0 -bottom-px w-px bg-sidebar-border"
                style={{ left: RAIL_X + level * STEP }}
              />
            ),
        )}

        {depth > 0 && (
          <>
            {/* Stops at the elbow unless the parent's rail carries on below —
                never a full-height line with the corner drawn over half of it.
                Rows sit in a `gap-px` column, so a piece that carries on has to
                reach 1px past its own bottom edge or the rail reads dashed. */}
            <span
              aria-hidden
              className="pointer-events-none absolute top-0 w-px bg-sidebar-border"
              style={{
                left: ownRail,
                height: parentCarriesOn ? "calc(100% + 1px)" : "50%",
              }}
            />
            {/* Square corner, started one pixel clear of the vertical's own
                column. */}
            <span
              aria-hidden
              className="pointer-events-none absolute h-px bg-sidebar-border"
              style={{ left: ownRail + 1, top: "50%", width: ELBOW - 5 }}
            />
          </>
        )}

        {/* The rail this row opens for the rows under it, from its own centre
            down. Without it a parent's line would start a row late. */}
        {opens && (
          <span
            aria-hidden
            className="pointer-events-none absolute -bottom-px w-px bg-sidebar-border"
            style={{ left: RAIL_X + depth * STEP, top: "50%" }}
          />
        )}

        {/* A fixed slot rather than padding, so every row at a level starts its
            title on the same column whatever else the row is carrying. */}
        {depth > 0 && (
          <span aria-hidden className="shrink-0" style={{ width: ownRail + ELBOW - 8 }} />
        )}

        {/* Ahead of the title, and it takes no room when there is none — unlike
            the rail beside it, which holds its slot. The two differ because the
            rail comes and goes on the *same* row as its agent works, where a
            branch either has a pull request or does not: a row that never gets
            one would otherwise pay for the mark forever, and most never do.

            The rail keeps the outer edge because it is the "over to you" mark
            and clears when the reader deals with it, where this is a standing
            fact about the branch.

            Glyph and colour are [PrStateIcon]'s, shared with the panel's own
            header — the mark and the thing it points at have to match, and two
            copies of that table drift on exactly the state nobody was looking
            at. Emerald open, muted draft, purple merged, and red wherever CI
            has failed on one still open.

            Merged earns a mark for a different reason than the other two do.
            They say "this branch has somewhere to land"; it says the work
            landed, so the row is one to archive — which is the question asked
            of this list at the end of a day, and until now had to be answered
            by opening every session in turn.

            `title` rather than a tooltip: this is a decoration on a row that is
            itself a control, and a tooltip on it would open every time the
            cursor crossed the list. Number first and the state after it, since
            the state is a clause now that a failure can extend it. */}
        {pr && (
          <span
            className="mr-1 flex shrink-0 items-center"
            title={`Pull request #${pr.number} · ${prStateLabel(pr).toLowerCase()}`}
          >
            <PrStateIcon pr={pr} strokeWidth={1.5} />
          </span>
        )}

        {/* Its hidden subtasks at work, beside the PR's mark for the same
            reason: taking no room where there is nothing to say. */}
        {kids?.working && <SubtaskSpinner className="mr-1" />}

        {/* The hover buttons float over this title's tail, and a mask fades
            the text out under them. A mask rather than a filled backdrop: the
            sidebar is glass, so no fill matches what is behind it. A live row's
            buttons sit left of the orb and cover more. */}
        <span
          className={cn(
            "min-w-0 flex-1 truncate text-ui",
            live
              ? "row-reached:[mask-image:linear-gradient(to_left,transparent_48px,black_64px)]"
              : "row-reached:[mask-image:linear-gradient(to_left,transparent_24px,black_40px)]",
          )}
        >
          {item.title}
        </span>

        {/* The slot is the timestamp's alone; the hover buttons float over it
            and the title's tail. Sharing a cell sized it to the buttons on
            every row, cutting each title for controls only one row shows. */}
        <div className="flex shrink-0 items-center self-stretch pl-2 text-ui">
          <span
            className={cn(
              "pointer-events-none relative flex items-center whitespace-nowrap text-ui text-muted-foreground transition-opacity duration-150",
              // Only the timestamp gives way to the buttons. Something in
              // flight is still in flight under the cursor.
              !live && !digit && "row-reached:opacity-0",
            )}
          >
            {/* The orb takes the timestamp's place rather than a slot of its
                own: a row that's working right now is the one row whose "last
                activity" reads as stale, and one indicator per row is what keeps
                the right edge quiet. */}
            {/* Three things want this one slot, and the order is the whole of
                the rule. Checks win: the orb says the agent is working, which
                the reader already knows because they set it going and the
                transcript is one click away — where CI reports on a machine
                elsewhere, on its own schedule, and this row is the only place
                that lands. The orb comes next, for the same reason it beats the
                timestamp: "last activity" is the least useful thing to say
                about a row with anything in flight.

                Same dashed spinner and same command yellow the PR panel's own
                pending check row uses, at the same 3s turn: one glyph for one
                fact, so a reader who has seen it in the pane knows it here. It
                is deliberately not a *verdict* — a check that passed or failed
                is settled, and the row goes back to its timestamp rather than
                growing a second colour to decode.

                `mr-[3px]` sits it on the orb's centre line: the glyph is 14px
                against the orb's 20px box, and both are flush right, so without
                it the mark shifts sideways row to row. */}
            <span className={cn("flex items-center", digit && "invisible")}>
              {offline ? (
                // Ahead of the orb and the checks, which would animate a claim
                // nobody can currently make. Hovered for the reason, since the
                // fade alone cannot say a sandbox stopped.
                <span className="pointer-events-auto mr-[3px] flex" title={offline}>
                  <SignalSlashIcon className="size-3.5" aria-label={offline} />
                </span>
              ) : marksLive && pr?.checksState === "RUNNING" ? (
                <ChecksRunningIcon className="mr-[3px]" />
              ) : status === "in_progress" ? (
                <Orb state="working" label="Working" />
              ) : (
                relativeTime(item.modified)
              )}
            </span>
            {/* Over the slot rather than in it, so the slot keeps its width and
                the title beside it doesn't re-truncate while the modifier is held. */}
            {digit && <Kbd className="absolute top-1/2 right-0 -translate-y-1/2">{digit}</Kbd>}
          </span>

          {/* `pointer-events-none` keeps the invisible buttons unclickable. */}
          <div
            className={cn(
              "pointer-events-none absolute inset-y-0 flex items-center gap-0.5 opacity-0 transition-opacity duration-150 row-reached:pointer-events-auto row-reached:opacity-100",
              // Beside the orb's 20px box rather than over it.
              live ? "right-6.5" : "right-0.5",
            )}
          >
            {/* Opens the right-click menu under the button: a synthetic
                `contextmenu` bubbles to the row's trigger, which anchors the
                menu at the event's point. One menu, two ways in. */}
            <Button
              variant="ghost"
              size="icon-xs"
              aria-label="More"
              className="text-muted-foreground"
              onClick={(e) => {
                e.stopPropagation();
                const r = e.currentTarget.getBoundingClientRect();
                e.currentTarget.dispatchEvent(
                  new MouseEvent("contextmenu", {
                    bubbles: true,
                    cancelable: true,
                    clientX: r.left,
                    clientY: r.bottom + 4,
                  }),
                );
              }}
            >
              <Ellipsis />
            </Button>

            {/* No Settle while a turn is in flight: settling kills the child,
                so the turn would die mid-work with nothing saying so. Unsettle
                stays, since a settled row has no turn. */}
            {(item.archived || status !== "in_progress") && (
              <RowAction
                label={item.archived ? "Unsettle" : "Settle"}
                active={item.archived}
                onClick={(e) => {
                  // Fired on the click, not after the write lands: the burst is
                  // the button's own answer, and the row is gone from this list a
                  // frame later. The celebration sound stays with the write in
                  // `App`, where the flag is confirmed.
                  if (!item.archived) burstConfetti(e.currentTarget);
                  onSetFlags(item.sessionId, { archived: !item.archived });
                }}
              >
                {/* Settle reads as "check this off"; unsettle isn't a second
                    checkmark, it's undoing the first one. */}
                {item.archived ? <Undo2 /> : <Check />}
              </RowAction>
            )}
          </div>
        </div>
      </div>
    </SessionMenu>
  );
}
