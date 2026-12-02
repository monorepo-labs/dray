import { createContext, useContext, useEffect, useState } from "react";

import BotAvatar from "@/components/BotAvatar";
import Orb from "@/components/Orb";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { ChecksRunningIcon } from "@/components/PrPanel";
import PrStateIcon from "@/components/PrStateIcon";
import { MergeControl } from "@/components/TasksPanel";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useChatSession } from "@/hooks/useChatSession";
import { useHoverPrefetch } from "@/hooks/useHoverPrefetch";
import { autoMergeHintHidden, hideAutoMergeHint } from "@/lib/autoMergeHint";
import { seededAvatar } from "@/lib/botAvatar";
import { botAt, setAutoMerge, useBots } from "@/lib/bots";
import { cardRepo, FULL_FOR, runningLabel, type MergeCardPayload } from "@/lib/mergeCard";
import { openLink } from "@/lib/openLink";
import { noteSession, serverOfSession } from "@/lib/transport";
import { isModClick } from "@/lib/platform";
import { mergeVerdict, readyToMerge } from "@/lib/pr";
import { cn } from "@/lib/utils";
import type { AgentEvent, BackgroundTask, Bot, MergeMethod, PrMark } from "@/types/events";

/// What a card needs from the app: the sidebar's PR marks for live status,
/// the task's current title, and the Tasks tab's merge.
export type MergeCardHost = {
  /// `undefined` until the repo is read, `null` where it holds no such PR.
  prNumbered: (repo: string, number: number) => PrMark | null | undefined;
  /// A card's PR missing from a read: once per card, re-read, since the read
  /// may predate the PR rather than the PR having left the window.
  missing: (repo: string, number: number) => void;
  titleOf: (taskId: string) => string | undefined;
  /// Work the task's agent left running past its turn: shells, subagents, monitors.
  tasksOf: (taskId: string) => readonly BackgroundTask[];
  /// Why the card offers no Merge though GitHub would take it, or `null`.
  /// `projectPath` is the qualified key the card merges through.
  mergeBlock: (card: MergeCardPayload) => string | null;
  /// `settle`: a bot's chat, where landed work is the bot's to tidy, so the
  /// task is settled and its worktree deleted after the merge.
  merge: (card: MergeCardPayload, method: MergeMethod, settle: boolean) => Promise<void>;
  open: (taskId: string, alone: boolean) => void;
  /// Asks the task's agent to resolve the PR's conflicts and push.
  fixConflicts: (card: MergeCardPayload) => Promise<void>;
};

export const MergeCardHostContext = createContext<MergeCardHost | null>(null);

/// What the chat a card sits in says about it: how many of the reader's
/// messages followed each card, and whether this is a bot's chat.
export const MergeCardChatContext = createContext<{ after: Map<string, number>; bot: boolean }>({
  after: new Map(),
  bot: false,
});

/// Empty where something else already says it, as on the Tasks tab's rows:
/// the PR glyph for a draft and for failing checks, the Merge button for
/// ready, Fix conflicts for a conflict.
const VERDICT_WORDS: Record<ReturnType<typeof mergeVerdict>, string> = {
  merged: "Merged",
  closed: "Closed without merging",
  conflict: "",
  unknown: "Checking mergeability…",
  draft: "",
  behind: "Behind base",
  blocked: "Blocked",
  unstable: "",
  ready: "",
};

/// The PR panel's colours for the same verdicts: yellow while something is
/// still in the way or not passing, red for a conflict, green when it can land.
const VERDICT_TONE: Record<ReturnType<typeof mergeVerdict>, string> = {
  merged: "text-muted-foreground",
  closed: "text-muted-foreground",
  draft: "text-muted-foreground",
  conflict: "text-destructive",
  unknown: "text-accent-command",
  behind: "text-accent-command",
  blocked: "text-accent-command",
  unstable: "text-accent-command",
  ready: "text-accent-add",
};

const statusTone = (pr: PrMark | undefined) => (pr ? VERDICT_TONE[mergeVerdict(pr)] : "text-muted-foreground");

/// What GitHub says about merging, where no glyph or button says it. Running
/// checks draw `ChecksRunningIcon`; failing ones turn the PR glyph red.
const statusLine = (pr: PrMark | undefined) => (pr ? VERDICT_WORDS[mergeVerdict(pr)] : "Reading status…");

