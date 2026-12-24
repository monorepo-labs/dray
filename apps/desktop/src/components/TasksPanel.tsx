import { SignalSlashIcon } from "@heroicons/react/16/solid";
import { Check, ChevronDown, Ellipsis } from "lucide-react";
import { useId, useState, useSyncExternalStore } from "react";

import BotAvatar, { faceOf } from "@/components/BotAvatar";
import LineageRails from "@/components/LineageRails";
import MachineMark from "@/components/MachineMark";
import Orb from "@/components/Orb";
import { MERGE_FILL, METHOD_DETAIL, METHOD_LABEL, TONE_TEXT } from "@/components/PrPanel";
import PrStateIcon, { ChecksRunningIcon } from "@/components/PrStateIcon";
import { RowAction, RowMenu } from "@/components/Sidebar";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useFixAsks } from "@/hooks/useFixAsks";
import { useHoverPrefetch } from "@/hooks/useHoverPrefetch";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { seededAvatar } from "@/lib/botAvatar";
import { burstConfetti } from "@/lib/confetti";
import type { CrewRow } from "@/lib/crew";
import { openLink } from "@/lib/openLink";
import { isModClick } from "@/lib/platform";
import { defaultMergeMethod, prStatus, readyToMerge, type PrStatusKey } from "@/lib/pr";
import { serverName, useServers } from "@/lib/servers";
import { LOCAL, serverOfPath } from "@/lib/transport";
import { fixLine, type FixAsk } from "@/lib/stalled";
import { cn } from "@/lib/utils";
import type { MergeMethod, PrMark } from "@/types/events";

type Flags = { archived?: boolean; pinned?: boolean; aside?: boolean };

type TaskState = "asking" | "ready" | "soon" | "idle" | "busy";

/// What the reader acts on first: a question, then a PR to merge, then one
/// about to be, then idle tasks, with working ones last since they need
/// nothing yet. Not the sidebar's order, which leads with working. Set aside
/// sinks under all of them.
const TASK_STATES: TaskState[] = ["asking", "ready", "soon", "idle", "busy"];

/// Each group's heading. Almost ready is checks running or a PR waiting on
/// review: things that likely pass on their own. Set aside takes none, its
/// faded rows already say it.
const GROUP_LABEL: Record<TaskState | "aside", string | null> = {
  asking: "Needs you",
  ready: "Ready to merge",
  soon: "Almost ready",
  idle: "Idle",
  busy: "Working",
  aside: null,
};

/// Where Merge shows: GitHub says it can land.
const canMerge = (pr: PrMark | undefined): boolean =>
  pr?.state === "OPEN" && !pr.isDraft && readyToMerge(pr) === true;

/// Waiting on something outside the task that will likely pass on its own.
/// Failing checks, conflicts and changes requested are the task's to mend, so
/// they file with idle.
const SOON = new Set<PrStatusKey>(["checksRunning", "needsReview", "unknown"]);

/// The PR state wins over working, since Merge is what the reader came for.
function rowState(row: CrewRow, pr: PrMark | undefined): TaskState {
  if (row.asking) return "asking";
  if (canMerge(pr)) return "ready";
  if (pr?.state === "OPEN" && !pr.isDraft && SOON.has(prStatus(pr).key)) return "soon";
  return row.busy || row.background ? "busy" : "idle";
}

export type TaskCounts = {
  working: number;
  ready: number;
  /// Waiting on CI, the Tasks tab's "soon" with its spinner. Apart from idle
  /// since it moves on its own.
  checks: number;
  /// Every other task: needs you, waiting on review, idle.
  other: number;
};

/// What the bot composer's status counts, off `rowState` so it files a task
/// where the Tasks tab does. Set-aside tasks count nowhere, as the tab's own
/// count leaves them out. A task whose only activity is a background task is
/// idle here: the status counts tasks, not what runs under them.
export function taskCounts(rows: CrewRow[], prOf: (row: CrewRow) => PrMark | undefined): TaskCounts {
  const counts: TaskCounts = { working: 0, ready: 0, checks: 0, other: 0 };
  for (const row of rows) {
    if (row.item.aside) continue;
    const pr = prOf(row);
    const state = rowState(row, pr);
    if (state === "ready") counts.ready++;
    else if (state === "soon" && pr && prStatus(pr).key === "checksRunning") counts.checks++;
    else if (state === "busy" && row.busy) counts.working++;
    else counts.other++;
  }
  return counts;
}