/// A task's pull request, posted into the chat by `dray session merge-card`.
/// Whole while it is new and unmerged; one line once merged, or once the
/// reader has moved on by `FULL_FOR` messages. It never goes away unmerged.
export default function MergeCard({ event }: { event: AgentEvent }) {
  const host = useContext(MergeCardHostContext);
  const chat = useContext(MergeCardChatContext);
  const payload = event.payload.type === "merge_card" ? event.payload : null;
  const repo = payload ? cardRepo(payload, event.sessionId) : "";
  const found = payload ? host?.prNumbered(repo, payload.number) : undefined;
  useEffect(() => {
    if (payload && found === null) host?.missing(repo, payload.number);
  }, [host, repo, payload, found]);
  const { onPointerEnter, onPointerLeave, onPointerDown } = useHoverPrefetch(payload?.taskId);
  // The bot whose chat this is, for its Auto merge switch.
  const { cwd } = useChatSession();
  const bots = useBots();
  const owner = chat.bot && cwd ? botAt(bots, cwd) : undefined;
  const warm = { onPointerEnter, onPointerLeave, onPointerDown };
  if (!payload) return null;
  const card = { ...payload, projectPath: repo };
  // Without `machine`, the task lives where the chat does, even where no list
  // has told us yet.
  if (!card.machine) noteSession(card.taskId, serverOfSession(event.sessionId));

  const pr = found ?? undefined;
  const merged = pr?.state === "MERGED";
  const title = host?.titleOf(card.taskId) ?? card.title;
  const ready = pr?.state === "OPEN" && !pr.isDraft && readyToMerge(pr) === true;
  const blocked = ready ? (host?.mergeBlock(card) ?? null) : null;
  const mergeable = ready && !blocked;
  const conflicted = pr?.state === "OPEN" && mergeVerdict(pr) === "conflict";
  const running = pr?.state === "OPEN" && pr.checksState === "RUNNING";
  const status = blocked ? "Can't merge from here" : statusLine(pr);
  // Said, never enforced: merging over it is the reader's call.
  const tasks = merged ? [] : (host?.tasksOf(card.taskId) ?? []);
  // `null` is a PR no longer among the open or recently merged: nothing left
  // to land, so it draws one line without claiming which way it went.
  const compact = merged || found === null || (chat.after.get(event.id) ?? 0) >= FULL_FOR;
  const merge = host && ((method: MergeMethod) => host.merge(card, method, chat.bot));
  const open = (e: React.MouseEvent) => host?.open(card.taskId, isModClick(e));
  const face = <BotAvatar seed={card.taskId} avatar={seededAvatar(card.taskId)} className="block size-full scale-[1.18]" />;

  if (compact) {
    return (
      <div className="flex max-w-full items-center gap-1.5 self-start text-ui text-muted-foreground">
        <PrStateIcon pr={pr ?? { state: "OPEN", isDraft: false }} strokeWidth={1.5} />
        <button
          type="button"
          className="shrink-0 cursor-pointer tabular-nums hover:text-foreground"
          onClick={(e) => openLink(card.url, e)}
        >
          {merged ? `Merged #${card.number}` : `#${card.number}`}
        </button>
        <span aria-hidden>·</span>
        <button
          type="button"
          onClick={open}
          {...warm}
          className="flex min-w-0 cursor-pointer items-center gap-1.5 hover:text-foreground"
        >
          <span className="size-4 shrink-0">{face}</span>
          <span className="truncate">{title}</span>
        </button>
        <RunningWork tasks={tasks} />
        {mergeable && merge && <MergeControl onMerge={merge} keep={event.id} />}
        {conflicted && host && <FixConflicts onFix={() => host.fixConflicts(card)} />}
      </div>
    );
  }

  return (
    <>
      {/* Light lifts the card with `--shadow-card` alone; dark has no drop to cast
          (`--shadow-card` is `none` there), so a faint half-pixel edge draws it. */}
      <div className="merge-card w-full max-w-lg self-start rounded-xl bg-card p-3.5 shadow-[var(--shadow-raised-card,var(--shadow-card))] dark:border-[0.5px] dark:border-border/50">
        <div className="flex items-center gap-2.5">
          <button type="button" onClick={open} className="size-7 shrink-0 cursor-pointer" aria-label={`Open ${title}`}>
            {face}
          </button>
          <div className="min-w-0 flex-1">
            <button
              type="button"
              onClick={open}
              {...warm}
              className="block max-w-full cursor-pointer truncate text-left text-chat font-medium hover:underline"
            >
              {title}
            </button>
            <p className="flex items-center gap-1.5 text-ui text-muted-foreground">
              <PrStateIcon pr={pr ?? { state: "OPEN", isDraft: false }} strokeWidth={1.5} />
              {/* Dray's browser on a click, the system's on ⌘-click. */}
              <button
                type="button"
                className="shrink-0 cursor-pointer tabular-nums underline-offset-2 hover:text-foreground hover:underline"
                onClick={(e) => openLink(card.url, e)}
              >
                #{card.number}
              </button>
              {(running || status) && <span aria-hidden>·</span>}
              {running && <ChecksRunningIcon />}
              {status && (
                <span
                  // The running work is what gives way when the line runs out.
                  className={cn(tasks.length ? "shrink-0" : "truncate", blocked ? "text-muted-foreground" : statusTone(pr))}
                  title={blocked ?? undefined}
                >
                  {status}
                </span>
              )}
              {tasks.length > 0 && <span aria-hidden>·</span>}
              <RunningWork tasks={tasks} />
            </p>
          </div>
          {mergeable && merge && <MergeControl onMerge={merge} keep={event.id} named />}
          {conflicted && host && <FixConflicts onFix={() => host.fixConflicts(card)} />}
        </div>
      </div>
      {pr?.state === "OPEN" && owner && <AutoMergeHint bot={owner} />}
    </>
  );
}