/// The rows a Tasks tab files, and each listed task's subtasks, which sit under
/// it rather than in a group of their own. A subtask whose parent is not listed
/// files as a task.
export function nestRows(rows: CrewRow[]): { top: CrewRow[]; kids: Map<string, CrewRow[]> } {
  const listed = new Set(rows.map((r) => r.item.sessionId));
  const top: CrewRow[] = [];
  const kids = new Map<string, CrewRow[]>();
  for (const row of rows) {
    const parent = row.nested && row.parent && listed.has(row.parent) ? row.parent : null;
    if (!parent) top.push(row);
    else kids.set(parent, [...(kids.get(parent) ?? []), row]);
  }
  return { top, kids };
}

export type TaskGroup = { state: TaskState | "aside"; rows: CrewRow[] };

/// The Pinned rows, then one group per state that has rows, set aside last.
/// Unlike the sidebar, a short list and lone rows still split: the group's
/// label is the heading a lone row between breaks would otherwise read as.
export function taskRuns(
  rows: CrewRow[],
  prOf: (row: CrewRow) => PrMark | undefined,
): { pinned: CrewRow[]; groups: TaskGroup[] } {
  const rank = new Map(rows.map((r) => [r, TASK_STATES.indexOf(rowState(r, prOf(r)))]));
  const sorted = [...rows].sort((a, b) => rank.get(a)! - rank.get(b)!);
  // Pinned under its own heading, as the sidebar draws it. Setting aside
  // unpins, so the two never meet.
  const pinned = sorted.filter((r) => r.item.pinned && !r.item.aside);
  const rest = sorted.filter((r) => !r.item.pinned && !r.item.aside);
  const groups: TaskGroup[] = [
    ...TASK_STATES.map((state, i) => ({ state, rows: rest.filter((r) => rank.get(r) === i) })),
    { state: "aside", rows: sorted.filter((r) => r.item.aside) },
  ];
  return { pinned, groups: groups.filter((g) => g.rows.length) };
}

/// A bot's Tasks tab: every session it handed work to, at any depth. They run
/// hidden from the sidebar, so this is where they are found and handled: each
/// row takes the sidebar row's menu and Settle, and lands its pull request
/// with a Merge button once GitHub says it can — an agent's own merge is
/// often refused by its permission classifier, so the reader lands them.
export default function TasksPanel({
  rows,
  prOf,
  onOpen,
  onSetFlags,
  onFork,
  onDelete,
  onDetach,
  onMerge,
  mergeBlock,
  onFixConflicts,
  now,
  children,
}: {
  rows: CrewRow[];
  /// The pull request a task's branch carries, for the mark the sidebar draws.
  prOf: (row: CrewRow) => PrMark | undefined;
  /// `alone`: a ⌘-click, which switches to the task rather than opening its tab.
  onOpen: (sessionId: string, alone: boolean) => void;
  onSetFlags: (sessionId: string, flags: Flags) => Promise<void>;
  onFork: (sessionId: string, worktree: boolean) => Promise<void>;
  onDelete: (sessionId: string) => Promise<void>;
  onDetach: (sessionId: string) => Promise<void>;
  onMerge: (row: CrewRow, pr: PrMark, method: MergeMethod) => Promise<void>;
  /// Why a ready row offers no Merge, or `null` where it does.
  mergeBlock: (row: CrewRow, pr: PrMark) => string | null;
  /// Asks the task's own agent, which holds the branch, to resolve and push.
  onFixConflicts: (row: CrewRow, pr: PrMark) => Promise<void>;
  /// The clock a fix's age is read against, ticking once a minute.
  now: number;
  /// Drawn under the list in the same scroller: the bot's own runs.
  children?: React.ReactNode;
}) {
  const fixAsks = useFixAsks();
  if (rows.length === 0) {
    return (
      <div className="flex min-h-0 flex-1 flex-col overflow-y-auto pb-(--panel-foot)">
        <p className="px-3 py-6 text-ui text-muted-foreground">
          Nothing handed off yet. Work this bot starts shows up here.
        </p>
        {children}
      </div>
    );
  }

  const { top, kids } = nestRows(rows);
  const { pinned, groups } = taskRuns(top, prOf);
  const labelled = [
    ...(pinned.length ? [{ key: "pinned", label: "Pinned", rows: pinned }] : []),
    ...groups.map((g) => ({ key: g.state, label: GROUP_LABEL[g.state], rows: g.rows })),
  ];
  // A subtask follows its parent wherever the parent files, one step in, on
  // the sidebar's rails. `guides` says, per level above, whether that line
  // carries on below.
  const draw = (row: CrewRow, depth = 0, guides: boolean[] = []): React.ReactNode[] => {
    const under = kids.get(row.item.sessionId) ?? [];
    return [
      <TaskRow
        key={row.item.sessionId}
        row={row}
        depth={depth}
        guides={guides}
        opens={under.length > 0}
        pr={prOf(row)}
        onOpen={onOpen}
        onSetFlags={onSetFlags}
        onFork={onFork}
        onDelete={onDelete}
        onDetach={onDetach}
        onMerge={onMerge}
        mergeBlock={mergeBlock}
        onFixConflicts={onFixConflicts}
        fixAsk={fixAsks[row.item.sessionId]}
        now={now}
      />,
      ...under.flatMap((kid, i) => draw(kid, depth + 1, [...guides, i < under.length - 1])),
    ];
  };
  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto pb-(--panel-foot)">
      <div className="flex shrink-0 flex-col px-1 py-2">
      {/* The sidebar's break between runs, `shrink-0` so it survives overflow.
          Rows keep their keys across groups, so a task changing state moves. */}
      {labelled.flatMap((group, i) => [
        i > 0 && <div key={`gap ${group.key}`} aria-hidden className="h-4 shrink-0" />,
        group.label && <GroupLabel key={group.key} label={group.label} count={group.rows.length} />,
        ...group.rows.flatMap((row) => draw(row)),
      ])}
      </div>
      {children}
    </div>
  );
}

/// The sidebar's project heading, as a group label. A count only where there
/// is more than one row to count.
function GroupLabel({ label, count }: { label: string; count: number }) {
  return (
    <div className="flex min-h-6 shrink-0 items-center gap-1.5 px-2 text-ui text-muted-foreground/70">
      {label}
      {count > 1 && <span className="text-muted-foreground/40 tabular-nums">{count}</span>}
    </div>
  );
}

/// Rail geometry, in px from the row's left edge: a task's subtasks hang off
/// a rail dropped from the centre of its face, which sits past the row's 8px
/// padding.
const RAIL_X = 18;
const STEP = 20;
const ELBOW = 12;

/// States a row says without words: the PR glyph carries merged, closed, draft,
/// red checks and conflicts (a red dot on it), the spinner running ones,
/// Merge the rest. `unknown` is a few seconds' recompute, not worth a flicker.
const DRAWN = new Set<PrStatusKey>([
  "merged",
  "closed",
  "draft",
  "checksFailing",
  "checksRunning",
  "conflict",
  "ready",
  "unknown",
]);

function TaskRow({
  row,
  pr,
  onOpen,
  onSetFlags,
  onFork,
  onDelete,
  onDetach,
  onMerge,
  mergeBlock,
  fixAsk,
  depth,
  guides,
  opens,
  now,
}: {
  row: CrewRow;
  /// How far under a listed task this subtask sits; 0 for a task.
  depth: number;
  /// [LineageRails]' flags: which lines above carry on below this row.
  guides: boolean[];
  /// Subtasks of its own follow it.
  opens: boolean;
  pr: PrMark | undefined;
  onOpen: (sessionId: string, alone: boolean) => void;
  onSetFlags: (sessionId: string, flags: Flags) => Promise<void>;
  onFork: (sessionId: string, worktree: boolean) => Promise<void>;
  onDelete: (sessionId: string) => Promise<void>;
  onDetach: (sessionId: string) => Promise<void>;
  onMerge: (row: CrewRow, pr: PrMark, method: MergeMethod) => Promise<void>;
  mergeBlock: (row: CrewRow, pr: PrMark) => string | null;
  onFixConflicts: (row: CrewRow, pr: PrMark) => Promise<void>;
  fixAsk: FixAsk | undefined;
  now: number;
}) {
  // Read for the re-render alone: a server renamed moves the name in the row's tooltip.
  useServers();
  const { item } = row;
  const server = serverOfPath(item.projectPath);
  const machine = server !== LOCAL ? serverName(server) : null;
  const id = item.sessionId;
  const prefetch = useHoverPrefetch(id);
  const working = row.busy && !row.asking;
  const mergeable = canMerge(pr);
  const blocked = mergeable && pr ? mergeBlock(row, pr) : null;
  // Merging here or from a merge card settles already, so the button is only
  // for a PR merged elsewhere, say the PR panel in the task's own tab. Never
  // mid-turn either way: settling kills the child.
  const settleShown = pr?.state === "MERGED" && !row.busy;
  const settle = (from?: HTMLElement) => {
    if (from) burstConfetti(from);
    void onSetFlags(id, { archived: true });
  };
  const status = pr && prStatus(pr);
  // Words only where the glyph, the spinner or a button cannot say it.
  const words = status && !DRAWN.has(status.key) ? status : null;
  const fixing = fixLine(fixAsk, pr, now);
  // A subtask waits on its parent, so it says only whether it is working, and
  // takes no room for the orb while it is not.
  const sub = depth > 0;
  const faced = !sub || working;

  return (
    <RowMenu
      harness={item.harness}
      onFork={(worktree) => void onFork(id, worktree)}
      forkDisabled={row.busy}
      onDelete={() => void onDelete(id)}
      onDetach={() => void onDetach(id)}
      detachLabel={row.nested ? "Detach from parent" : "Detach from bot"}
      onSettle={row.busy ? undefined : () => settle()}
      aside={!!item.aside}
      // Setting aside unpins, or the row would stay up top.
      onSetAside={(v) => void onSetFlags(id, v ? { aside: true, pinned: false } : { aside: false })}
      pin={{
        pinned: !!item.pinned,
        toggle: () => void onSetFlags(id, item.aside && !item.pinned ? { pinned: true, aside: false } : { pinned: !item.pinned }),
      }}
    >
      {/* A div, since a button cannot hold the buttons inside it. */}
      <div
        role="button"
        tabIndex={0}
        onClick={(e) => onOpen(id, isModClick(e))}
        onKeyDown={(e) => e.key === "Enter" && e.target === e.currentTarget && onOpen(id, isModClick(e))}
        onPointerEnter={prefetch.onPointerEnter}
        onPointerLeave={prefetch.onPointerLeave}
        onPointerDown={prefetch.onPointerDown}
        className={cn(
          "group relative flex w-full cursor-pointer flex-col rounded-md px-2 text-left text-ui text-muted-foreground outline-none hover:bg-muted/50 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring data-[state=open]:bg-muted/50",
          item.aside && "opacity-50",
        )}
        // Content starts just past the elbow onto its parent's rail.
        style={sub ? { paddingLeft: RAIL_X + (depth - 1) * STEP + ELBOW } : undefined}
      >
        <LineageRails depth={depth} guides={guides} opens={opens} railX={RAIL_X} step={STEP} elbow={ELBOW} mid={sub ? 14 : 16} clear={faced ? 12 : 8} on="sheet" />
        {/* A subtask a step shorter than its task, on the 4px grid. */}
        <span className={cn("flex items-center gap-2", sub ? "h-7" : "h-8")}>
        {faced && (
          <span className="flex size-5 shrink-0 items-center justify-center">
            {working ? (
              <Orb state="working" label="Working" />
            ) : row.background ? (
              <Orb state="background" variant="spiral" label="Background tasks running" />
            ) : (
              <BotAvatar
                seed={id}
                avatar={seededAvatar(id)}
                {...faceOf({ asking: row.asking, unread: row.unread })}
                className="block size-5"
              />
            )}
          </span>
        )}
        {/* ⋯ and Settle float over the title's tail, which fades out under
            them, rather than taking room of their own: taking it pushed the
            pull request and Merge along under the cursor on every hover. */}
        <span className="relative flex min-w-0 flex-1 items-center">
          <span
            className={cn(
              "min-w-0 flex-1 truncate",
              settleShown
                ? "row-reached:[mask-image:linear-gradient(to_left,transparent_52px,black_76px)]"
                : "row-reached:[mask-image:linear-gradient(to_left,transparent_26px,black_50px)]",
              row.asking && !sub && "text-[var(--task-asking,var(--accent-command))]",
            )}
          >
            {item.title}
          </span>
          {row.asking && !sub && <span className="sr-only">Waiting for you</span>}
          <span className="pointer-events-none absolute inset-y-0 right-0 flex items-center gap-0.5 opacity-0 row-reached:pointer-events-auto row-reached:opacity-100">
            <Button
              variant="ghost"
              size="icon-xs"
              aria-label="More"
              className="text-muted-foreground"
              onClick={(e) => {
                e.stopPropagation();
                const r = e.currentTarget.getBoundingClientRect();
                e.currentTarget.dispatchEvent(
                  new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.left, clientY: r.bottom + 4 }),
                );
              }}
            >
              <Ellipsis />
            </Button>
            {settleShown && (
              <RowAction label="Settle" active={false} onClick={(e) => settle(e.currentTarget)}>
                <Check />
              </RowAction>
            )}
          </span>
        </span>

        <MachineMark machine={machine} />

        {/* Idle, not working: the server waits on the reader to try it. */}
        {row.serving.length > 0 && (
          <span
            className="shrink-0 text-[12px] text-muted-foreground tabular-nums"
            title={`Serving on ${row.serving.map((p) => `localhost:${p}`).join(", ")}`}
          >
            :{row.serving[0]}
          </span>
        )}

        {words && <span className={cn("shrink-0 text-[12px]", TONE_TEXT[words.tone])}>{words.label}</span>}

        {/* Opens the pull request in Dray's browser; ⌘-click, the system's. */}
        {pr && status && <PrButton pr={pr} status={status} />}

        {mergeable && pr && (blocked ? (
          // Its machine is down and this one can't merge for it: the offline
          // mark in Merge's place, saying why.
          <span className="flex shrink-0 px-1" title={blocked}>
            <SignalSlashIcon className="size-3.5 text-muted-foreground" aria-label={blocked} />
          </span>
        ) : (
          <MergeControl onMerge={(method) => onMerge(row, pr, method)} pr={pr} />
        ))}
        {/* Off while the bot fixes conflicts itself, on its nudge. */}
        {/* {status?.key === "conflict" && pr && <FixConflicts onFix={() => onFixConflicts(row, pr)} />} */}
        </span>
        {/* Under the title, past the face's 20px and the 8px gap where there is one. */}
        {fixing && <span className={cn("-mt-1 truncate pb-1.5 text-ui text-foreground/50", faced && "pl-7")}>{fixing}</span>}
      </div>
    </RowMenu>
  );
}