/// Under a merge card, outside it: the bot's Auto merge switch and what it is
/// for, until the reader turns it on once or picks Don't show again. Read at
/// mount, so the card it was turned on under keeps it and later cards do not.
/// Absent where the bot's agent takes no such permission (`autoMerge` undefined).
function AutoMergeHint({ bot }: { bot: Bot }) {
  const [hidden, setHidden] = useState(autoMergeHintHidden);
  // Turned on here, so this strip stays to show it took.
  const [here, setHere] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const on = bot.autoMerge === true;
  useEffect(() => {
    if (on) hideAutoMergeHint();
  }, [on]);
  if (bot.autoMerge === undefined || hidden || (on && !here)) return null;
  const id = `auto-merge-hint-${bot.id}`;
  const toggle = (next: boolean) => {
    setError(null);
    if (next) {
      hideAutoMergeHint();
      setHere(true);
    }
    setAutoMerge(bot, next).catch((e) => setError(String(e)));
  };
  return (
    <div className="-mt-2 flex w-full max-w-lg items-center gap-2 self-start px-1 text-ui text-muted-foreground">
      <Switch id={id} checked={on} onCheckedChange={toggle} />
      <label htmlFor={id} className={cn("min-w-0 flex-1 cursor-pointer truncate", error && "text-destructive")} title={error ?? undefined}>
        {error
          ? "Couldn't change Auto merge"
          : on
            ? "On. 👍 finished work and your bot takes it from there"
            : "Let your bot merge work you've approved"}
      </label>
      {!here && (
        <Button
          variant="ghost"
          size="xs"
          className="text-muted-foreground"
          onClick={() => {
            hideAutoMergeHint();
            setHidden(true);
          }}
        >
          Don't show again
        </Button>
      )}
    </div>
  );
}

/// The orb and what the task left running: one job by name, several by count.
/// Said, never enforced — Merge stays the reader's call. A count lists them on hover or focus.
function RunningWork({ tasks }: { tasks: readonly BackgroundTask[] }) {
  const label = runningLabel(tasks);
  if (!label) return null;
  const names = tasks.map((t) => t.description.trim()).filter(Boolean);
  // One job is already named on the card; only a count needs the list, and
  // focus opens it as hover does, so the names never need a mouse.
  const counted = tasks.length > 1;
  const line = (
    <span
      className="flex min-w-0 items-center gap-1.5 rounded-sm"
      tabIndex={counted ? 0 : undefined}
      data-testid="merge-card-running"
    >
      <Orb state="background" variant="spiral" size={12} label="Background work running" />
      <span className="truncate">{label}</span>
    </span>
  );
  if (!counted) return line;
  return (
    <Tooltip>
      <TooltipTrigger asChild>{line}</TooltipTrigger>
      <TooltipContent className="flex-col items-start gap-0.5">
        {names.length ? names.map((name, i) => <span key={i}>{name}</span>) : `${tasks.length} running`}
      </TooltipContent>
    </Tooltip>
  );
}

/// Merge's stand-in while the PR conflicts with its base: hands the fix to the
/// task's own agent, which holds the branch.
function FixConflicts({ onFix }: { onFix: () => Promise<void> }) {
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
  return (
    <span className="flex shrink-0 items-center gap-1.5">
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