/// The row's PR mark. Conflicts draw as a red dot on the glyph, in the red the
/// word took, with the word in the tooltip: the word cost the row its width.
function PrButton({ pr, status }: { pr: PrMark; status: ReturnType<typeof prStatus> }) {
  const conflict = status.key === "conflict";
  const button = (
    <button
      type="button"
      className="flex shrink-0 cursor-pointer items-center gap-1 rounded px-0.5 text-[12px] text-muted-foreground tabular-nums hover:text-foreground"
      title={conflict ? undefined : `Pull request #${pr.number} · ${status.label.toLowerCase()}`}
      aria-label={conflict ? `Pull request #${pr.number}, conflicts` : undefined}
      onClick={(e) => {
        e.stopPropagation();
        if (pr.url) openLink(pr.url, e);
      }}
    >
      <span className="relative flex">
        {status.key === "checksRunning" ? <ChecksRunningIcon /> : <PrStateIcon pr={pr} strokeWidth={1.5} />}
        {conflict && (
          <span
            aria-hidden
            className="absolute -top-0.5 right-0 size-1.5 rounded-full bg-destructive ring-1 ring-sidebar"
          />
        )}
      </span>
      <span>#{pr.number}</span>
    </button>
  );
  if (!conflict) return button;
  return (
    <Tooltip>
      <TooltipTrigger asChild>{button}</TooltipTrigger>
      <TooltipContent side="bottom">Conflicts</TooltipContent>
    </Tooltip>
  );
}

type MergeRun = { merging: boolean; error: string | null };
const IDLE: MergeRun = { merging: false, error: null };
/// Merges in flight and their failures, outside the component: a merge card
/// can remount mid-merge when a queued prompt regroups its turn, and a merge
/// already sent must not offer its button again or lose its error.
const runs = new Map<string, MergeRun>();
const listeners = new Set<() => void>();
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};
function setRun(key: string, run: MergeRun) {
  if (run === IDLE) runs.delete(key);
  else runs.set(key, run);
  listeners.forEach((l) => l());
}

/// The PR panel's merge, cut to a row: a split button naming the method, and
/// a confirm step, since a merge is the one thing here that cannot be undone.
/// `keep` names the merge across remounts; `named` spells the method out on
/// the button, as the PR panel's does, where there is room for it. `pr` sets
/// the first pick: a GitLab MR's own squash setting ([defaultMergeMethod]).
export function MergeControl({
  onMerge,
  pr,
  keep,
  named = false,
}: {
  onMerge: (method: MergeMethod) => Promise<void>;
  pr?: Pick<PrMark, "squashOnMerge"> | null;
  keep?: string;
  named?: boolean;
}) {
  const own = useId();
  const key = keep ?? own;
  const [method, setMethod] = useState<MergeMethod>(() => defaultMergeMethod(pr));
  const [confirming, setConfirming] = useState(false);
  const { merging, error } = useSyncExternalStore(subscribe, () => runs.get(key) ?? IDLE);

  const merge = async () => {
    setConfirming(false);
    setRun(key, { merging: true, error: null });
    try {
      await onMerge(method);
      setRun(key, IDLE);
    } catch (e) {
      setRun(key, { merging: false, error: String(e) });
    }
  };

  // Clicks stop here, so working the control never opens the task.
  return (
    <span className="flex shrink-0 items-center gap-1" onClick={(e) => e.stopPropagation()}>
      {error && (
        <span className="text-[12px] text-destructive" title={error}>
          Failed
        </span>
      )}
      {confirming ? (
        <>
          <Button variant="ghost" size="xs" onClick={() => setConfirming(false)}>
            Cancel
          </Button>
          <Button size="xs" className={cn(MERGE_FILL, "shadow-(--shadow-button)")} onClick={() => void merge()}>
            {named ? `Confirm ${METHOD_LABEL[method].toLowerCase()}` : "Confirm"}
          </Button>
        </>
      ) : (
        <span className="flex items-center rounded-[min(var(--radius-md),10px)] shadow-(--shadow-button)">
          <Button
            size="xs"
            className={cn(MERGE_FILL, "rounded-r-none disabled:opacity-100")}
            disabled={merging}
            title={named ? undefined : METHOD_LABEL[method]}
            onClick={() => setConfirming(true)}
          >
            {merging ? "Merging…" : named ? METHOD_LABEL[method] : "Merge"}
          </Button>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button
                size="xs"
                className={cn(MERGE_FILL, "rounded-l-none px-1 shadow-(--accent-merge-seam) disabled:opacity-100")}
                disabled={merging}
                aria-label="Merge method"
              >
                <ChevronDown />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-80">
              {(["squash", "merge", "rebase"] as const).map((value) => (
                <DropdownMenuItem key={value} onSelect={() => setMethod(value)} className="flex-col items-start gap-0">
                  <span className="flex w-full items-center">
                    {METHOD_LABEL[value]}
                    {method === value && <Check className="ml-auto size-3.5" />}
                  </span>
                  <span className="text-ui text-muted-foreground">{METHOD_DETAIL[value]}</span>
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>
        </span>
      )}
    </span>
  );
}

/// Merge's stand-in while the PR conflicts with its base: hands the fix to the
/// task's own agent, which holds the branch.
export function FixConflicts({ onFix }: { onFix: () => Promise<void> }) {
  const [state, setState] = useState<"idle" | "sending" | "sent">("idle");
  const [error, setError] = useState<string | null>(null);
  const fix = async () => {
    setState("sending");
    setError(null);
    try {
      await onFix();
      setState("sent");
    } catch (e) {
      setState("idle");
      setError(String(e));
    }
  };
  // Clicks stop here, so working the button never opens the task.
  return (
    <span className="flex shrink-0 items-center gap-1.5" onClick={(e) => e.stopPropagation()}>
      {error && (
        <span className="text-[12px] text-destructive" title={error}>
          Failed
        </span>
      )}
      <Button variant="outline" size="xs" disabled={state !== "idle"} onClick={() => void fix()}>
        {state === "sent" ? "Asked the task" : state === "sending" ? "Sending…" : "Fix conflicts"}
      </Button>
    </span>
  );
}
