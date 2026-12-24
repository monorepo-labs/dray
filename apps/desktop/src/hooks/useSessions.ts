import { CANCELLED, invoke, listen, LOCAL, noteSession, qualify, serverOfPath, serverOfSession, type ServerId } from "@/lib/transport";
import { giveBackNewTaskId, takeNewTaskId } from "@/lib/newTaskBrowser";
import { inheritSpaces, keyOfPath, projectKey } from "@/lib/projectGroups";
import { botsOf, isBotPath, keepBots, keepPreviews, previewsOf, previewsSeen, refreshBots, subscribePreviews, useBots } from "@/lib/bots";
import { isNoProjectPick, isProjectless, noProjectPick } from "@/lib/scratch";
import { isAttachPick, isStandInPick } from "@/lib/attachPick";
import { attachSlug, blocksClone, repoAccess, setCloning } from "@/lib/repoAccess";
import { mergeFrom, remoteServers, savedName, serverConnected, serverName, subscribeServers } from "@/lib/servers";
import { networkOffline, offlineFailure, subscribeNetwork, unreachableFailure } from "@/lib/network";
import { worktreeClaims } from "@/lib/worktreeClaims";
import { indexRow, keptRow, loadServerCaches, saveServerCache, unreachable, withKept } from "@/lib/serverCache";
import { loginOf, seedLogin, useMergeAccess } from "@/lib/mergeAccess";
import { keptPrMark, prMarksChanged } from "@/hooks/usePrMarks";
import { asleepById, holdThroughResume, resumeBoat } from "@/lib/boat";
import { carryAgent } from "@/lib/acpAgents";
import { CLOUD_BOT, CloudError, cloudIo, githubSlug, isCloud, onCloud, placeTask, setCloudFailure, setPlacing } from "@/lib/cloud";
import { boatTarget, onBoat, sandboxIo, sandboxLabel, useBoatPicks, useSandboxAccounts, useSandboxSizes } from "@/lib/byoBoat";
import { keepCloudTranscript, keptCloudTranscript } from "@/lib/cloudTranscripts";
import { useState, useEffect, useMemo, useRef, useCallback, useReducer, useSyncExternalStore } from "react";
import { restoreAttachments } from "@/hooks/useAttachments";
import { useReadAgain } from "@/hooks/useReadAgain";
import { appendStreamingText, peekStreamingBlock, retireStreamingBlock, startStreamingBlock, type StreamingBlock } from "@/hooks/useStreamingBlock";
import { useComposerPrefs, type EffortByModel } from "@/hooks/useComposerPrefs";
import { forgetDocs } from "@/hooks/useDocs";
import { useActiveSide } from "@/hooks/useActiveSide";
import { useDockBadge } from "@/hooks/useDockBadge";
import { readLocalStorage, useLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { forgetOpenFiles } from "@/hooks/useOpenFiles";
import { forgetClosedTabs } from "@/lib/tabOrder";
import { forgetParkedTabs } from "@/lib/browser";
import { closeElsewhere } from "@/lib/terminal";
import {
  ANSWERED_BY_OPENING,
  dismissNotice,
  pushNotice,
  type NoticeKind,
} from "@/hooks/useNotices";
import { hiddenChildren, leftToParent } from "@/lib/crew";
import { repoChanged } from "@/lib/prSync";
import { dropHeld, dropStaleEarly, expectTranscript, heldFor, holdEarlyEvent, isAsk, stopExpecting, worthHolding } from "@/lib/earlyEvents";
import { answerCard, answerHeld, onHeldClose } from "@/lib/heldAnswers";
import { botServerOf, flushHeld, heldFlagFor, holdFlags, noteFlagWrite, onLanded, overlayHeld, settleAfterSend, unholdFlags, useHeldFlags } from "@/lib/heldFlags";
import { fastFor, fastNotice } from "@/lib/fastMode";
import { isWindowFocused, onFocusChange } from "@/lib/focus";
import { setShownChats, viewedElsewhere } from "@/lib/presence";
import { lockedMidTurn } from "@/lib/liveControls";
import { isUnknownCommand, serverOlderThan, ServerTooOld, SINCE } from "@/lib/serverUpdate";
import { agentLabel, defaultModelFor, fxListFor, isUnsetModel, landedFxModel, openTaskModel, rememberedModel, seededFxModel, usableEffort, usableFxModel, usableModel } from "@/lib/model";
import { islandOn } from "@/lib/island";
import { everyRow, withChanged, withoutTask } from "@/lib/activeSide";
import { keepRows, overtaken, patchRow, retitled, stillRunning, withEntry, withRow } from "@/lib/keep";
import { lineUp } from "@/lib/sendLine";
import {
  landedStart, messageOver, messageUnsure, notLanded, sendTick, sendingMessage, sendingStart, startAnswered, unsureStart, wordsOf,
} from "@/lib/lostSends";
import { giveBack, type NotSent } from "@/lib/notSent";
import { postOS } from "@/lib/notify";
import { DEVICE, localNow } from "@/lib/platform";
import { setCallReader, setOlderDropper, setOlderLoader } from "@/lib/olderPages";
import { EMPTY_TASKS } from "@/lib/transcript";
import { stanceFor, taskStance } from "@/lib/permission";
import { setPrewarmPicks, takeWarmBoat } from "@/lib/prewarm";
import { carryImages, isProvisional, takeOver, nextMainSeq, provisionalId } from "@/lib/provisional";
import { questionDrafts } from "@/lib/questionDrafts";
import { appendLive, caughtUp, missedEvents, turnOver, type LiveState } from "@/lib/resync";
import { forgetTranscript, keepTranscript, takeTranscript } from "@/lib/keptTranscripts";
import { playNotification } from "@/lib/sound";
import { activeSpace, allowedInSpace, moveSpace, orderProjects, PROJECT_ORDER_KEY, SPACE_KEY, SPACE_LIST_KEY } from "@/lib/space";
import { FIRST_MOUNT } from "@/lib/turnWindow";
import { queueRows } from "@/lib/queueRows";
import { forget, stopWaiting, upload, waitFor } from "@/lib/uploads";
import type { Draft } from "./useDrafts";
import { AgentEvent, ApprovalPolicy, Attachment, BackgroundTask, Bot, BranchList, Effort, Harness, ImageRef, IssueRef, IssuesChangedEvent, Model, ModelId, Project, QueueChangedEvent, QueuedMessage, ReplyRef, SendOutcome, SessionIndexItem, SessionPage, SessionDeletedEvent, SessionSnapshot, SessionStatus, SessionServingEvent, SessionStatusEvent, SessionTitleEvent } from "../types/events";

const DEFAULT_EFFORT: Effort = "high";

/// fx's model list per provider, kept in local storage so a switch to a
/// provider visited before shows its shortlist instantly — the same way a
/// starred list is a fact the reader carries. Gateway's 247 come back from a
/// ~2s probe, so without this every switch to it blanks the shortlist while it
/// reloads; with it the cached rows are on screen at once and the probe just
/// refreshes them.
const FX_MODELS_KEY = "ade.fxModels";

function readFxModelCache(): Record<string, Model[]> {
  return readLocalStorage<Record<string, Model[]>>(FX_MODELS_KEY, {});
}

/// Stores fx's freshly-read list under its own provider (read off the rows, all
/// of which share it), leaving every other provider's cache untouched.
function cacheFxModels(list: Model[]): void {
  const provider = list[0]?.provider;
  if (!provider) return;
  writeLocalStorage(FX_MODELS_KEY, { ...readFxModelCache(), [provider]: list });
}

/// The reader's last-picked fx model per provider, so switching providers
/// restores the model that provider was left on rather than dropping to "let fx
/// decide". A provider never picked in has no entry — the honest "nothing to
/// restore" — and falls to the unset sentinel.
const FX_PICK_KEY = "ade.fxModelPick";

function readFxPicks(): Record<string, ModelId> {
  return readLocalStorage<Record<string, ModelId>>(FX_PICK_KEY, {});
}

function recordFxPick(provider: string | undefined, id: ModelId): void {
  if (!provider || isUnsetModel(id)) return;
  writeLocalStorage(FX_PICK_KEY, { ...readFxPicks(), [provider]: id });
}

/// [`usableFxModel`] with the reader's stored picks read for it.
const repairFxModel = (list: Model[], picked: ModelId): ModelId =>
  usableFxModel(list, picked, readFxPicks());

/// Images for a prompt the backend has not archived yet, through `url` and never
/// `path`: the copy the asset protocol's scope allows is written at flush, so
/// the picked path would resolve to nothing.
export function imagesOf(attachments: Attachment[]): ImageRef[] {
  return attachments.flatMap((attachment) =>
    attachment.isImage && attachment.preview
      ? [{ path: null, url: attachment.preview, mimeType: attachment.mimeType }]
      : [],
  );
}

/// A held prompt and what it was sent with.
///
/// The attachments ride the queue entry rather than a store beside it, because
/// they have exactly its lifetime: one state write both queues the prompt and
/// gives the row something to draw, and one removal releases both. Held apart —
/// an imperative map pruned from an effect over this state — a prune still
/// pending from an earlier queue could flush *after* the attachments were
/// stashed and delete them before the row that wanted them ever mounted.
///
/// Resolved, not paths, and that is the point: `QueuedMessage.attachmentPaths`
/// is deliberately unresolved so a cancel hands back what the user typed, so
/// the row would otherwise have to describe them a second time.
export type QueuedPrompt = {
  message: QueuedMessage;
  attachments: Attachment[];
};

/// A stretch where the agent is busy and the transcript has nothing to show —
/// a request in flight, or a thinking block, which Claude Code streams as an
/// *empty* string with only a token estimate and so renders nothing at all from
/// open to commit.
///
/// The two are not told apart. The indicator's word is picked at random and
/// "Thinking" is one of the options, so knowing which kind of wait this is would
/// change nothing on screen.
export type Working = {
  /// Live estimate off `usage_update.reasoningTokens`, which ticks a few times a
  /// second while a thinking block is open. Zero on every other wait, and until
  /// the first update lands.
  tokens: number;
};

/// A retry the harness is in the middle of. `attempt` of `maxRetries` is the
/// whole of what is always known; the cause is named on well under half of
/// these, so both remaining fields are ordinarily absent.
export type ApiRetryState = {
  attempt: number;
  maxRetries: number;
  status: number | null;
  reason: string | null;
  /// The harness's own status line, drawn in place of the count. fx alone
  /// sends one, with its countdown to the next try.
  message: string | null;
};

/// Module-level rather than a ref because it guards a write to disk, not a
/// render: nothing draws from it, and the one thing it has to survive is the
/// composer remounting under a session switch while git is still working.
const worktreeRemovals = worktreeClaims<SessionIndexItem>();

/// Where a harness's model list is filed: bare for this Mac, as it always was.
const modelsKey = (server: ServerId, harness: Harness): string =>
  server === LOCAL ? harness : `${server}:${harness}`;

const pathOfProject = (p: Project) => p.path;

/// Each server's last index answer, per side (`<server>:<archived>`), so a
/// server that cannot be asked still draws the side the reader picks. Seeded
/// from disk at launch and written back there (`serverCache.ts`).
const lastIndex = new Map<string, SessionIndexItem[]>();

/// Each live remote row as last kept on disk, by session: a row fresh from its
/// server carries no `prOpen` or `prRepo`, and until its PR is read this run
/// the kept ones must stand (`keptRow`'s `before`).
const keptBefore = new Map<string, SessionIndexItem>();

/// Each remote's last projects answer, kept for the same reason.
const lastProjects = new Map<ServerId, Project[]>();

/// What a remote has answered this run (`<server>:sessions`, `<server>:projects`).
/// Only those shares are written to disk: before its first answer, a server's
/// share on screen is the kept one or nothing, and writing nothing back over a
/// good cache is how a quick quit would lose it.
const answered = new Set<string>();

/// Whether `server` has sent its session list this run, so a bot's chat on it
/// can be told apart from a bot with none yet.
export const sessionsAnswered = (server: ServerId): boolean => answered.has(`${server}:sessions`);

/// Per session, how many index entries have landed. A server's replies and
/// events leave on separate queues, so a read can answer after a newer change
/// and has to be able to tell.
const indexWrites = new Map<string, number>();
const noteWrite = (sessionId: string) => indexWrites.set(sessionId, (indexWrites.get(sessionId) ?? 0) + 1);

/// The last title heard for each session, for the same reason: it arrives on
/// its own, and the rest of the row is still the read's to say.
const heardTitles = new Map<string, SessionTitleEvent>();

/// Whether a remote server has been taken off the list since a read began.
const removed = (server: ServerId): boolean =>
  server !== LOCAL && !remoteServers().some((s) => s.id === server);

/// Remote servers that can be asked something now.
const connectedRemotes = (): ServerId[] =>
  remoteServers().flatMap((s) => (s.status === "connected" ? [s.id] : []));

/// The transcript's own empty set, so a session with no tasks shares one memo
/// entry with every reader that passes none.
const NO_TASKS = EMPTY_TASKS;

/// A transcript read in flight. `kept` once anything but a hover asked for it,
/// after which no hover's leaving can drop it.
type TailRead = { read: Promise<boolean>; abort: AbortController; hovers: number; kept: boolean; started: number };

/// Pointer-only transcript reads let run at once. Two covers a pointer crossing
/// from one row to the next before the first read is let go.
const HOVER_READS = 2;

/// Events seen while This Mac's `live_state` read was out; see `localResyncRef`.
type LocalResync = {
  since: number;
  asks: Map<string, AgentEvent>;
  decided: Set<string>;
  queued: Set<string>;
  tasks: Set<string>;
  /// A reconnect's own frame landed first, so the reply, when it comes, is older.
  superseded?: boolean;
};

/// A resync read older than this is taken for lost, its events for news.
const LOCAL_RESYNC_MS = 30_000;

/// Queued ids remembered per session past their row, well over any queue a
/// reader types; a send's reply trails its prompt by milliseconds.
const QUEUE_SEEN_MAX = 32;

/// What a transcript pane draws for one session. The selected session's fields
/// on the hook's return are this, spread.
export type PaneState = {
  session: SessionSnapshot | null;
  busy: boolean;
  working: Working | null;
  backgroundTaskCount: number;
  liveTaskIds: ReadonlySet<string>;
  compacting: boolean;
  apiRetry: ApiRetryState | null;
  queuedMessages: QueuedPrompt[];
};

/// The project picked most recently, which is what launch reopens. The list is
/// in the reader's own order, so that is the newest stamp, not the front.
/// RFC 3339 compares as a string.
function lastSelected(list: Project[]): Project | null {
  return list.reduce<Project | null>(
    (best, p) => (!best || p.lastSelected > best.lastSelected ? p : best),
    null,
  );
}

// Two events with nothing between them, so whichever came last says whether a
// compaction is still running. Gated on `busy` for the same reason as the task
// set: a `started` with no `completed` after it is the shape a killed session
// leaves in the log forever.
function compactingOf(session: SessionSnapshot | null, busy: boolean): boolean {
  if (!busy || !session) return false;
  for (let i = session.events.length - 1; i >= 0; i--) {
    const p = session.events[i].payload;
    if (p.type === "context_compacted") return false;
    if (p.type === "context_compaction_started") return true;
  }
  return false;
}

// The retry in flight, if the last thing that happened was one. Derived by
// walking back rather than tracked, for the reason `compactingOf` is: the event
// is persisted, so the log already answers it.
//
// The rule is "an `api_retry` is the newest thing here", which self-clears
// against every way a retry can end without naming them. The harness gives no
// closing event — a retry that works is just the request going through — so
// anything else arriving is the proof it went through. `usage_update` is
// skipped as the one payload that fires without meaning progress.
//
// Gated on `busy` like the one above: an `api_retry` at the tail of a log is
// exactly what a session killed mid-retry leaves behind forever.
function apiRetryOf(session: SessionSnapshot | null, busy: boolean): ApiRetryState | null {
  if (!busy || !session) return null;
  for (let i = session.events.length - 1; i >= 0; i--) {
    const p = session.events[i].payload;
    if (p.type === "usage_update") continue;
    if (p.type !== "api_retry") return null;
    return {
      attempt: p.attempt,
      maxRetries: p.maxRetries,
      status: p.status,
      reason: p.reason,
      message: p.message ?? null,
    };
  }
  return null;
}

/// A composer pick made on a session and not yet sent — see `unsentPicks`.
/// A `harness` differing from the session's own moves it at the next send.
type UnsentPick = Partial<Pick<SessionIndexItem, "harness" | "model" | "effort" | "permissionMode" | "fast">> & {
  efforts?: EffortByModel;
};

export function useSessions() {

    // The sticky defaults. Live state below seeds from these and writes back on
    // every user-initiated change; restoring a session writes live state only.
    const [prefs, setPrefs] = useComposerPrefs();

    const [sessions, setSessions] = useState<SessionSnapshot[]>([]);
    const [selectedSessionId, setSelectedSessionId] = useState<string | null>(null);
    const [sessionIndexItems, setSessionIndexItems] = useState<SessionIndexItem[]>([]);
    // Which side of the archived split the sidebar is showing. Not persisted:
    // archived is the exception view, so every launch starts on the active list.
    const [showArchived, setShowArchived] = useState(false);
    /// Which archived side `sessionIndexItems` was read for; `null` until the
    /// first read lands. See the fetch effect for why `showArchived` cannot serve.
    const [indexSide, setIndexSide] = useState<boolean | null>(null);

    /// Which side the rows on screen actually belong to — the one the loaded
    /// list was read for, not the one the toggle has just asked for.
    ///
    /// The two disagree for the length of a fetch, and everything that *draws*
    /// those rows or spends against them has to read this rather than
    /// `showArchived`. Drawn by the side just asked for, the settled list is
    /// regrouped into runs it has no business in: the run keys are what the
    /// render keys its `Fragment`s by, so 453 of 499 rows move to a key that
    /// did not exist a frame earlier and React unmounts and remounts every one
    /// of them — measured at ~190ms in the webview, for a list that is replaced
    /// wholesale a frame later. `repoPaths` reads it too, or `usePrMarks` is
    /// armed with the settled sessions' repos and spawns a `gh` per repo for
    /// rows about to leave the screen (7 here where the active list holds 2).
    ///
    /// The toggle's own control is the exception and reads `showArchived`
    /// instead — see the pair it is handed down as.
    const archivedShown = indexSide ?? showArchived;
    // Held from the press on: another machine's settled rows can land before the
    // list says it turned.
    const [activeRows, moveActive] = useActiveSide(sessionIndexItems, archivedShown || showArchived);
    /// Every row held, for finding one by id: the reader can be on a bot's chat,
    /// or one of its tasks, with the settled side in the sidebar.
    const knownRows = useMemo(() => everyRow(sessionIndexItems, activeRows), [sessionIndexItems, activeRows]);
    /// Changes one row wherever it is held.
    const patchIndex = (sessionId: string, change: (row: SessionIndexItem) => SessionIndexItem) => {
      setSessionIndexItems((prev) => patchRow(prev, sessionId, change));
      moveActive((rows) => patchRow(rows, sessionId, change));
    };
    // One entry per harness, never one list plus a note saying whose it is.
    //
    // A single list held the *previous* harness's answer until the next landed,
    // which drew Claude's models under pi's mark for the second pi's read
    // spawns a child for. Blanking it instead just moved the flaw: every switch
    // then emptied the menu for the frame an `invoke` takes, so the two
    // harnesses whose lists are tables started flickering too.
    //
    // Keyed, both go away. A harness already visited answers from here on the
    // same frame the toggle moves, and only a first visit to one whose list is
    // a genuine read has nothing to draw — which is the one case where a
    // waiting row is the truth rather than a stutter.
    //
    // Keyed by server too (`modelsKey`): a remote server's agents are its own
    // installs, so its list is not this Mac's.
    const [modelsByHarness, setModelsByHarness] = useState<Record<string, Model[]>>({});
    // pi's list is a read, not a table, so it can be in flight. `0` is the
    // resting value and every refresh bumps it, which is what re-arms the
    // effect below without a second copy of the read beside it.
    const [modelsGeneration, setModelsGeneration] = useState(0);
    // Every server's bots, so a change to any list reaches the cache below.
    const bots = useBots();
    const [loadingModels, setLoadingModels] = useState(false);
    // Seeded once from prefs, then free to diverge: selecting a session overwrites
    // these with what that session was started with, which must not feed back.
    const [harness, setHarnessState] = useState<Harness>(() => prefs.harness);
    const [modelId, setModelId] = useState<ModelId>(() =>
      rememberedModel(prefs.modelByHarness, prefs.harness),
    );
    const [effortByModel, setEffortByModel] = useState<EffortByModel>(() => prefs.effortByModel);
    const [permissionMode, setPermissionModeState] = useState<ApprovalPolicy>(() => prefs.permissionMode);
    // The pick as *asked for*, not as it will be honoured. Kept whole so a trip
    // through a model or agent with no faster tier comes back to it, exactly
    // the way `effortByModel` keeps a level for a model not on screen; `fastFor`
    // is what settles what actually goes out.
    const [fastState, setFastState] = useState(() => prefs.fast);
    const [projects, setProjects] = useState<Project[]>([]);
    const [projectOrder, setProjectOrder] = useLocalStorage<string[]>(PROJECT_ORDER_KEY, []);
    const orderedProjects = useMemo(() => inheritSpaces(orderProjects(projects, projectOrder)), [projects, projectOrder]);
    const [projectPath, setProjectPath] = useState<string | null>(null);
    // Derived from the selected project, not a preference — refetched on switch
    // and never persisted.
    const [branches, setBranches] = useState<BranchList | null>(null);
    const [branch, setBranch] = useState<string | null>(null);
    // The branch a switch is waiting on the user to confirm, because the tree
    // has uncommitted changes. Null when nothing is pending.
    // Held with the project it was picked in, so the answer switches that one.
    const [pendingSwitch, setPendingSwitch] = useState<{ project: string; branch: string } | null>(null);
    const [useWorktree, setUseWorktreeState] = useState(() => prefs.useWorktree);
    // The branch a new worktree starts on, null for the default branch. Held
    // with the project it was picked in, so a pick never follows the reader to
    // another project however that project became the current one.
    const [worktreePick, setWorktreePick] = useState<{ project: string | null; branch: string | null }>({
      project: null,
      branch: null,
    });
    const projectPathRef = useRef(projectPath);
    projectPathRef.current = projectPath;
    const worktreeBranch = worktreePick.project === projectPath ? worktreePick.branch : null;
    const setWorktreeBranch = (branch: string | null, project: string | null = projectPathRef.current) =>
      setWorktreePick({ project, branch });
    // The server New bot makes its bot on, while the dialog is open. It shares
    // the composer's picker, so the models offered must be that server's.
    const [botServer, setBotServer] = useState<ServerId | null>(null);
    // The server the composer talks to: the open session's, else the picked
    // project's. Models and agent availability are read from it.
    const activeServer: ServerId = selectedSessionId
      ? serverOfSession(selectedSessionId)
      : botServer === CLOUD_BOT
        ? LOCAL // The bot's machine doesn't exist yet; it runs the agents this one does.
        : (botServer ?? serverOfPath(projectPath ?? ""));
    // Per-session, not global: sessions run concurrently and all of their events
    // arrive on the same channel, so a single value would clear on another's
    // turn. The backend drives this via `session_status`, and this map is the
    // only live copy — the composer and the sidebar both read it, falling back
    // to the index item's field, which is the value as of the last list fetch.
    //
    // Mirroring each change back into the index items instead looked equivalent
    // and wasn't: a new session's status is published while its `send_msg` is
    // still in flight, so the map write has no row to land on yet, and the
    // snapshot pushed a moment later carries the `idle` it was indexed with. The
    // sidebar's dot never appeared for the session that most needed it.
    const [statusBySession, setStatusBySession] = useState<Record<string, SessionStatus>>({});
    // Sessions whose replies were unread when a turn of their own began.
    // `completed` is the unread mark and the new turn overwrites it, so the
    // mark is held here until the session is read — a bot row keeps its count
    // beside the typing dots.
    const [unreadWorking, setUnreadWorking] = useState<ReadonlySet<string>>(() => new Set());
    // sessionId → the current blank-screen wait, or absent when something is
    // actually rendering. Not derived from the event list: `model_request_started`
    // and the thinking deltas that drive it are transient and unpersisted, so
    // this is the only place the state lives.
    //
    // A ref, drawn again only for a session on screen: it moves several times a
    // step for every running agent, and as state each move rendered all of `App`
    // for a chat nobody had open.
    const workingRef = useRef<Record<string, Working | null>>({});
    const [, drawWorking] = useReducer((n: number) => n + 1, 0);
    const setWorking = useCallback((sessionId: string, next: (cur: Working | null) => Working | null) => {
      const cur = workingRef.current[sessionId] ?? null;
      const now = next(cur);
      if (now === cur || (now && cur && now.tokens === cur.tokens)) return;
      if (now) workingRef.current[sessionId] = now;
      else delete workingRef.current[sessionId];
      if (sessionId === selectionRequestRef.current || onScreen(sessionId)) drawWorking();
    }, []);
    // The background tasks each live child holds, as the CLI last published
    // them. Live state, not read off the log: a task outlives the turn that
    // spawned it, so `busy` can no longer say whether the log's last set is
    // current — and a stale non-empty set survives there across a restart. Only
    // an event this run writes here, which is what makes it honest.
    const [tasksBySession, setTasksBySession] = useState<Record<string, BackgroundTask[]>>({});
    // sessionId → the ports its background shells serve, where serving is all
    // that is left of its work (`session_serving`). Valid for the task set it
    // was said of, so a moved set drops it here as on the server.
    const [servingBySession, setServingBySession] = useState<Record<string, number[]>>({});
    // sessionId → prompts typed during a running turn, oldest first, still
    // waiting for the backend to hand them to the CLI. Mirrors the queue in
    // `Session`, which is the authority and says so on every `queue_changed`,
    // since a prompt queued from the island or the CLI reaches no send here. Nothing is persisted on either side, so both die with the
    // process and neither can come back stale.
    const [queuedBySession, setQueuedBySession] = useState<Record<string, QueuedPrompt[]>>({});

    // Read across the cancel's await, so it comes from a ref rather than the
    // closure's copy — the rule `sessionsRef` follows. Assigned during render
    // and not in an effect, which would leave it a render behind.
    const queuedRef = useRef(queuedBySession);
    queuedRef.current = queuedBySession;
    // sessionId → the newest `queue_changed` taken, so an attachment read
    // still in flight cannot land over a later change.
    const queueReadRef = useRef<Record<string, number>>({});
    // sessionId → the queued ids a `queue_changed` has named, newest last.
    // Past that the server's word on the row stands: a send's reply landing
    // after the flush or cancel that retired its prompt drew it again.
    const queueSeenRef = useRef<Record<string, string[]>>({});

    // sessionId → the request ids of the consent cards and questionnaires the
    // agent is standing still behind. Ids rather than a count, so the
    // `permission_decided` that retires one clears the right one when two are
    // open. Frontend-only and unpersisted for the same reason the requests
    // themselves are: no child survives a restart, so a request that outlived
    // one could never be answered.
    const [asksBySession, setAsksBySession] = useState<Record<string, string[]>>({});
    // Open secret cards, apart from the asks above: they are logged, outlive
    // the turn and the child, and close only on their own `secret_answered`,
    // so no turn ending or task draining may strand them.
    const [secretAsks, setSecretAsks] = useState<Record<string, string[]>>({});
    const [error, setShownError] = useState<string | null>(null);
    // A failure being offline explains is said by the offline line already.
    const setError = useCallback((next: string | null) => {
      if (!next || !offlineFailure(next)) setShownError(next);
    }, []);
    useEffect(
      () =>
        subscribeNetwork(() => {
          if (networkOffline()) setShownError((now) => (now && offlineFailure(now) ? null : now));
        }),
      [],
    );
    // A server's `live_state` says it answers again, so a failure to reach it is over.
    useEffect(() => {
      const back = listen("live_state", ({ server }) =>
        setShownError((now) => (now && unreachableFailure(now, server, serverName(server), savedName(server)) ? null : now)),
      );
      return () => void back.then((off) => off());
    }, []);
    // Bumped by every navigation, so an action started before it and rejecting
    // after it can be told from one the reader is still standing next to.
    // Clearing the slot on the way in is only half of keeping it to its
    // session: a send, an interrupt or a permission reply can reject seconds
    // after the reader has moved on, and an unguarded catch would write the
    // previous session's failure into the composer they moved to.
    const navGen = useRef(0);
    // Composer picks made on a session and not yet sent. The index learns a
    // pick only at the send, so restoring from it alone put the old model back
    // over one the reader had just chosen. Cleared once a send records it.
    //
    // `efforts` is a snapshot of the session's whole per-model map: the index
    // keeps one model/effort pair, so a level set on a model the reader then
    // switched away from would otherwise be gone on the way back.
    const unsentPicks = useRef(new Map<string, UnsentPick>());
    // `session_model_changed`s seen per session. A send's reply mirrors the
    // model it carried onto the row, which must not undo one announced while
    // it was out: omp naming the model it chose at a resume, or a `/model`.
    const modelMoves = useRef(new Map<string, number>());
    const rememberPick = (pick: UnsentPick) => {
      if (!selectedSessionId) return;
      unsentPicks.current.set(selectedSessionId, { ...unsentPicks.current.get(selectedSessionId), ...pick });
    };
    /// A catch handler for a *session-scoped* action starting now. Reports into
    /// the slot only while the reader has not navigated since — taken at the
    /// start of the action, since the rejection lands after any move.
    ///
    /// Only for actions about one session. App-wide loads and actions — the
    /// index, projects, branches, a checkout — stay on the raw setter: their
    /// failure is as true after a move as before it, and dropping one leaves a
    /// list stale or empty with nothing on screen saying why.
    const failUnlessLeft = () => {
      const gen = navGen.current;
      return (e: unknown) => {
        if (gen === navGen.current) setError(String(e));
      };
    };

// Empty is the agreed "not read yet" answer — `usableModel` leaves the pick
// standing on it and the picker draws its own waiting row — so an absent entry
// needs nothing beside it to say so.
//
// fx's slot holds the list its *global* provider last answered; what is drawn
// follows the pick, which is per session and names its provider. See
// `fxListFor` for the bug that is.
const models = useMemo(() => {
  const active = modelsByHarness[modelsKey(activeServer, harness)] ?? [];
  return harness === "fx" && activeServer === LOCAL ? fxListFor(readFxModelCache(), modelId, active) : active;
}, [modelsByHarness, harness, modelId, activeServer]);

/// What to call the model while its own server has not listed any: This Mac's
/// name for it, or a task opened offline is labelled by its id.
const modelName = modelsByHarness[modelsKey(LOCAL, harness)]?.find((m) => m.id === modelId)?.label;

// What actually gets sent for the current model: its remembered pick, else its
// own default, and null for a model that takes no effort flag at all.
const model = models.find((m) => m.id === modelId) ?? null;
// Resolved against the model's *own* ladder rather than taken as remembered.
// fx learns that ladder from a live session, so a level picked off the
// provider's guess can stop being offered mid-session — and a trigger naming
// a rung the menu beside it no longer has is the state DRA-221 is about.
const effort: Effort | null = model
  ? usableEffort(model, effortByModel[modelId] ?? null, DEFAULT_EFFORT)
  : effortByModel[modelId] ?? null;

// What the composer draws and what the send carries — the pick narrowed to what
// this agent and this model can honour. One value, so the row cannot be lit over
// a model with no faster tier and the send cannot carry one the row never showed.
const fast = fastFor(fastState, harness, models, modelId);

// What a warm agent for the New task composer's thread would start on. Into a
// worktree, which the agent makes as it starts, only the commit it forks from
// is readied, on a server that knows to start no agent for it. Not a bot's
// folder or a cloud project, which start elsewhere. A Boat project warms a
// machine of its own, with the agent on it, and never one here. Typing or
// dictating is what warms.
useSandboxAccounts();
useBoatPicks();
useSandboxSizes();
const warmBoatTarget = !selectedSessionId ? boatTarget(projects, projectPath) : null;
const warmTree = useWorktree && !worktreeBranch && !serverOlderThan(activeServer, SINCE.boatWarm);
const prewarmPicks =
  !selectedSessionId &&
  projectPath &&
  !isStandInPick(projectPath) &&
  !isBotPath(projectPath) &&
  (warmBoatTarget || ((!useWorktree || warmTree) && !onCloud(projects, projectPath)))
    ? {
        harness,
        model: modelId,
        effort,
        permissionMode: stanceFor(harness, permissionMode),
        fast,
        cwd: projectPath,
        boat: warmBoatTarget,
        worktree: !warmBoatTarget && warmTree,
      }
    : null;
useEffect(() => setPrewarmPicks(prewarmPicks), [JSON.stringify(prewarmPicks)]);

// Every composer default — model, effort, stance, fast — moves only from the
// new-task composer. A pick made inside a session is that session's, and
// changing it there must not change what the next task starts on.
const setFast = (next: boolean) => {
  setFastState(next);
  rememberPick({ fast: next });
  if (!selectedSessionId) setPrefs({ fast: next });
};

// A null effort means "just switch to this model" — it must leave the model's
// remembered pick alone, or coming back to Sonnet would lose the Extra High set
// on it earlier. Only an explicit level writes to the map.
const handleModelChange = (nextModelId: ModelId, nextEffort: Effort | null) => {
  setModelId(nextModelId);
  // Where effort cannot move mid-turn, a model picked now keeps the level that
  // is running: taking the new model's own would reach the index and the
  // picker but not the prompt queued behind this turn.
  const carried = !nextEffort && lockedMidTurn(harness, "effort", busy) ? effort : null;
  const level = nextEffort ?? carried;
  const efforts = level ? { ...effortByModel, [nextModelId]: level } : effortByModel;
  if (level) setEffortByModel(efforts);
  // A null effort still overwrites: the index's level belongs to the old model.
  rememberPick({ model: nextModelId, effort: level, efforts });
  // fx's list is per-provider, so a pick also belongs to the provider on screen
  // — remembered under it so a round trip through another provider comes back
  // to this model rather than to "let fx decide".
  if (harness === "fx") recordFxPick(models[0]?.provider, nextModelId);
  if (selectedSessionId) return;
  // Filed under the harness on screen, which is the only one that could have
  // offered this model — so coming back to that agent finds this pick rather
  // than whatever the other agent was left on.
  const byHarness = { ...prefs.modelByHarness, [harness]: nextModelId };
  setPrefs(
    nextEffort
      ? // Onto prefs, not the live map: that can hold a restored session's
        // level, which is the session's and not the reader's default.
        { modelByHarness: byHarness, effortByModel: { ...prefs.effortByModel, [nextModelId]: nextEffort } }
      : { modelByHarness: byHarness },
  );
};

// Wrapped like the rest: which agent you work in is a preference, not a
// per-session accident.
//
// The model moves with it, from that harness's own remembered pick. Leaving it
// to the fetch effect below was the bug: that only ever *repairs* a pick the
// new harness cannot run, and its fallback is whatever leads the list, so
// switching agent and back landed on Fable or Sol however deliberately the
// reader had chosen otherwise.
const setHarness = (next: Harness) => {
  setHarnessState(next);
  // The remembered pick, taken as read — **not** repaired against the cached
  // list, however tempting that is for the one frame it would tidy up.
  //
  // A cached entry is the last answer, not the current one, and pi's changes
  // with the reader's logins. Repairing here against a list missing a model pi
  // now serves again resolved it to the unset sentinel, and the fetch then
  // validated *that* — the sentinel is in no list either — so the remembered
  // pick was gone for good. The fetch below repairs against the list it just
  // read, which is the only one that can answer.
  const model = rememberedModel(prefs.modelByHarness, next);
  setModelId(model);
  // Inside a session the pick is that session's until the next send carries
  // it out, moving it to that agent. A null effort, since the index's level
  // belongs to the agent it leaves.
  if (selectedSessionId) rememberPick({ harness: next, model, effort: null });
  else setPrefs({ harness: next });
};

// Wrapped rather than exported raw: the hotkey in App.tsx goes through here too.
// A default only from the new-task composer, like the rest — see `setFast`.
const setPermissionMode = (mode: ApprovalPolicy) => {
  setPermissionModeState(mode);
  rememberPick({ permissionMode: mode });
  if (!selectedSessionId) setPrefs({ permissionMode: mode });
};

// Sticky, unlike before. Someone who works in worktrees works in worktrees; the
// old reset-to-off made them re-toggle it for every single task.
//
// Resolved against the rendered value rather than inside the state updater: React
// may run an updater twice, and writing the preference from in there would fire
// the side effect twice with it.
const setUseWorktree = (next: boolean | ((prev: boolean) => boolean)) => {
  const resolved = typeof next === "function" ? next(useWorktree) : next;
  setUseWorktreeState(resolved);
  setPrefs({ useWorktree: resolved });
};

// The attach dialog's answer: `server`'s whole list, with the project just
// attached stamped newest. Attaching a known project just selects it, so this
// doubles as "switch to one I already have" without the picker growing
// duplicates.
const handleAttachProject = (server: ServerId, list: Project[]) => {
  setProjects((prev) => mergeFrom(prev, server, list, pathOfProject));
  setProjectPath(lastSelected(list)?.path ?? null);
};

// Detaches a project. Sessions that ran in it keep their own recorded paths and
// stay in the sidebar — this is the picker's list, not the work. The composer
// moves to whatever is left, since a pick nothing lists can still be sent in.
const handleRemoveProject = async (path: string) => {
  try {
    const left = await invoke<Project[]>("remove_project", { path });
    setProjects((prev) => mergeFrom(prev, serverOfPath(path), left, pathOfProject));
    // The newest stamp, not the front: the same project a restart would open.
    if (projectPath === path) setProjectPath(lastSelected(left)?.path ?? null);
  } catch (e) {
    setError(String(e));
  }
};

// Files a project under a space, or clears it with `null`. Settings is the only
// caller: the sidebar's switcher moves the reader between spaces, never a
// project between them.
//
// A project on several machines is filed on all of them. One written after
// another, since each answer is its server's whole list and two clones on one
// server would otherwise race. A dropped machine is skipped and inherits it.
const setProjectSpace = async (path: string, space: string | null) => {
  const key = keyOfPath(projects, path);
  const targets = projects.filter(
    (p) => p.path === path || (projectKey(p) === key && serverConnected(serverOfPath(p.path))),
  );
  for (const target of targets) {
    try {
      const list = await invoke<Project[]>("set_project_space", { path: target.path, space });
      setProjects((prev) => mergeFrom(prev, serverOfPath(target.path), list, pathOfProject));
    } catch (e) {
      setError(String(e));
    }
  }
};

// Where a bot's tasks in a project start (#1861), filed on the project's own
// server, the one whose bots read it.
const setProjectRunsOn = async (path: string, runsOn: string | null) => {
  try {
    const list = await invoke<Project[]>("set_project_runs_on", { path, runsOn });
    setProjects((prev) => mergeFrom(prev, serverOfPath(path), list, pathOfProject));
  } catch (e) {
    setError(String(e));
  }
};

// Moves a project `delta` places in the order the composer and the sidebar
// filter both draw. Settings is the only caller.
//
// The order is kept on this device, since it may interleave servers. The
// project's own server still takes the move, placed after the same neighbour
// it now follows here — measured against the server's own list, which another
// client may have arranged differently.
const moveProject = async (path: string, delta: number) => {
  const after = moveSpace(orderedProjects.map(pathOfProject), path, delta);
  setProjectOrder(after);
  const server = serverOfPath(path);
  const share = (paths: string[]) => paths.filter((p) => serverOfPath(p) === server);
  const placed = share(after);
  const prev = placed[placed.indexOf(path) - 1];
  const current = share(projects.map(pathOfProject));
  const rest = current.filter((p) => p !== path);
  const step = (prev ? rest.indexOf(prev) + 1 : 0) - current.indexOf(path);
  if (!step) return;
  try {
    const list = await invoke<Project[]>("move_project", { path, delta: step });
    setProjects((prev) => mergeFrom(prev, server, list, pathOfProject));
  } catch (e) {
    setError(String(e));
  }
};

// Moves every project in one space to another, or out of any space with `null`.
// Answers `false` unless every server took it, which is what lets the caller
// keep its own record of which spaces exist in step with the tags.
//
// A space is device-local and its tags live in each server's projects file,
// so every server is retagged. One that holds the space and cannot be reached
// refuses the whole move, since it would come back carrying the old name. One
// that fails partway is named, and asking again finishes the job: a server
// already retagged holds nothing under `from` and writes nothing.
const retagSpace = async (from: string, to: string | null) => {
  const unreachable = remoteServers().find(
    (s) => s.status !== "connected" && projects.some((p) => p.space === from && serverOfPath(p.path) === s.id),
  );
  if (unreachable) {
    setError(`${unreachable.name} is disconnected and holds projects in this space. Reconnect it first.`);
    return false;
  }
  const servers = [LOCAL, ...connectedRemotes()];
  const results = await Promise.allSettled(
    servers.map((server) => invoke<Project[]>("retag_space", { from, to }, server)),
  );
  const failed: string[] = [];
  results.forEach((result, i) => {
    if (result.status === "fulfilled") {
      setProjects((prev) => mergeFrom(prev, servers[i], result.value, pathOfProject));
    } else {
      failed.push(`${serverName(servers[i])}: ${String(result.reason)}`);
    }
  });
  if (failed.length) setError(`Could not update the space on ${failed.join("; ")}`);
  return !failed.length;
};

// `null` is no project at all, which a space holding none is — and it has to be
// reachable, since a stale pick still sends: the picker draws "Attach project"
// while `send_msg` runs happily in the project the reader just walked away from.
const handleSelectProject = (path: string | null) => {
  // A scratch folder is one task's, so picking where one ran picks No project
  // on its machine. Never stamped: launch reopens the last real project.
  if (isProjectless(path)) {
    setProjectPath(noProjectPick(serverOfPath(path as string)));
    return;
  }
  setProjectPath(path);
  // A machine without the project yet: nothing there to stamp until it clones.
  if (path === null || isAttachPick(path)) return;
  // Held here too, since this stamp is what picks a project's machine next time
  // and the list is only read again on connect.
  const stamp = new Date().toISOString();
  setProjects((prev) => prev.map((p) => (p.path === path ? { ...p, lastSelected: stamp } : p)));
  // Fire and forget: losing the remembered pick costs one dropdown next launch.
  void invoke("set_last_selected_project", { path }).catch(() => {});
};

// Checks the branch out for real, so the picker is the only thing that moves the
// working tree — by send time the repo is already where the session expects it.
//
// The reader may pick another project before git answers: the switch is still
// `project`'s, and its branches are never drawn on the one picked since.
const runCheckout = async (project: string, target: string, stash: boolean) => {
  if (isStandInPick(project)) return;

  try {
    const list = await invoke<BranchList>("checkout_branch", {
      cwd: project,
      branch: target,
      stash,
    });
    if (projectPathRef.current === project) {
      setBranches(list);
      setBranch(list.current);
    }
  } catch (e) {
    // Git refuses rather than clobbering, so the tree is untouched and the
    // message names the files in the way.
    setError(String(e));
  } finally {
    setPendingSwitch((asked) => (asked?.project === project ? null : asked));
  }
};

const confirmBranchSwitch = (stash: boolean) => {
  if (pendingSwitch) void runCheckout(pendingSwitch.project, pendingSwitch.branch, stash);
};
const cancelBranchSwitch = () => setPendingSwitch(null);

// Read again each time the worktree picker opens: a task started since may have
// made a remote-only branch local, or the reader fetched.
const refreshBranches = () => {
  const asked = projectPath;
  if (!asked || isStandInPick(asked)) return;
  invoke<BranchList>("list_branches", { cwd: asked })
    .then((list) => {
      if (projectPathRef.current === asked) setBranches(list);
    })
    .catch(() => {});
};

// A clean tree switches silently; a dirty one routes through the dialog, whose
// buttons call back into `runCheckout` with the user's choice.
//
// The dirty count is re-read here rather than taken from `branches`: that was
// fetched when the project was selected, and the user has been editing files
// since. A stale zero silently skips the dialog and moves their work.
const handleSelectBranch = async (target: string) => {
  const project = projectPath;
  if (!project || target === branches?.current) return;

  let list: BranchList;
  try {
    list = await invoke<BranchList>("list_branches", { cwd: project });
  } catch (e) {
    setError(String(e));
    return;
  }

  const here = projectPathRef.current === project;
  if (here) setBranches(list);

  if (list.dirty > 0) {
    // Moved to another project since: there is nowhere left to ask.
    if (here) setPendingSwitch({ project, branch: target });
    return;
  }

  void runCheckout(project, target, false);
};

const selectedSession = selectedSessionId ? sessions.find((s) => s.sessionId === selectedSessionId) ?? null : null;
/// The row a session outside the loaded index was opened from, a settled task's
/// most often: what the screen draws while its transcript is out, or for good
/// where its machine can't be reached.
const [knownRow, setKnownRow] = useState<SessionIndexItem | null>(null);

// Dedupes against the queued array, not the render snapshot: two fast clicks
// both miss an `existing` check made before their `await`, and would otherwise
// each append the same session.
// Merged by event id against whatever is already on screen, never a plain
// replace. A snapshot's events come from the log, and the log does not carry a
// permission request — so replacing a row that has been taking live events would
// drop exactly the card the reader is being asked to answer.
//
// Exact by id, and deliberately: an event that *was* persisted carries the same
// id in the snapshot as it did on the wire, so this can be handed everything
// and still duplicate nothing. Choosing by payload type instead would be a
// second copy of which events the log carries, free to disagree with the one in
// Rust — and it is what lets the early-event drain below run as often as it
// likes.
const mergeEvents = (into: SessionSnapshot, from: AgentEvent[]): SessionSnapshot => {
  const seen = new Set(into.events.map((e) => e.id));
  // A snapshot is read back from the log after the prompt landed, so it always
  // carries the real prompt and the provisional one is retired here. Its real
  // prompt is the first one numbered at or past it, since the provisional was
  // numbered past everything already held.
  for (const p of from) {
    if (!isProvisional(p)) continue;
    const real = into.events.find((e) => e.payload.type === "user_message" && !e.subagent && e.seq >= p.seq);
    if (real) takeOver(p, real);
  }
  const missing = from.filter((e) => !seen.has(e.id) && !isProvisional(e));
  if (!missing.length) return into;

  return { ...into, events: [...into.events, ...missing].sort((a, b) => a.seq - b.seq) };
};

const provisionalPrompt = (
  id: string,
  sessionId: string,
  harness: Harness,
  text: string,
  attachments: Attachment[],
  // A new session holds no events and starts at 0.
  seq = 0,
  replyTo: ReplyRef | null = null,
): AgentEvent => ({
  id,
  sessionId,
  harness,
  seq,
  ts: new Date().toISOString(),
  turnId: null,
  subagent: null,
  payload: {
    type: "user_message",
    text,
    images: imagesOf(attachments),
    issues: [],
    baseline: null,
    queued: false,
    from: null,
    cwd: null,
    ...(replyTo ? { replyTo } : {}),
  },
});

// Taken back where the send answered with something else to draw — a prompt the
// backend queued, which has its own pending row, or a send that failed outright.
// The ordinary retirement is the real `user_message` landing in the listener.
//
// By id, so a send only ever takes back its own row: another prompt typed
// during the wait is still out and still has to be drawn.
const dropProvisional = (sessionId: string, id: string) =>
  setSessions((prev) =>
    prev.map((s) =>
      s.sessionId === sessionId && s.events.some((e) => e.id === id)
        ? { ...s, events: s.events.filter((e) => e.id !== id) }
        : s,
    ),
  );


// A tail read landing on a session that already holds older pages keeps them,
// so the merged log starts wherever the earlier of the two did — or at the top,
// where either one already reached it.
const upsertSession = (snapshot: SessionSnapshot) => {
  // Until this commits, the listener cannot see the session it is for.
  expectTranscript(snapshot.sessionId);
  evictedRef.current.delete(snapshot.sessionId);
  setSessions((prev) =>
    prev.some((s) => s.sessionId === snapshot.sessionId)
      ? prev.map((s) =>
          s.sessionId === snapshot.sessionId
            ? {
                ...mergeEvents(snapshot, s.events),
                olderBefore:
                  s.olderBefore == null || snapshot.olderBefore == null
                    ? null
                    : Math.min(s.olderBefore, snapshot.olderBefore),
              }
            : s,
        )
      : [...prev, snapshot],
  );
};

/// Anything held for a session that has now reached state, merged and dropped.
///
/// **Keyed on the commit, not on the load.** The hold used to be taken at each
/// of the five load sites, which is a frame too early: between reading it and
/// that load landing in `sessions` there is a window the listener spends unable
/// to see the session, so an event arriving in it was held — and nothing was
/// coming back for it, `ensureLoaded` returning early for a session already
/// here. A permission request is never written to the log, so that hold is the
/// only copy there will ever be: the crew row went yellow, the strip expanded,
/// and the card it expanded for was gone. Said once here instead of at every
/// site that loads a transcript.
///
/// The drop is taken *outside* the updater. React may invoke one twice —
/// StrictMode does in development — and a hold consumed from inside it leaves
/// the second invocation building a state with nothing merged into it.
/// `mergeEvents` is exact by id, so running this more often than needed costs a
/// render and changes nothing.
useEffect(() => {
  const held = new Map<string, AgentEvent[]>();
  for (const s of sessions) {
    stopExpecting(s.sessionId);
    const events = heldFor(s.sessionId);
    if (events.length) held.set(s.sessionId, events);
  }
  if (!held.size) return;
  for (const sessionId of held.keys()) dropHeld(sessionId);
  setSessions((prev) =>
    prev.map((s) => {
      const events = held.get(s.sessionId);
      return events ? mergeEvents(s, events) : s;
    }),
  );
}, [sessions]);

/// Puts a session just started on screen and in the sidebar.
const takeStarted = (snapshot: SessionSnapshot) => {
  upsertSession(snapshot);
  moveActive((rows) => withChanged(rows, snapshot));
  // A new session is never archived, so it belongs to the active list only —
  // pushed unconditionally it would show up under the archived filter too.
  // Deduped: the server announces every new session on `session_created`,
  // and that can land before this reply does. The ref, not the closure:
  // the reader can toggle the split while the send is in flight.
  if (showArchivedRef.current) return;
  setSessionIndexItems((prev) =>
    prev.some((i) => i.sessionId === snapshot.sessionId)
      ? prev.map((i) => (i.sessionId === snapshot.sessionId ? snapshot : i))
      : [...prev, snapshot],
  );
};

/// Sends the composer's words, or a button's. Answers what was not sent, for
/// the composer to have back, and null once all of it was.
const handleSendMsg = async (
  message: string,
  // Resolved, not paths, and only because a queued prompt needs them: the row
  // that draws it is handed these rather than describing its paths a second
  // time. The wire still takes paths alone.
  attachments: Attachment[] = [],
  // Where a new session's worktree starts, from a draft `dray draft new
  // --base` saved. Without one, the worktree branch picker's.
  baseRef: string | null = null,
  // The message or open question the composer's quote strip names.
  replyTo: ReplyRef | null = null,
  // A saved draft being started: the server takes back the row of a start that
  // failed, or starting it again would list the task twice.
  fromDraft = false,
  // A button's own prompt, which was never in the composer.
  pressed = false,
): Promise<NotSent | null> => {
  const madeAt = sendTick();
  let attachmentPaths = attachments.map((a) => a.path);
  const notSent = (): NotSent => ({ message, attachments, replyTo });
  /// Takes out what `from` holds already of words that came back with no
  /// answer, and answers whether any of it was there. Asked however the send
  /// goes out: another agent is handed the same conversation.
  const dropLanded = async (from: string, server: ServerId, folder: string | undefined): Promise<boolean> => {
    const sent = { text: message, files: attachmentPaths, replyTo, pressed };
    if (!messageUnsure(from, sent, madeAt)) return false;
    const rest = await notLanded(from, sent, madeAt, async (held) => {
      const args = { sessionId: from, ...readAs(server, folder) };
      const page = await invoke<SessionSnapshot | null>("get_session_by_id", { ...args, turns: 8 }, server);
      const ids = new Set(page?.events.map((e) => e.id));
      const reaches = held.every((h) => !h.size || [...h].some((id) => ids.has(id)));
      const whole =
        reaches || page?.olderBefore == null
          ? page
          : await invoke<SessionSnapshot | null>("get_session_by_id", { sessionId: from }, server);
      return { queued: (queuedRef.current[from] ?? []).map((q) => q.message), logged: whole?.events ?? [] };
    });
    if (rest === sent) return false;
    message = rest.text;
    attachments = attachments.filter((a) => rest.files.includes(a.path));
    attachmentPaths = rest.files;
    replyTo = rest.replyTo;
    refreshHeld(from);
    return true;
  };

  const selected = selectedSessionId ? sessions.find((s) => s.sessionId === selectedSessionId) : undefined;
  // A bot chat picked onto another agent moves there now: a new session in the
  // bot's folder, which the backend hands the conversation so far. Each CLI
  // resumes only its own sessions, so this one cannot carry on.
  // A task moves in place instead (#1414): the backend stops its agent and
  // hands the next one the conversation.
  // Judged against the index row, which `session_changed` keeps current,
  // before the loaded transcript's copy: a move made by `dray session model`
  // must still read as one when the reader picks the agent back.
  const recorded = knownRows.find((i) => i.sessionId === selectedSessionId)?.harness ?? selected?.harness;
  const moving = !!selected && harness !== recorded;
  const switching = moving && isBotPath(selected.cwd);
  if (moving && statusOf(selected.sessionId) === "in_progress") {
    setError(`Wait for this turn to finish before switching to ${agentLabel(harness)}.`);
    return notSent();
  }
  const cameFrom = navGen.current;
  if (switching) {
    try {
      const { sessionId: from, cwd: folder } = selected;
      if ((await dropLanded(from, serverOfPath(folder), folder)) && !message && !attachments.length) return null;
    } catch (e) {
      if (cameFrom === navGen.current) setError(String(e));
      return notSent();
    }
    unsentPicks.current.delete(selected.sessionId);
  }

  let sessionId = switching ? null : selectedSessionId;
  const isNewSession = !sessionId;
  // The unsent pick this send carries. A later edit made while it is out
  // replaces the map entry, and must survive this send landing.
  const sentPick = sessionId ? unsentPicks.current.get(sessionId) : undefined;
  const movesAtSend = sessionId ? modelMoves.current.get(sessionId) ?? 0 : 0;
  // Kept until the send lands: one that fails before reaching the server —
  // a sandbox that will not resume — leaves the reader's pick standing.
  let heldAtSend = sessionId ? heldFlagFor(sessionId) : undefined;
  // A settle held behind a merge goes before the message, never after it:
  // landing later, it would stop the turn the message starts. Not put back on
  // a failed send, since a lost reply can hide a message that arrived.
  if (sessionId && heldAtSend?.archived) {
    await unholdFlags(sessionId).catch((e) => console.error("could not drop a held settle", e));
    heldAtSend = undefined;
  }
  const sentAt = Date.now();

  // Its row when the transcript is not loaded, as on a machine that is down:
  // the picked project's path would send it to the wrong server, or past the
  // resume a stopped sandbox needs.
  const existing = sessionId ? (selected ?? knownRows.find((i) => i.sessionId === sessionId)) : undefined;
  // The backend reads the recorded cwd on resume, so this only has to be right
  // for a new session.
  let cwd = switching ? selected.cwd : isNewSession ? projectPath : existing?.cwd ?? projectPath;

  if (!cwd) {
    setError("Attach a project first.");
    return notSent();
  }
  // A new task on Cloud has no machine until it is placed, which can start
  // one and take minutes, so the prompt sits on disk meanwhile as it does
  // through a resume.
  let placed: string | null = null;
  // A new task is a move like any other: the composer is about to belong to
  // it, so an action still out from the new-task view must not report into
  // it. Bumped before placement awaits, since the caller stamps the move it
  // waits on the moment this returns its promise.
  const movedOn = cameFrom !== navGen.current;
  if (isNewSession && !movedOn) navGen.current++;
  const before = movedOn ? -1 : navGen.current;
  setCloudFailure(null);
  const remote = projects.find((p) => p.path === cwd)?.remote;
  // Keyed by repo where there is one: a clone the first try made moves the pick.
  const words = wordsOf(message, attachmentPaths);
  const repo = attachSlug(cwd) ?? githubSlug(remote) ?? cwd;
  const start = switching
    ? `${selected.sessionId}|${harness}|${words}`
    : `${serverOfPath(cwd)}|${repo.toLowerCase()}|${harness}|${words}`;
  const unsure = isNewSession ? unsureStart("task", start) : null;
  let again: string | undefined;
  if (unsure) {
    setError(null);
    try {
      const { made, again: under } = await landedStart(unsure);
      again = under;
      if (made) {
        startAnswered(made.sessionId);
        takeStarted(made);
        const status = serverStatusRef.current[made.sessionId] ?? made.status;
        setStatusBySession((prev) => withEntry(prev, made.sessionId, status));
        if (before === navGen.current) {
          selectionRequestRef.current = made.sessionId;
          setSelectedSessionId(made.sessionId);
        }
        return null;
      }
    } catch (e) {
      if (before === navGen.current) setError(e instanceof Error ? e.message : String(e));
      return notSent();
    }
  }
  const boat = isNewSession && !!remote && onBoat(projects, cwd);
  if (isNewSession && remote && (boat || onCloud(projects, cwd))) {
    const letGo = holdThroughResume(null, message);
    try {
      const target = boat ? boatTarget(projects, cwd) : null;
      const warm = target ? takeWarmBoat(target, setPlacing) : null;
      const io = boat ? sandboxIo(target?.provider ?? "boat") : cloudIo;
      const where = await (boat
        ? placeTask(remote, io, setPlacing, `${sandboxLabel(target?.provider ?? "boat")} machine`, warm)
        : placeTask(remote, io, setPlacing));
      const from = serverOfPath(cwd);
      try {
        await carryAgent(harness, from, where.server);
      } catch (e) {
        void io.drop(where.server).catch(() => {});
        throw new CloudError(`Couldn't add ${agentLabel(harness)} on its machine: ${e instanceof Error ? e.message : String(e)}`);
      }
      setProjects((prev) => mergeFrom(prev, where.server, where.cloned, pathOfProject));
      placed = cwd = where.path;
    } catch (e) {
      setCloudFailure({ sessionId: null, message: e instanceof Error ? e.message : String(e) });
      return notSent();
    } finally {
      letGo();
      setPlacing(null);
    }
  }
  // A machine without the project: it clones the repo through its own `gh`
  // first, and the task runs in the clone. The composer refuses a machine
  // that can't reach the repo, so a refusal here is only a stale answer.
  let cloned: string | null = null;
  if (isNewSession && isAttachPick(cwd)) {
    const server = serverOfPath(cwd);
    const slug = attachSlug(cwd);
    if (!slug) {
      setError("Only a GitHub project can be added to another machine.");
      return notSent();
    }
    const letGo = holdThroughResume(null, message);
    setCloning(cwd);
    try {
      const access = await repoAccess(server, slug);
      if (blocksClone(access)) throw new Error(`${serverName(server)}'s GitHub can't reach ${slug}.`);
      const list = await invoke<Project[]>("clone_github_repo", { slug }, server);
      setProjects((prev) => mergeFrom(prev, server, list, pathOfProject));
      const made = list.find((p) => githubSlug(p.remote)?.toLowerCase() === slug.toLowerCase());
      if (!made) throw new Error(`${slug} was cloned on ${serverName(server)} but is not listed there.`);
      if (projectPathRef.current === cwd) handleSelectProject(made.path);
      cloned = cwd = made.path;
    } catch (e) {
      setCloudFailure({ sessionId: null, message: e instanceof Error ? e.message : String(e) });
      return notSent();
    } finally {
      letGo();
      setCloning(null);
    }
  }
  // No project: the picked machine makes the task a scratch folder of its own.
  let scratch: string | null = null;
  if (isNewSession && isNoProjectPick(cwd)) {
    const server = serverOfPath(cwd);
    try {
      scratch = cwd = qualify(await invoke<string>("new_scratch_dir", { hint: message }, server), server);
    } catch (e) {
      setError(
        String(e).includes("unknown command") ? "Update this server to start a task with no project." : String(e),
      );
      return notSent();
    }
  }
  // A bot's folder is no project, and its chat runs in the folder itself. A
  // cloud task always gets a worktree, whatever the saved toggle says.
  const worktree = (useWorktree || placed !== null) && !isBotPath(cwd) && scratch === null;
  const stance = (isNewSession ? stanceFor : taskStance)(harness, permissionMode, serverOfPath(cwd));
  if (!sessionId) {
    // From the New task page, the id its browser already runs under, so the
    // tabs opened there are this task's. A switch of agent is no such send.
    // One sent again goes under its first id, or both could make a task.
    sessionId = again ?? (switching ? crypto.randomUUID() : takeNewTaskId());
    // Before the selection moves, so the composer reads this server's models
    // on the very frame it lands on the new session.
    noteSession(sessionId, serverOfPath(cwd));
    // A reader who moved on while it was placed keeps their place, and the
    // task starts in the sidebar.
    if (before === navGen.current) {
      // Claimed alongside the selection everywhere it moves, or a read still
      // out from an earlier click can land afterwards and roll this one away.
      selectionRequestRef.current = sessionId;
      setSelectedSessionId(sessionId);
    }
  }
  // Taken after the mint, so this send's own failure still reports.
  const fail = failUnlessLeft();

  setError(null);
  // Optimistic: the backend publishes the same transition once the prompt
  // reaches the child, but the composer must read busy the moment Enter lands.
  setStatusBySession((prev) => withEntry(prev, sessionId, "in_progress"));
  // Optimistic for the same reason, and it covers a window the CLI cannot: a
  // new session has to spawn a process before it can announce anything, so the
  // first `model_request_started` is a cold start away.
  setWorking(sessionId, () => ({ tokens: 0 }));

  // A row for the session before the backend has answered for it, and this one
  // is not a nicety like the two above. A new session reaches `sessions` only
  // when `send_msg` resolves, and pi does not resolve that call until its
  // `input` and `before_agent_start` extension handlers have run — either of
  // which can raise a *blocking* question. With no row there is no transcript,
  // so the card that would answer it is never drawn, and the prompt times out
  // thirty seconds later having asked nobody. Holding the event was not enough:
  // the merge that would have shown it runs on the reply that is doing the
  // waiting.
  //
  // Every field is one this call is already passing, so nothing here is a guess.
  // The three the backend alone resolves — the worktree name, the truncated
  // title, the recorded branch — arrive with the snapshot and replace these.
  const provisional = provisionalId();
  // A stopped sandbox is woken by this send, and it goes once that's done. A
  // cloud machine that is merely unreachable is asked back the same way: the
  // listing that would say it stopped can be 30s behind.
  const target = serverOfPath(cwd);
  const asleep = asleepById(target);
  const letGo = asleep ? holdThroughResume(isNewSession ? null : sessionId, message) : null;

  if (isNewSession) {
    const shell: SessionSnapshot = {
      events: [provisionalPrompt(provisional, sessionId, harness, message, attachments, 0, replyTo)],
      olderBefore: null,
      lite: false,
      sessionId,
      harness,
      cwd,
      projectPath: switching ? selected.projectPath : scratch ?? placed ?? cloned ?? projectPath ?? cwd,
      branch: !worktree && !placed && !scratch && !cloned ? branch : null,
      worktreeName: null,
      worktreeRemoved: false,
      inPlace: false,
      // Provisional. The backend truncates its own way and `session_title`
      // overwrites it again once generation lands, so this only has to be
      // better than an empty header for the seconds in between.
      title: message.trim().replace(/\n/g, " ").slice(0, 60),
      titleLocked: false,
      model: modelId,
      effort,
      permissionMode: stance,
      fast,
      status: "in_progress",
      forkFrom: null,
      threadId: null,
      issues: [],
      parentSessionId: null,
      created: new Date().toISOString(),
      modified: new Date().toISOString(),
      archived: false,
      pinned: false,
      hidden: false,
      aside: false,
      continueOff: false,
    };
    upsertSession(shell);
  } else {
    // The same row for a session already on screen, whose child may have to be
    // spawned and resumed before anything can mint the real one.
    setSessions((prev) =>
      prev.map((s) =>
        s.sessionId === sessionId
          ? {
              ...s,
              events: [
                ...s.events,
                provisionalPrompt(
                  provisional,
                  sessionId,
                  harness,
                  message,
                  attachments,
                  nextMainSeq(s.events),
                  replyTo,
                ),
              ],
            }
          : s,
      ),
    );
  }

  const { ahead, leave } = lineUp(sessionId);
  let hasTask = true;
  let out = false;
  // Nothing will arrive to clear the status drawn at Enter, so it is released
  // here rather than leaving the composer stuck. Unless a turn is running: that
  // one is untouched by this prompt, and clearing it would strand a live session
  // as idle. The server's word, not the rendered status: a turn another client
  // started during this send is not in the rendered one yet, and an earlier
  // failed send's optimistic write still is.
  const release = () => {
    if (serverStatusOf(sessionId) === "in_progress") return;
    setStatusBySession((prev) => withEntry(prev, sessionId, "idle"));
    setWorking(sessionId, () => null);
  };

  try {
    // An attachment is a path on this Mac, which a remote server cannot read,
    // so the send names the copy uploaded when it was pinned — its bubble
    // dimmed here until any still on its way lands.
    const server = serverOfPath(cwd);
    const remote = attachments.length > 0 && server !== LOCAL;
    if (remote) waitFor(provisional, server, attachmentPaths);
    let sentPaths = attachmentPaths;
    try {
      if (!(await ahead)) {
        // The task never started, so its words go back to the New task composer
        // behind the prompt that failed, which the caller puts there first.
        hasTask = false;
        await new Promise((resolve) => setTimeout(resolve));
        if (!pressed) giveBack(null, notSent());
        return null;
      }
      if (asleep) {
        await resumeBoat(server).catch((e) => {
          throw isCloud(server) ? new CloudError(`Couldn't resume its cloud machine: ${e}`) : e;
        });
      }
      if (remote) sentPaths = await Promise.all(attachments.map((a) => upload(server, a.path, a.size)));
    } finally {
      stopWaiting(provisional);
    }
    // A local send too: a new task can have uploaded them to a machine it was
    // on before this one.
    if (attachments.length) forget(attachmentPaths);
    const lastTurns = (turns: number) =>
      invoke<SessionSnapshot | null>("get_session_by_id", { sessionId, turns, ...readAs(server, cwd) }, server).then(
        (s) => s?.events ?? [],
      );
    const waiting = () => (queuedRef.current[sessionId] ?? []).map((q) => q.message);
    if (!isNewSession) {
      const all = attachmentPaths;
      if (await dropLanded(sessionId, server, cwd)) {
        sentPaths = sentPaths.filter((_, i) => attachmentPaths.includes(all[i]));
        if (!message && !attachments.length) {
          dropProvisional(sessionId, provisional);
          release();
          if (heldAtSend) void settleAfterSend(heldAtSend, sentAt).catch((e) => console.error("could not settle a held flag", e));
          return null;
        }
        const row = provisionalPrompt(provisional, sessionId, harness, message, attachments, 0, replyTo);
        setSessions((prev) =>
          prev.map((s) =>
            s.sessionId === sessionId
              ? { ...s, events: s.events.map((e) => (e.id === provisional ? { ...row, seq: e.seq } : e)) }
              : s,
          ),
        );
      }
    }
    // A task moving agent moves ahead of its send, once its machine is awake,
    // so a server from before #1414 refuses it rather than the old agent
    // answering under the new one's name.
    if (moving && !switching) {
      await invoke("switch_agent", { sessionId, harness, model: modelId, effort, permissionMode: stance, fast }).catch(
        (e) => {
          throw isUnknownCommand(e) ? new ServerTooOld(serverOfSession(sessionId)) : e;
        },
      );
    }
    if (isNewSession) {
      sendingStart("task", start, server, sessionId);
    } else {
      // Not loaded here, its last turn is enough to tell this send from an older one.
      const held = sessionsRef.current.find((s) => s.sessionId === sessionId)?.events ?? (await lastTurns(1));
      const sent = { text: message, files: attachmentPaths, replyTo, pressed };
      sendingMessage(sessionId, provisional, sent, madeAt, held.map((e) => e.id), waiting());
    }
    out = true;
    // Nothing awaited between here and the dispatch, so a send queued behind
    // this one cannot overtake it.
    const outcome = await invoke<SendOutcome>("send_msg", {
      sessionId,
      prompt: message,
      attachmentPaths: sentPaths,
      harness,
      model: modelId,
      effort,
      // What will actually happen, not what the picker last held. A stance can
      // reach here that this harness never offered — a spawned session takes
      // its parent's — and the index is read back, by a later build and by
      // `dray new` inheriting it, so a stance nothing enforces is worse there
      // than on screen, where the control is at least hidden.
      permissionMode: stance,
      // Already narrowed to this agent and model, for the same reason the
      // stance above is: the index is read back by a later build and by
      // `dray new` inheriting it, so a `true` nothing can honour is worse on
      // disk than on screen.
      fast,
      cwd,
      // Recorded, not acted on — the picker already checked it out. Null for a
      // worktree session, whose branch the CLI names itself, and for a placed
      // one, whose checkout the picker never read.
      branch: isNewSession && !worktree && !placed && !scratch ? branch : null,
      useWorktree: isNewSession && worktree,
      worktreeName: null,
      // Placed sessions are a server's own picks, never this picker's.
      baseRef: isNewSession && worktree ? (baseRef ?? (placed ? null : worktreeBranch)) : null,
      isNewSession,
      device: DEVICE,
      sentAt: localNow(),
      ...(replyTo ? { replyTo } : {}),
      // `handleNewBotSession` drew it, so these picks are the reader's own.
      firstPickShown: true,
      ...(isNewSession && fromDraft ? { fromDraft } : {}),
    });
    startAnswered(sessionId);
    messageOver(sessionId, provisional);
    if (heldAtSend) {
      void settleAfterSend(heldAtSend, sentAt).catch((e) => console.error("could not settle a held flag", e));
    }

    // A turn was already running, so the prompt is held rather than sent. It
    // draws as pending until the backend hands it to the CLI, which arrives as
    // an ordinary `user_message` and retires it below. The status is already
    // `in_progress` and stays that way — the turn it was queued onto is the one
    // still running.
    // Applied on every path below, queued included. A `#DRA-53` is expanded
    // and recorded whether the prompt is sent or held, so the panel's Issue tab
    // must not wait on a boundary — or on a reselect — to show what the session
    // is now about. The backend answers with the list *as written*, because
    // re-tagging replaces an entry rather than appending one.
    const applySentIssues = () => {
      patchIndex(sessionId, (i) => ({ ...i, issues: outcome.issues }));
      setSessions((prev) =>
        prev.map((s) => (s.sessionId === sessionId ? { ...s, issues: outcome.issues } : s)),
      );
    };

    // The backend bumped `modified` and the controls on an existing session's
    // index entry — before queueing too — so mirror it on every path but
    // creation. Coming back to the session restores from this.
    if (!isNewSession) {
      // The index now holds what was sent; only the per-model levels outlive
      // it, since the index keeps one.
      if (unsentPicks.current.get(sessionId) === sentPick) {
        if (sentPick?.efforts) unsentPicks.current.set(sessionId, { efforts: sentPick.efforts });
        else unsentPicks.current.delete(sessionId);
      }
      // Only onto the agent the row already names: the agent itself moves on
      // the server's word (`session_changed`, `agent_switched`), never on this
      // send's, which the server may have answered on another agent.
      const moved = (modelMoves.current.get(sessionId) ?? 0) !== movesAtSend;
      const modified = new Date().toISOString();
      patchIndex(sessionId, (i) =>
        i.harness === harness
          ? {
              ...i,
              ...(moved ? {} : { model: modelId, effort }),
              permissionMode: stance,
              fast,
              aside: false,
              modified,
            }
          : i,
      );
    }

    if (outcome.queued) {
      const queued = outcome.queued;
      // The prompt is held, and the queue draws its own pending row — so the
      // provisional would be that sentence on screen twice.
      dropProvisional(sessionId, provisional);
      const row = { message: queued, attachments };
      // By id: the server's `queue_changed` usually lands before this reply.
      // Once one has named the prompt, it keeps its place, or its absence:
      // only the attachments, already resolved here, are this reply's to give.
      const seen = queueSeenRef.current[sessionId]?.includes(queued.id);
      setQueuedBySession((prev) => ({
        ...prev,
        [sessionId]: seen
          ? (prev[sessionId] ?? []).map((q) => (q.message.id === queued.id ? row : q))
          : [...(prev[sessionId] ?? []).filter((q) => q.message.id !== queued.id), row],
      }));
      applySentIssues();
      return null;
    }

    const { snapshot } = outcome;

    // Only a new session yields a snapshot. Built by the backend, so the resolved
    // worktree name and truncated title come from disk rather than a guess here.
    if (snapshot) {
      takeStarted(snapshot);
      return null;
    }

    applySentIssues();
    return null;
  } catch (e) {
    if (out) {
      startAnswered(sessionId, e);
      messageOver(sessionId, provisional, e);
    }
    release();
    // The shell described a session the backend never made, so it goes with the
    // failure — left behind it is a transcript for a session no sidebar row
    // names and no child is behind. The selection goes too, which puts the
    // composer back where the reader typed, with `useDraft` still holding the
    // text under the new-task key.
    if (isNewSession) {
      hasTask = false;
      setSessions((prev) => prev.filter((s) => s.sessionId !== sessionId));
      dropHeld(sessionId);
      stopExpecting(sessionId);
      if (selectionRequestRef.current === sessionId) {
        setSelectedSessionId(null);
      }
      // The New task page's browser ran under this id. Back to it unless the
      // backend wrote the row before failing: the index appends, so a retry
      // under a recorded id would list the task twice.
      if (!switching) {
        const failed = sessionId;
        void invoke<SessionIndexItem | null>("session_index_item", { sessionId: failed })
          .then((item) => {
            if (item !== null) return;
            // An index read while the start was out may have listed it.
            setSessionIndexItems((prev) => withoutTask(prev, failed));
            moveActive((rows) => withoutTask(rows, failed));
            giveBackNewTaskId(failed);
          })
          .catch(() => undefined);
      }
    } else {
      // Nothing took the prompt, so the row drawn for it goes with the failure —
      // the composer still holds the text and the error says why.
      dropProvisional(sessionId, provisional);
    }
    if (e instanceof CloudError) {
      if (before === navGen.current) setCloudFailure({ sessionId, message: e.message });
    } else {
      fail(e);
    }
    return notSent();
  } finally {
    letGo?.();
    leave(hasTask);
  }
};

// Takes back the newest prompt still waiting on the backend and hands its text
// to the caller, which is the composer putting it back where it was typed.
//
// Newest-first because that is the one just typed. `null` means the flush won —
// past that the CLI owns the prompt and no channel exists to retract it, so the
// composer is left alone and the message lands as an ordinary one.
const handleCancelQueued = async (): Promise<QueuedMessage | null> => {
  const fail = failUnlessLeft();
  if (!selectedSessionId) return null;
  const sessionId = selectedSessionId;
  // Read before the await: the cancel's own `queue_changed` drops the row,
  // and its attachments with it, before this reply arrives.
  const before = queuedRef.current[sessionId] ?? [];
  try {
    const cancelled = await invoke<QueuedMessage | null>("cancel_queued", { sessionId });
    // Nothing to take back, so what is drawn is a row the backend no longer
    // holds — a prompt whose delivery failed before it could mint the event
    // that retires it, or a queue that died with its child. Cleared rather than
    // left: it is a row whose Esc provably does nothing.
    if (!cancelled) {
      // Only the rows drawn at the press: a prompt queued since is held.
      const gone = new Set(before.map((q) => q.message.id));
      setQueuedBySession((prev) => {
        const left = (prev[sessionId] ?? []).filter((q) => !gone.has(q.message.id));
        if (left.length) return { ...prev, [sessionId]: left };
        const { [sessionId]: _, ...rest } = prev;
        return rest;
      });
      return null;
    }
    // What was attached goes back with the sentence it was attached to, or a
    // cancel keeps the files silently — the tray was cleared on send and
    // nothing else holds them. Synchronous, so an Enter pressed straight after
    // Esc cannot send that sentence without them.
    const held = before.find((q) => q.message.id === cancelled.id);
    if (held) {
      // Another tray may have uploaded the same file since this was queued.
      forget(held.attachments.map((a) => a.path));
      restoreAttachments(sessionId, held.attachments);
    }

    setQueuedBySession((prev) => ({
      ...prev,
      [sessionId]: (prev[sessionId] ?? []).filter((q) => q.message.id !== cancelled.id),
    }));
    return cancelled;
  } catch (e) {
    fail(e);
    return null;
  }
};

// Signals the CLI to abort the in-flight turn; the session stays alive. Status
// is not touched here — the abort produces a result event, and the backend's
// machine reports the transition on `session_status` like any other ending.
const handleInterrupt = async () => {
  const fail = failUnlessLeft();
  if (!selectedSessionId) return;
  try {
    await invoke("interrupt_session", { sessionId: selectedSessionId });
  } catch (e) {
    fail(e);
  }
};

// Stops one background task. Nothing is written to local state: the CLI
// republishes the task set and files a `task_notification` of its own, which is
// what settles the panel row.
//
// Not covered by `handleInterrupt`, which ends the turn and leaves every
// running task alone — a task is backgrounded to outlive its turn, so killing
// one is its own ask.
const handleStopTask = async (taskId: string) => {
  const fail = failUnlessLeft();
  if (!selectedSessionId) return;
  try {
    await invoke("stop_task", { sessionId: selectedSessionId, taskId });
  } catch (e) {
    fail(e);
  }
};

// Answers a permission request the agent is blocked on. The decision comes back
// as an event like any other, so nothing is written to local state here — the
// card learns it was answered from the transcript, the same way a reload does.
//
// `optionId` is opaque on purpose: the standing rule behind it lives in the
// backend, so the frontend can neither widen a grant nor invent one.
// Both take the session that drew the card, never the selection: in a split
// view a card in one pane can be answered while another pane is selected,
// and a reply filed under the wrong session leaves the asking one blocked.
const handleRespondPermission = async (
  sessionId: string,
  requestId: string,
  optionId: string,
) => {
  const fail = failUnlessLeft();
  try {
    await answerCard("respond_permission", { sessionId, requestId, optionId }, heldCard(sessionId, requestId));
  } catch (e) {
    fail(e);
  }
};

const handleAnswerQuestions = async (
  sessionId: string,
  requestId: string,
  answers: Record<string, string>,
) => {
  const fail = failUnlessLeft();
  try {
    await answerCard("answer_questions", { sessionId, requestId, answers }, heldCard(sessionId, requestId));
  } catch (e) {
    fail(e);
  }
};

// A permission or question card, for closing here while its server is down.
const heldCard = (sessionId: string, requestId: string) => ({
  kind: "permission" as const,
  sessionId,
  requestId,
  harness: sessionsRef.current.find((s) => s.sessionId === sessionId)?.harness ?? harness,
});

// Restores the user's own defaults, not the app's. Selecting a session overwrote
// the live controls with that session's settings, so every field they can change
// has to be put back from prefs here — otherwise the last session clicked in the
// sidebar silently becomes the template for the next new one.
//
// Branch is the exception: it seeds from whatever the repo is checked out to,
// since the picker is the only thing that moves the tree and a remembered name
// would either be a lie or an unasked-for checkout.
/// The empty composer pointed at a bot's folder, for a bot with no chat yet.
/// Not `handleSelectProject`: that remembers the pick, and a bot is no project.
const handleNewBotSession = (bot: Bot) => {
  handleNewSession();
  setProjectPath(bot.path);
  newBotPick.current = bot.firstPick;
  // One made by `dray bot new` with a pick opens on it, off fast mode as the
  // server starts it.
  if (bot.firstPick) {
    const { harness, model, effort } = bot.firstPick;
    restoreSessionControls({
      sessionId: bot.id,
      harness,
      model,
      effort,
      permissionMode: prefs.permissionMode,
      fast: false,
    });
  }
};

const handleNewSession = () => {
  selectionRequestRef.current = null;
  newBotPick.current = undefined;
  setSelectedSessionId(null);
  // A bot opened before its first chat aimed the composer at its folder, and a
  // new task left there would be that bot's chat again. Judged as "not a
  // project" rather than "a bot's", since a bot just deleted is no longer in
  // the list that says so. `handleNewBotSession` aims it back after this.
  setProjectPath((path) =>
    path && !isStandInPick(path) && !projects.some((p) => p.path === path)
      ? (lastSelected(projects)?.path ?? null)
      : path,
  );
  // The slot is one value for the whole app, so a failure left in it follows
  // the reader out of the session it happened in. It reports the reader's own
  // last action failing, and leaving a session is leaving that action behind —
  // the bump is what keeps one still in flight from arriving after this.
  navGen.current++;
  setError(null);
  setHarnessState(prefs.harness);
  // Repaired against the list on screen, not taken as read. The effect below
  // only fires when the harness *changes*, so a stored model left over from the
  // other harness would come back here untouched every time — and the harness
  // is stored too, so the two can disagree from the moment one is picked
  // without the other.
  //
  // But only against the preferred harness's *own* list. Repairing a pi pick
  // against Claude's models threw it away for Claude's first model, which the
  // pi fetch then threw away again for pi's first. Keyed by harness, that
  // cannot happen — and an absent entry reads as "not read yet", which leaves
  // the pick standing for the fetch to repair a beat later.
  //
  // `prefs.harness` and not the one on screen: this restores a session, which
  // carries its own agent.
  //
  // fx repairs per provider, like every other fx site. `usableModel` here fell
  // to the unset sentinel whenever the remembered pick was not in the list on
  // screen — and that is the ordinary state after a provider switch, since the
  // reload repairs the on-screen pick through the raw setter and prefs keep
  // naming the model of the provider left. Coming back from another fx session
  // then drew "Select Model" with nothing to repair it: the harness had not
  // changed, so no fetch followed.
  const ownList = modelsByHarness[modelsKey(serverOfPath(projectPath ?? ""), prefs.harness)] ?? [];
  const remembered = rememberedModel(prefs.modelByHarness, prefs.harness);
  setModelId(
    prefs.harness === "fx"
      ? repairFxModel(ownList, remembered)
      : usableModel(ownList, remembered, prefs.harness),
  );
  setEffortByModel(prefs.effortByModel);
  setPermissionModeState(prefs.permissionMode);
  setFastState(prefs.fast);
  setUseWorktreeState(prefs.useWorktree);
  setBranch(branches?.current ?? null);
  setWorktreeBranch(null);
};

// Puts the composer's controls back to what the session was started with. Every
// setter here is the raw state setter, never the prefs-writing wrapper: these
// values are the session's, not the user's choice, and moving between sessions
// must not rewrite the defaults that `handleNewSession` reads back.
//
// Takes the item rather than an id because a fork's row does not reach
// `sessionIndexItems` until the render after it is made, and it needs this on
// the way in like any other session being opened.
//
// Project, branch, and the worktree flag aren't restored — the composer hides
// all three once a session exists, and they'd only mislead the next new chat.
const restoreSessionControls = (
  indexed: Pick<
    SessionIndexItem,
    "sessionId" | "harness" | "model" | "effort" | "permissionMode" | "fast"
  >,
) => {
  const pick = unsentPicks.current.get(indexed.sessionId);
  const item = { ...indexed, ...pick };
  // The raw setter, like the rest of this function: a session's harness is the
  // session's, and clicking through old ones must not rewrite the default.
  setHarnessState(item.harness);
  // A session indexed before the model was recorded, or one whose id this build
  // cannot name, reads back as the unset sentinel. Answered from the session's
  // own harness, since a model belongs to exactly one — and for a harness that
  // names no default the sentinel stands, which is what the picker reads as
  // "not chosen yet".
  const restored = isUnsetModel(item.model) ? defaultModelFor(item.harness) : item.model;
  setModelId(restored);
  // The index stores one model/effort pair, so it can only seed that model's
  // entry; the rest comes from the reader's defaults. Rebuilt from prefs rather
  // than merged into the live map, or one session's level leaks into the next
  // session's model switch.
  const efforts = pick?.efforts ?? prefs.effortByModel;
  setEffortByModel(item.effort ? { ...efforts, [restored]: item.effort } : efforts);
  setPermissionModeState(item.permissionMode);
  setFastState(item.fast);
};

/// A new task carrying a saved draft's picks. Through the raw setters, like a
/// session's: opening a draft must not rewrite the reader's defaults. Unlike a
/// session, project and worktree are restored too, since a draft has not
/// started and the composer still shows both.
const restoreDraftControls = (draft: Draft) => {
  handleNewSession();
  restoreSessionControls({ ...draft, sessionId: draft.id });
  setUseWorktreeState(draft.useWorktree);
  handleSelectProject(draft.projectPath);
  // A `dray draft new --base` session id shows here too: it is what the
  // draft starts from.
  setWorktreeBranch(draft.base ?? null, draft.projectPath);
};

/// Answers whether the reader ended up on the session they asked for, which is
/// what lets a caller tear something down only once the move is real — the crew
/// anchor is the one that needs it. False covers all three ways this does not
/// land: the id resolved to nothing and the selection rolled back, the read
/// threw, and a later click claimed the request while this one was out. That
/// last is not a failure, but the winning click owns the teardown and doing it
/// twice is doing it for a session the reader has already left.
const handleSelectSessionIndexItem = async (sessionId: string, known?: SessionIndexItem): Promise<boolean> => {
  // Claimed synchronously, so a click arriving during the read below is visible
  // to it immediately. The rendered selection cannot serve here — it is a render
  // behind, so a read finishing in that gap would still see itself as current.
  selectionRequestRef.current = sessionId;

  // Where the reader was, for the case the id turns out to resolve to nothing.
  // Whether it is still somewhere they can be put back is decided at the
  // rollback itself, not here — see there.
  const previous = selectedSessionIdRef.current;

  setSelectedSessionId(sessionId);
  // Cleared on the way in, never on the way out: the rollback below sets its
  // own sentence *after* this, so a read that resolves to nothing still says
  // so. See `handleNewSession` for why the slot has to be cleared at all.
  navGen.current++;
  setError(null);
  // Taken *after* the bump, so this read's own failure still reports — and a
  // later move retires it like any other action's.
  const fail = failUnlessLeft();

  // Opening the session is answering the notice about it — an unread completion
  // is read, and a pending request is now on screen. Not the ready-to-merge
  // card, which asks the reader to look at something a session's transcript
  // does not show; see `ANSWERED_BY_OPENING`.
  dismissNotice(sessionId, ANSWERED_BY_OPENING);

  // Opening a finished session is reading it — a mark the reader set by hand
  // included, since selecting the row is them coming back to it. Released on
  // every selection rather than only its own: the mark survives being looked
  // away from, and the next visit is what answers it.
  keptUnreadRef.current = null;
  forgetUnreadWorking(sessionId);
  if (statusOf(sessionId) === "completed") {
    markSessionRead(sessionId);
  }

  // `known` stands in for a row the index has not heard of yet: a chat just
  // started on another machine lands there a beat after its id comes back,
  // and opened before that the composer kept its own agent and model.
  if (known) setKnownRow(known);
  const indexItem = knownRows.find((i) => i.sessionId === sessionId) ?? known;
  if (indexItem) {
    restoreSessionControls(indexItem);
  }

  if (sessions.some((s) => s.sessionId === sessionId) && !evictedRef.current.has(sessionId)) {
    refreshHeld(sessionId);
    return true;
  }

  try {
    if (await loadTail(sessionId)) {
      // Held whoever asked for it — a loaded transcript is worth having and the
      // sweep decides when it stops being. The *answer* is the other question:
      // a click that landed while this read was out has already claimed the
      // request and moved the reader somewhere this read did not put them, so
      // saying it landed would let a caller tear down for a move that is no
      // longer theirs. The rollback below takes the same reading.
      return selectionRequestRef.current === sessionId;
    }

    // The id resolves to nothing on disk, so the selection has to go back where
    // it was. Leaving it is not the harmless-looking half-state it reads as:
    // `selectedSession` would be null while `selectedSessionId` still held the
    // dead id, and both `centered` and `isNewTask` derive from that null — so
    // the reader gets the *new task* composer while `handleSendMsg` still finds
    // an id, computes `isNewSession: false`, and resumes a session that is gone.
    //
    // Reached by a relayed message naming a sender since deleted: the
    // attribution is persisted deliberately, and the session it points at need
    // not outlive it. A sidebar row can go stale the same way.
    //
    // Only when this read is still the one being waited on. A click that landed
    // while it was out has already claimed the request, and rolling back onto
    // this answer would take the reader off the session they just asked for.
    if (selectionRequestRef.current !== sessionId) return false;

    // Only a session still loaded can be gone back to, and that is judged here
    // rather than before the read, for two reasons that both end in this same
    // dead end. The selection this started from is *optimistic* until its own
    // read lands, so it may itself be an id about to be rolled back; and a
    // session that was loaded when this began can be deleted while the read is
    // out, which `deleteSession` does not clear the selection for unless that
    // session was the one selected — and by here it is not.
    //
    // Nothing to go back to leaves `null`, the empty composer. Not where the
    // reader asked to be, but a state they can act from.
    const restorable =
      previous && sessionsRef.current.some((s) => s.sessionId === previous)
        ? previous
        : null;

    selectionRequestRef.current = restorable;
    setSelectedSessionId(restorable);
    // Not "deleted": all this knows is that the id resolved to nothing, and
    // deletion is the likely cause rather than the observed one.
    setError("Session not found.");
  } catch (e) {
    // An offline server has its own notice over the composer, and its
    // reconnect loads the transcript; the read's failure would say it twice.
    if (serverConnected(serverOfSession(sessionId))) fail(e);
  }

  return false;
}

/// Cuts a spawned session loose from its parent, so the sidebar stops nesting
/// it under a row it no longer belongs to.
///
/// The row is replaced from what the backend returned rather than from a local
/// edit, for `setSessionFlags`' reason: the index is authoritative, and a
/// failed write must not leave the sidebar drawing a state the disk doesn't
/// have. Nothing re-parents — detaching is one-way.
const detachSession = async (sessionId: string) => {
  const fail = failUnlessLeft();
  try {
    const updated = await invoke<SessionIndexItem | null>("detach_session", {
      sessionId,
    });
    if (!updated) return;
    patchIndex(sessionId, () => updated);
  } catch (e) {
    fail(e);
  }
};

/// Hands a task to `bot`'s chat (#1395), detach's reverse, asked of the bot's
/// server: a task on another machine is handed over there and its reports
/// collected from the bot's. The row comes back hidden under the chat, which
/// takes it out of the sidebar and into the bot's Tasks; a task elsewhere
/// answers `null` and its row follows on `session_changed`, as does what it
/// started.
const attachSession = async (sessionId: string, bot: Bot) => {
  const fail = failUnlessLeft();
  try {
    const updated = await invoke<SessionIndexItem | null>(
      "attach_session",
      { sessionId, bot: bot.id },
      serverOfPath(bot.path),
    );
    if (!updated) return;
    patchIndex(sessionId, () => updated);
  } catch (e) {
    fail(e);
  }
};

/// Puts a session's index entry, as the store now holds it, into both copies.
/// Shared by the sidebar's own writes and by `session_changed`, which carries
/// the ones `dray session settle` and friends make.
const applyIndexItem = (updated: SessionIndexItem) => {
  const { sessionId } = updated;
  // The row's own server sent it, so it says where the session lives, over
  // any note a card drawing it from elsewhere left.
  noteSession(sessionId, serverOfPath(updated.cwd));
  // Settled from anywhere, the CLI included: its machine may be done with.
  if (updated.archived) {
    void retireIfDone(serverOfPath(updated.cwd));
    closeElsewhere(sessionId);
  }
  noteWrite(sessionId);
  moveActive((rows) => withChanged(rows, updated));
  setSessionIndexItems((prev) => {
    // The ref, not the closure: this runs after the write, and the reader can
    // toggle the split while one is in flight. Judged against the captured
    // value it would sort the row into whichever view was open when the
    // button was pressed — dropping it from the list now on screen, or
    // inserting a settled row into the active one.
    const belongsHere = updated.archived === showArchivedRef.current;
    // The row can be written from a view it was never drawn in: the settled
    // split keeps the selection across a toggle, so the composer's unsettle
    // bar is reachable while the sidebar is showing the active list. Left to
    // the map below that write lands nowhere — the row is in neither list,
    // and the session the reader just took back has no row at all until
    // something else refetches.
    if (belongsHere && !prev.some((i) => i.sessionId === sessionId)) {
      return [...prev, updated];
    }

    // Archiving from the active list — or unarchiving from the archived one —
    // moves the row to the other view, so it leaves this one rather than
    // sitting there contradicting the filter that produced the list.
    return belongsHere
      ? patchRow(prev, sessionId, () => updated)
      : prev.filter((i) => i.sessionId !== sessionId);
  });
  // Left alone, settling the session on screen would swap in the unsettle bar
  // only after a reselect, and one renamed while the connection was down would
  // keep its old name in the titlebar.
  setSessions((prev) => prev.map((s) => (s.sessionId === sessionId ? withRow(s, updated) : s)));
  if (updated.archived) evictSessions({ sessionId });
};

/// The cloud machine a session runs on, or `null` for any other server.
const cloudMachineOf = (sessionId: string): ServerId | null => {
  const item = knownRowsRef.current.find((i) => i.sessionId === sessionId);
  const server = item ? serverOfPath(item.cwd) : serverOfSession(sessionId);
  return isCloud(server) ? server : null;
};

/// Whether a live session is on `machine`, leaving out `except` — one being
/// settled or deleted this moment, which a stopped machine's kept list still
/// names as live. A task's machine is its own, but a fork or a spawned child
/// can share it. Asked of the machine where it answers and of its kept list
/// where it doesn't: the sidebar holds one side of the settled split, so it
/// cannot say. `null` where neither knows.
const othersLive = async (except: string | null, machine: ServerId): Promise<boolean | null> => {
  const live = serverConnected(machine)
    ? await invoke<SessionIndexItem[]>("list_session_index_items", { archived: false }, machine).catch(() => null)
    : ((await loadServerCaches())[machine]?.sessions ?? null);
  return live && live.some((i) => i.sessionId !== except && !i.archived);
};

/// Machines a delete is out for, so a settle heard twice deletes once.
const retiring = useRef(new Set<ServerId>());

/// Deletes a settled task's machine. A failure says so, since the machine
/// would otherwise sit there unseen.
const retireCloudMachine = async (machine: ServerId): Promise<boolean> => {
  if (retiring.current.has(machine)) return true;
  retiring.current.add(machine);
  try {
    await invoke("drop_cloud_machine", { id: machine }, LOCAL);
    return true;
  } catch (e) {
    setError(`Couldn't delete its cloud machine: ${e}`);
    return false;
  } finally {
    retiring.current.delete(machine);
  }
};

/// Deletes `machine` once nothing live is left on it. Run on every settled row
/// the app hears of, so a settle from `dray session settle` counts too. Names
/// no session to leave out: by the time this runs one may have been taken back.
const retireIfDone = async (machine: ServerId) => {
  if (!isCloud(machine) || retiring.current.has(machine)) return;
  if (flagWrites.current.has(machine)) {
    deferredChecks.current.add(machine);
    return;
  }
  const live = await othersLive(null, machine);
  // Read again after the wait: a write that started meanwhile would lose its
  // reply with the connection.
  if (flagWrites.current.has(machine)) deferredChecks.current.add(machine);
  else if (live === false) await retireCloudMachine(machine);
};

/// Flag writes still waiting on each cloud machine's reply. The machine says
/// `session_changed` before it answers, and deleting it then would turn a
/// settle that landed into an error; the reply's own row checks again.
const flagWrites = useRef(new Map<ServerId, number>());
/// A check put off for a pending write, run once the machine's last one
/// finishes — failed ones too, since a reply lost with the connection can
/// still have settled the session.
const deferredChecks = useRef(new Set<ServerId>());
const countFlagWrite = (machine: ServerId | null, by: 1 | -1) => {
  if (!machine) return;
  const n = (flagWrites.current.get(machine) ?? 0) + by;
  if (n > 0) {
    flagWrites.current.set(machine, n);
    return;
  }
  flagWrites.current.delete(machine);
  if (deferredChecks.current.delete(machine)) void retireIfDone(machine);
};

/// Writes a session's flags — settled, pinned, hidden, set aside — and answers
/// whether it landed.
///
/// One call for all of them, so a click writes only the one it owns. The row is
/// replaced from what the store returned rather than from the value sent — the
/// index is authoritative, and a failed write must not leave the sidebar
/// showing a state the disk doesn't have.
///
/// The answer is what callers navigate on. A failed write leaves the row where
/// it was, so acting anyway — following it to the other view, celebrating a
/// settle that did not happen — describes a move the index never made.
const setSessionFlags = async (
  sessionId: string,
  flags: { archived?: boolean; pinned?: boolean; hidden?: boolean; aside?: boolean },
): Promise<boolean> => {
  const fail = failUnlessLeft();
  const server = serverOfSession(sessionId);
  noteFlagWrite(sessionId);
  // Set aside or brought back while the session's server is down: held on
  // this Mac and written there once it answers (#1050). Settle is never held,
  // since it stops a child only that server can reach.
  const holdable = flags.aside !== undefined && flags.archived === undefined && flags.hidden === undefined;
  const hold = async () => {
    await holdFlags(server, sessionId, { aside: flags.aside!, pinned: flags.pinned }, botServerOf(knownRowsRef.current, sessionId));
    return true;
  };
  if (holdable && server !== LOCAL && !serverConnected(server)) {
    try {
      return await hold();
    } catch (e) {
      fail(e);
      return false;
    }
  }
  // Only its own server can stop the child, so a stopped one leaves the task
  // stuck; removing that machine is what clears it from here (#1114).
  if (flags.archived && server !== LOCAL && !serverConnected(server) && !isCloud(server)) {
    const name = serverName(server);
    fail(`${name} isn't connected, so this task can't be settled there. To clear its tasks from here, remove ${name} in Settings → Servers.`);
    return false;
  }
  const machine = cloudMachineOf(sessionId);
  // Its machine is deleted with it, so a stopped one is not woken just to
  // write a flag it is about to lose.
  if (flags.archived && machine && !serverConnected(machine) && (await othersLive(sessionId, machine)) === false) {
    const retired = await retireCloudMachine(machine);
    if (retired) closeElsewhere(sessionId);
    return retired;
  }
  try {
    // An older held flag is superseded, and must not land after this write.
    // Ahead of the count, which only the write's own `finally` takes back.
    if (flags.aside !== undefined) await unholdFlags(sessionId);
    // Before the write, while the parent's server can still say what it keeps.
    const away = flags.archived !== undefined ? await childrenElsewhere(sessionId) : [];
    countFlagWrite(machine, 1);
    const updated = await invoke<SessionIndexItem | null>("set_session_flags", {
      sessionId,
      archived: flags.archived ?? null,
      pinned: flags.pinned ?? null,
      hidden: flags.hidden ?? null,
      aside: flags.aside ?? null,
    }).finally(() => countFlagWrite(machine, -1));
    // Null is the backend finding no such session, which is a write that did
    // not happen like any other.
    if (!updated) return false;
    applyIndexItem(updated);
    // A hidden child is drawn in this session's crew alone, so it goes where
    // the parent goes — or stays, a bot's task's sub-task being adopted. The
    // server walked the whole tree and decided; this list holds one side of
    // it, so each child is read back rather than judged here. Awaited, so a
    // caller that refetches the other side afterwards reads them already moved.
    if (flags.archived !== undefined) {
      await rereadChildren(sessionId);
      await Promise.all(away.map((c) => setSessionFlags(c.sessionId, { archived: flags.archived })));
    }
    return true;
  } catch (e) {
    // Dropped between the check above and the call.
    if (holdable && server !== LOCAL && !serverConnected(server)) {
      try {
        return await hold();
      } catch {}
    }
    fail(e);
    return false;
  }
};

// Applies whatever a link write answered with to both copies of the session.
//
// Two copies, for `setSessionFlags`' reason: the sidebar reads the index items
// and the open transcript holds its own flattened copy, which is what the panel
// and its tab are drawn from. Leaving either behind shows an issue that is no
// longer linked, or hides one that is.
const applyIssues = (sessionId: string, issues: IssueRef[]) => {
  patchIndex(sessionId, (i) => ({ ...i, issues }));
  setSessions((prev) =>
    prev.map((s) => (s.sessionId === sessionId ? { ...s, issues } : s)),
  );
};

// Removes one. `key` is the tracker's own id from the row that was clicked; the
// backend also accepts the human identifier, which is what the CLI passes.
const unlinkIssue = async (sessionId: string, key: string) => {
  const fail = failUnlessLeft();
  try {
    applyIssues(sessionId, await invoke<IssueRef[]>("unlink_issue", { sessionId, key }));
  } catch (e) {
    fail(e);
  }
};

// The half of the removal that can only run once git has answered: the
// relocated entry, applied to both copies of the session.
const applyWorktreeRemoval = (sessionId: string, updated: SessionIndexItem) => {
  // A retry that worked retires the card that reported the first attempt.
  // Reachable without going through it: the failure leaves the settled bar's
  // own button on screen, so the reader can press that instead of View, and
  // the card would sit there for the rest of its fifteen seconds still saying
  // the cleanup failed.
  dismissNotice(sessionId, "worktree-failed");

  patchIndex(sessionId, () => updated);
  // The open transcript holds its own copy of these fields, and `cwd` is the
  // one that matters: the changes panel and the PR tab both read it, and left
  // pointing into the deleted tree they would read a directory that is gone.
  // Copied off the write rather than restated here — spelling the relocation
  // out a second time is how this and the index drift, and it had: `branch`
  // was cleared here while the entry on disk keeps `worktree-<name>` for the
  // PR tab to find its PR by.
  setSessions((prev) =>
    prev.map((s) =>
      s.sessionId === sessionId
        ? {
            ...s,
            cwd: updated.cwd,
            worktreeName: updated.worktreeName,
            worktreeRemoved: updated.worktreeRemoved,
            branch: updated.branch,
          }
        : s,
    ),
  );
  // A killed child leaves no `session_status`, so the sidebar would sit on
  // whatever it last saw — `in_progress` for a session that was mid-turn.
  setStatusBySession((prev) => withEntry(prev, sessionId, "idle"));
  evictSessions({ sessionId, status: "idle" });
};

// Takes back the "Deleted" the reader has already been shown.
//
// A card rather than the error banner, which is where this used to go and can
// no longer carry it: that banner is drawn above the composer, and a settled
// session draws the settled bar instead — so the one state this can be reached
// from is the one state the banner is not on screen in.
//
// **It says the cleanup failed, not that the tree is still there**, and the
// difference is the whole of the copy. The removal is a run of steps and any of
// them can be the one that answers: git refusing leaves the directory, but the
// index write is *last*, so a failure there is a tree already deleted and a
// session that was never moved off it. Naming the outcome would mean naming
// which step, which the backend does not report; naming the operation is true
// of every one of them.
//
// `reason` is the backend's own sentence and the whole of the detail line — the
// only thing that says which step this was. The button is the nearest thing to
// a cure: the entry is only cleared by that last step, so the settled bar is
// still carrying the control that runs the rest, whichever end it stopped at.
const reportWorktreeFailure = (sessionId: string, title: string, reason: string) => {
  // The removal is started and not awaited, so this can land in a space the
  // reader has since left — and `subject` is the session's own title.
  if (!canAnnounce(sessionId)) return;

  pushNotice({
    sessionId,
    kind: "worktree-failed",
    // The news, not an action: there is nothing here for the reader to decide,
    // and a card that opened with a verb would be asking them to.
    label: "Worktree cleanup failed",
    subject: title,
    detail: reason,
  });
};

// Deletes the worktree a session was running in, keeping the session. The
// backend kills the child, removes the tree and its branch, and relocates the
// index entry to the project root; the row is replaced from what it returns,
// for the reason `setSessionFlags` above gives.
//
// The relocated item no longer carries a `worktreeName`, which is what retires
// every control that offers this — the button disappears because the thing it
// acted on is gone, rather than because anything tracks that it was pressed.
//
// **Started, not awaited.** Unlocking the tree, removing it and deleting its
// branch is three git commands over a directory that can be large, and both
// callers have something better to say than "wait": the dialog closes and the
// card goes to "Deleted". So this returns as soon as the work is under way,
// and the two things that can only be known later — the relocated row, and a
// refusal — arrive on their own.
//
// `origin` is who asked, and all it decides is whether a failure is reported.
// `"asked"` means the reader pressed something — a button, a card, or one that
// skipped its confirm because the tree had already gone — so they are owed the
// answer, whether that is the close they saw or a card taking it back.
// `"tidy"` is the app's own pass on settle over a worktree that was not there:
// nothing was drawn and nothing was promised, and the session was pointing at a
// missing directory before this ran, so a card would raise a state the reader
// has never seen and cannot act on.
//
// `named` is the task's title where the caller holds it: a settled row has left
// the list on screen by the time its card is answered.
const removeWorktree = (sessionId: string, origin: "asked" | "tidy" = "asked", named?: string) => {
  // A second press cannot be allowed through, and the window this opened is
  // why. The row keeps its "Delete worktree" button until the write lands, so
  // the same tree can be asked for twice — and the second call, arriving after
  // the first relocated the entry, is refused with "that session is not running
  // in a worktree". That is a cleanup that worked, reported to the reader as
  // one that failed, which is the failure `merge_pr` re-reads the pull request
  // to avoid.
  //
  // **Held past success, not until the promise settles.** Clearing it there
  // looks equivalent and is a frame early: React schedules the re-render that
  // retires the button, so the button outlives the guard by however long that
  // takes to commit — which is the exact window above, still open. A task
  // restored from an archive has a worktree again, on a row of its own.
  const row = () => knownRowsRef.current.find((i) => i.sessionId === sessionId);
  if (!worktreeRemovals.claim(sessionId, row())) return;

  // Read now rather than on the way out: by the time a refusal lands the row
  // may have moved, and the title is what says which session the card is about.
  const title = named ?? row()?.title ?? "";

  void invoke<SessionIndexItem>("remove_session_worktree", { sessionId })
    // Two callbacks rather than `.then(…).catch(…)`, so the failure card can
    // only ever report the backend refusing. Chained, a throw out of the write
    // above would land in the same handler and be described as a cleanup that
    // failed, when it was the one thing here that succeeded.
    .then(
      (updated) => {
        worktreeRemovals.land(sessionId, row());
        applyWorktreeRemoval(sessionId, updated);
      },
      (e) => {
        worktreeRemovals.release(sessionId);
        if (origin === "asked") reportWorktreeFailure(sessionId, title, String(e));
      },
    );
};

// Copies a session onto a new id so it can be carried on in two directions at
// once. The id is minted here for the same reason a new session's is — this app
// chooses session ids and the CLI adopts them.
//
// Selected on arrival, since forking is asking to work in the copy. Nothing
// spawns yet: the backend leaves the CLI's own fork for the first send, and the
// snapshot it returns is the parent's copied log, so the new session opens
// reading exactly like the one it came from.
const forkSession = async (sessionId: string, worktree: boolean) => {
  const fail = failUnlessLeft();
  const forkId = crypto.randomUUID();

  let snapshot: SessionSnapshot;
  expectTranscript(forkId);
  try {
    snapshot = await invoke<SessionSnapshot>("fork_session", {
      sessionId,
      forkId,
      worktree,
    });
  } catch (e) {
    stopExpecting(forkId);
    fail(e);
    return;
  }

  setError(null);
  upsertSession(snapshot);
  moveActive((rows) => withChanged(rows, snapshot));
  // A fork is never archived, so it belongs to the active list alone — pushed
  // unconditionally it would show up under the archived filter too. The ref,
  // since this runs after the fork's round trip.
  if (!showArchivedRef.current) {
    // `session_created` can land before this answer does.
    setSessionIndexItems((prev) => [...prev.filter((i) => i.sessionId !== snapshot.sessionId), snapshot]);
  }
  // Claimed like every other selection path, or an eviction tick landing
  // before this renders sees both selection refs on the parent and drops the
  // fork it is about to show.
  selectionRequestRef.current = snapshot.sessionId;
  setSelectedSessionId(snapshot.sessionId);
  // A fork opens selected, so this is a move: an action still out on the
  // parent must not report into the fork's composer.
  navGen.current++;
  restoreSessionControls(snapshot);
};

// Removes the session everywhere it's held, backend first: the row must not
// disappear before the disk agrees, or a failed delete leaves the sidebar
// missing a session that is still there on the next launch.
//
// Deleting the open one falls back to the empty composer rather than to a
// neighbour — the next session is not a guess worth making, and `handleNewSession`
// is the one path that also restores the user's own defaults.
/// Deletes a session and every hidden child; false where the server refused.
const deleteSession = async (sessionId: string): Promise<boolean> => {
  const fail = failUnlessLeft();
  // Marked before the call, not after it. Deleting a session mid-turn kills
  // its child, and the status that publishes lands while this is still
  // awaiting its answer — where it announced "Done" for a session on its way
  // out and left its status behind for good.
  deletedRef.current.add(sessionId);
  const machine = cloudMachineOf(sessionId);
  // A stopped machine with nothing else on it is deleted whole, so it is not
  // woken to delete one log first.
  const whole = !!machine && !serverConnected(machine) && (await othersLive(sessionId, machine)) === false;
  const away = await childrenElsewhere(sessionId);
  try {
    if (!whole) await invoke<boolean>("delete_session", { sessionId });
    if (machine) void (whole ? retireCloudMachine(machine) : retireIfDone(machine));
  } catch (e) {
    deletedRef.current.delete(sessionId);
    // A delete can stop the child and then fail, and the status that said so
    // was dropped above. The index has it: the live reading goes, so the row
    // falls back on the entry read here.
    setStatusBySession(({ [sessionId]: _, ...rest }) => rest);
    setWorking(sessionId, () => null);
    invoke<SessionIndexItem | null>("session_index_item", { sessionId })
      .then((item) => item && applyIndexItem(item))
      .catch((err) => console.error("could not reread", sessionId, err));
    fail(e);
    return false;
  }

  // Read before the row goes. A hidden child has no row of its own to be
  // deleted from, so it goes with its parent, unless a bot's task left it
  // running: the server decided, so each is asked for after the delete.
  const home = homeOf(sessionId);
  const children = hiddenChildren(knownRows, sessionId).filter((c) => homeOf(c.sessionId) === home);
  forgetDeleted(sessionId);
  await Promise.all(
    children.map(async (c) => {
      const kept = await invoke<SessionIndexItem | null>("session_index_item", { sessionId: c.sessionId }).catch(
        () => undefined,
      );
      if (kept) applyIndexItem(kept);
      else if (kept === null) await deleteSession(c.sessionId);
    }),
  );
  await Promise.all(away.map((c) => deleteSession(c.sessionId)));
  return true;
};

/// Lets go of everything held for a deleted session: its row, transcript and
/// live state. Run by this app's own delete and by `session_deleted`, which
/// says another client deleted it.
const forgetDeleted = (sessionId: string) => {
  // Its child dying is the last thing a deleted session says.
  deletedRef.current.add(sessionId);
  noteWrite(sessionId);
  setSessionIndexItems((prev) => withoutTask(prev, sessionId));
  moveActive((rows) => withoutTask(rows, sessionId));
  setSessions((prev) => prev.filter((s) => s.sessionId !== sessionId));
  retireStreamingBlock(sessionId);
  setStatusBySession(({ [sessionId]: _, ...rest }) => rest);
  setWorking(sessionId, () => null);
  setTasksBySession(({ [sessionId]: _, ...rest }) => rest);
  setServingBySession(({ [sessionId]: _, ...rest }) => rest);
  setQueuedBySession(({ [sessionId]: _, ...rest }) => rest);
  // Every kind: a card about a session that is gone opens nothing.
  dismissNotice(sessionId);
  forgetTranscript(sessionId);
  forgetDocs(sessionId);
  forgetOpenFiles(sessionId);
  forgetClosedTabs(sessionId);
  forgetParkedTabs(sessionId);
  closeElsewhere(sessionId);

  if (selectedSessionIdRef.current === sessionId) {
    handleNewSession();
  }
};

const homeOf = (sessionId: string) => {
  const item = knownRows.find((i) => i.sessionId === sessionId);
  return item ? serverOfPath(item.cwd) : serverOfSession(sessionId);
};

/// The hidden children of `parentId` held on another server — a task started
/// with `--machine --hidden` — which a settle or delete on the parent's server
/// cannot reach, so the app carries it to them: unless the parent's server says
/// it keeps them, a bot's task's sub-tasks outliving it. An older server
/// answers `unknown command`, read as the cascade it always made.
const childrenElsewhere = async (parentId: string): Promise<SessionIndexItem[]> => {
  const home = homeOf(parentId);
  const away = hiddenChildren(knownRows, parentId).filter((c) => homeOf(c.sessionId) !== home);
  if (away.length === 0) return [];
  const keeps = await invoke<boolean>("session_keeps_children", { sessionId: parentId }).catch(() => false);
  return keeps ? [] : away;
};

/// Every hidden session held under `parentId`, read back from the server after
/// a settle there: it settled them with the parent or left a bot's task's
/// sub-tasks running, and the index it judged by is whole where this list is not.
const rereadChildren = async (parentId: string) => {
  const seen = new Set([parentId]);
  const ids: string[] = [];
  for (let at = [parentId]; at.length; ) {
    at = at.flatMap((id) => hiddenChildren(knownRows, id).map((c) => c.sessionId)).filter((id) => !seen.has(id));
    at.forEach((id) => seen.add(id));
    ids.push(...at);
  }
  await Promise.all(
    ids.map((id) =>
      invoke<SessionIndexItem | null>("session_index_item", { sessionId: id })
        .then((item) => item && applyIndexItem(item))
        .catch((err) => console.error("could not reread", id, err)),
    ),
  );
};

// Refetched on every toggle rather than filtered from one cached list: the two
// views are disjoint, so holding both would mean tracking which of them a flag
// write belongs to.
//
// `indexSide` says which side the loaded list belongs to, written in the same
// batch as the list. `showArchived` alone lies for the read's duration: the
// toggle flips it at once while the list still holds the other side, and a
// reader pruning "sessions no longer listed" against that would prune them
// all.
//
// A read outlived by a second press is dropped: two reads in flight land in
// whatever order the backend answers, and the earlier one landing last put
// the side just left back on screen under a toggle saying otherwise.
//
// Every server is read; a server's `live_state` reads it again, since rows
// created or retitled while the socket was down announced themselves to
// nobody. An unreachable server cannot be asked for the side just picked, so
// its last answer for that side stands in, drawn dimmed like the rest of it.
//
// The side being left is cached from what is on screen rather than from the
// last read, since settling or unsettling a row moves it without a read. A
// row the side left now holds is never restored onto this one.
useEffect(() => {
  const servers = [LOCAL, ...connectedRemotes()];
  setSessionIndexItems((prev) => {
    let next = prev.filter((i) => servers.includes(serverOfPath(i.cwd)));
    for (const s of remoteServers()) {
      if (servers.includes(s.id) || !s.on) continue;
      const left = prev.filter((i) => serverOfPath(i.cwd) === s.id);
      lastIndex.set(`${s.id}:${!showArchived}`, left);
      const moved = new Set(left.map((i) => i.sessionId));
      const kept = lastIndex.get(`${s.id}:${showArchived}`) ?? [];
      next = [...next, ...kept.filter((i) => !moved.has(i.sessionId))];
    }
    return next;
  });
  for (const server of servers) readServer(server);
}, [showArchived])

const modelsAgain = useReadAgain(activeServer);
useEffect(() => {
  let cancelled = false;
  setLoadingModels(true);

  const server = activeServer;
  invoke<Model[]>("list_models", { harness }, server)
    .then((list) => {
      // Guarded because pi's read spawns a child and can take a moment, so a
      // reader switching harness twice would otherwise have the first answer
      // land on the second harness's picker.
      if (cancelled) return;
      // Filed under the harness it was read for, so it is still here — and
      // still right — when the reader comes back to that agent.
      setModelsByHarness((prev) => ({ ...prev, [modelsKey(server, harness)]: list }));
      // fx's list is per-provider, so persist it under its provider for the
      // instant seed a later switch back reads. This Mac's fx alone: a
      // remote fx's provider is that server's setting.
      if (harness === "fx" && server === LOCAL) cacheFxModels(list);
      // A model belongs to exactly one harness, so switching harness leaves the
      // pick naming something the new one cannot run. Repaired here, where the
      // real list has just landed, rather than guessed at when the toggle moved.
      // fx repairs per provider, restoring that provider's last model — see
      // `landedFxModel` for the pick it must leave alone.
      const open = selectedSessionIdRef.current;
      const task = open
        ? (knownRowsRef.current.find((i) => i.sessionId === open) ??
          sessionsRef.current.find((s) => s.sessionId === open))
        : newBotPick.current;
      const started = task?.harness === harness ? task.model : null;
      setModelId((current) =>
        harness === "fx" && server === LOCAL
          ? landedFxModel(readFxModelCache(), list, current, readFxPicks())
          : openTaskModel(list, current, harness, started),
      );
    })
    .catch(() => !cancelled && modelsAgain.missed())
    .finally(() => {
      if (!cancelled) setLoadingModels(false);
    });

  return () => {
    cancelled = true;
  };
}, [harness, modelsGeneration, activeServer, modelsAgain.again])

/// Drops whatever the harnesses cached and reads again.
///
/// pi is the case it exists for: a provider logged in while Dray is open is
/// exactly the one somebody would then try to use, and waiting out the cache
/// reads as the list being wrong. Codex's list is read too, and is kept for the
/// life of the process — so this is the only way to see a model that arrived
/// with a CLI update without restarting. Claude Code's is the same: kept for
/// the process, re-asked here, and `models_changed` brings the answer back.
const refreshModels = () => {
  invoke("refresh_models", {}, activeServer)
    .catch(() => {})
    .finally(() => setModelsGeneration((n) => n + 1));
};

/// Re-reads the current harness's model list without dropping the backend
/// cache. What an fx provider switch wants: the new provider's list is already
/// keyed under its own name server-side, so a bump reads it — cached from a
/// prior visit, or probed once — where `refreshModels` would wipe every
/// provider and pay fx's ~2s startup again on the very next hop back.
const reloadModels = () => setModelsGeneration((n) => n + 1);

/// Shows a provider's cached fx models at once, before its fresh read lands.
/// Nothing happens for a provider never visited (gateway on a cold install),
/// which is the one case that still waits on the probe's loading state.
const seedFxModels = (provider: string) => {
  if (activeServer !== LOCAL) return;
  const cache = readFxModelCache();
  const cached = cache[provider];
  if (cached?.length) setModelsByHarness((prev) => ({ ...prev, fx: cached }));
  // Restore this provider's last model at once too, so the trigger and the
  // list's own mark are right on the same frame the rows appear — and with
  // nothing cached, `seededFxModel` says why the pick still moves.
  setModelId((current) => seededFxModel(cache, provider, current, readFxPicks()));
};

useEffect(() => {
  invoke<Project[]>("list_projects")
    .then((list) => {
      setProjects((prev) => mergeFrom(prev, LOCAL, list, pathOfProject));
      setProjectPath(lastSelected(list)?.path ?? null);
    })
    // Without this a failed read leaves the picker silently empty, and the
    // reason only reaches the console.
    .catch((e) => setError(String(e)));
}, [])

/// One server's projects and sessions, read again. Every server is read each
/// time it connects — its `live_state` says so — This Mac's included, since
/// its background server can restart under the app. A server that drops keeps
/// its last answer, which the sidebar draws dimmed.
const readServer = (server: ServerId) => {
  const archived = showArchivedRef.current;
  const writes = new Map(indexWrites);
  const titles = new Map(heardTitles);
  invoke<SessionIndexItem[]>("list_session_index_items", { archived }, server)
    .then((rows) => {
      if (removed(server)) return;
      const items = rows.map((i) => retitled(i, titles.get(i.sessionId), heardTitles.get(i.sessionId)));
      const moved = (id: string) => indexWrites.get(id) !== writes.get(id);
      lastIndex.set(`${server}:${archived}`, items);
      answered.add(`${server}:sessions`);
      // A remote answer noted its rows as it was qualified; This Mac's
      // clears any note that sent one of its own sessions elsewhere.
      if (server === LOCAL) for (const item of items) noteSession(item.sessionId, LOCAL);
      // A read outlived by a toggle is the side just left.
      if (archived !== showArchivedRef.current) return;
      // A pick moved while this server was out of reach sent no event here.
      // The local copy mirrors every send of ours, so a pair that differs was
      // moved elsewhere — `dray session model` most likely — and wins.
      const known = new Map(knownRowsRef.current.map((i) => [i.sessionId, i]));
      for (const item of items) {
        const was = known.get(item.sessionId);
        if (was && (was.model !== item.model || was.effort !== item.effort)) followModelPickRef.current(item);
      }
      setSessionIndexItems((prev) => {
        const fresh = overtaken(prev.filter((i) => serverOfPath(i.cwd) === server), items, moved);
        return mergeFrom(prev, server, keepRows(prev, fresh), (i) => i.cwd);
      });
      setStatusBySession((prev) => stillRunning(prev, items, serverStatusRef.current));
      if (server === LOCAL) setIndexSide(archived);
    })
    .catch((e) => {
      if (server === LOCAL) setError(String(e));
    });
  invoke<Project[]>("list_projects", {}, server)
    .then((list) => {
      if (removed(server)) return;
      lastProjects.set(server, list);
      answered.add(`${server}:projects`);
      setProjects((prev) => mergeFrom(prev, server, list, pathOfProject));
      // A launch whose first read beat the server to it picked nothing.
      if (server === LOCAL) setProjectPath((path) => path ?? lastSelected(list)?.path ?? null);
    })
    .catch(() => {});
  void refreshBots(server);
};

// A server taken off the list or turned off takes its rows with it; one that
// is merely unreachable keeps them, drawn muted (#871). Kept rows come from
// this run's reads or, after a restart, from disk, and stand in until the
// server answers again — its read then replaces them whole.
useEffect(() => {
  const keep = () => {
    const list = remoteServers();
    const absent = unreachable(list);
    const side = showArchivedRef.current;
    setProjects((prev) => withKept(prev, list, absent, (id) => lastProjects.get(id), pathOfProject));
    setSessionIndexItems((prev) => withKept(prev, list, absent, (id) => lastIndex.get(`${id}:${side}`), (i) => i.cwd));
  };
  const unsubscribe = subscribeServers(keep);
  void loadServerCaches().then((caches) => {
    for (const [id, cache] of Object.entries(caches)) {
      // A read that already landed this run is newer.
      if (!lastProjects.has(id) && cache.projects) lastProjects.set(id, cache.projects);
      if (cache.bots) keepBots(id, cache.bots);
      if (cache.previews) keepPreviews(id, cache.previews);
      seedLogin(id, cache.ghLogin);
      for (const item of cache.sessions ?? []) keptBefore.set(item.sessionId, item);
      for (const [side, items] of [[false, cache.sessions], [true, cache.archived]] as const) {
        if (!items || lastIndex.has(`${id}:${side}`)) continue;
        // Routes a click on a kept row to its server, as a read would have.
        for (const item of items) noteSession(item.sessionId, id);
        lastIndex.set(`${id}:${side}`, items);
      }
    }
    keep();
  });
  return unsubscribe;
}, [])

// Every remote's share as it stands, kept in memory on each change and
// written to disk a second after the last, so a session started or retitled
// since the last read is kept too. The copy is not delayed with the write: a
// server turned off inside that second hides its rows, and a copy taken after
// would find none. The live side only, and only while it is the one loaded:
// during a toggle the list briefly holds the other side, and filing that under
// this one would draw settled rows as live after the next restart. The settled
// side is kept from reads alone.
// A PR merging moves no index row, nor does a turn starting, and the kept
// row's `prOpen` and `status` must follow both.
const [prMarksSeen, setPrMarksSeen] = useState(0);
// A machine's `gh` login is kept with its rows too.
const loginsSeen = useMergeAccess();
// A bot chat's last line is kept with its rows, for a machine asleep at the next launch.
const previewsKept = useSyncExternalStore(subscribePreviews, previewsSeen);
useEffect(() => prMarksChanged.subscribe(() => setPrMarksSeen((n) => n + 1)), []);
useEffect(() => {
  const live = !showArchivedRef.current && indexSide === false;
  // An off server's rows are hidden, not gone: its share on screen is empty,
  // and must not be copied over what it last said.
  for (const { id } of remoteServers().filter((s) => s.on)) {
    if (live && answered.has(`${id}:sessions`)) {
      lastIndex.set(`${id}:false`, sessionIndexItems.filter((i) => serverOfPath(i.cwd) === id).map(indexRow));
    }
    if (answered.has(`${id}:projects`)) {
      lastProjects.set(id, projects.filter((p) => serverOfPath(p.path) === id));
    }
  }
  const timer = setTimeout(() => {
    for (const { id } of remoteServers()) {
      if (!answered.has(`${id}:sessions`) && !answered.has(`${id}:projects`)) continue;
      const sessions = lastIndex
        .get(`${id}:false`)
        ?.map((row) => keptRow(row, keptPrMark, statusBySession[row.sessionId], keptBefore.get(row.sessionId)));
      for (const row of sessions ?? []) keptBefore.set(row.sessionId, row);
      saveServerCache(id, {
        sessions,
        archived: lastIndex.get(`${id}:true`),
        projects: lastProjects.get(id),
        bots: botsOf(id),
        previews: previewsOf(id),
        ghLogin: loginOf(id),
      });
    }
  }, 1000);
  return () => clearTimeout(timer);
}, [sessionIndexItems, projects, indexSide, bots, prMarksSeen, statusBySession, loginsSeen, previewsKept])

// Refetched per project rather than cached: branches change outside the app.
// The guard matters because switching projects quickly would otherwise let a
// slower repo's response land on top of the faster one's.
const branchesAgain = useReadAgain(serverOfPath(projectPath ?? ""));
useEffect(() => {
  setPendingSwitch(null);
  if (!projectPath || isStandInPick(projectPath)) {
    setBranches(null);
    setBranch(null);
    return;
  }

  let cancelled = false;

  invoke<BranchList>("list_branches", { cwd: projectPath })
    .then((list) => {
      if (cancelled) return;
      setBranches(list);
      setBranch(list.current);
    })
    .catch((e) => {
      if (cancelled) return;
      // Cleared rather than left stale: the picker would otherwise offer the
      // previous project's branches for this one.
      setBranches(null);
      setBranch(null);
      setError(String(e));
      branchesAgain.missed();
    });

  return () => {
    cancelled = true;
  };
}, [projectPath, branchesAgain.again])

useEffect(() => {
  const setupListener = async () => {
    const onEvent = (event: { payload: AgentEvent; server?: ServerId }) => {
      const agentEvent = event.payload;
      const resync = event.server === LOCAL ? localResyncRef.current : null;
      if (resync) {
        const p = agentEvent.payload;
        if (p.type === "permission_requested" || p.type === "questions_asked") resync.asks.set(p.requestId, agentEvent);
        else if (p.type === "permission_decided") resync.decided.add(p.requestId);
        else if (p.type === "background_tasks_changed") resync.tasks.add(agentEvent.sessionId);
      }

        // A signal to re-read git and GitHub, never a row: kept out of the
        // transcript as it is kept out of the log.
        if (agentEvent.payload.type === "repo_changed") {
          repoChanged.emit({ sessionId: agentEvent.sessionId, pullRequest: agentEvent.payload.pullRequest });
          return;
        }

        // A move made anywhere (`dray session model`, another window) lands
        // here even where its `session_changed` was missed: logged, so a
        // reconnect's catch-up carries it too.
        if (agentEvent.payload.type === "agent_switched") {
          const { to } = agentEvent.payload;
          const { sessionId } = agentEvent;
          const moved = <T extends { harness: Harness }>(s: T): T => (s.harness !== to ? { ...s, harness: to } : s);
          if (sessionsRef.current.some((s) => s.sessionId === sessionId)) {
            setSessions((prev) => prev.map((s) => (s.sessionId === sessionId ? moved(s) : s)));
          }
          patchIndex(sessionId, moved);
        }

        if (agentEvent.payload.type != "delta") {
            // The committed event supersedes its preview, and it arrives one
            // line *before* `block_stop` — so waiting for the stop leaves both
            // on screen for a frame, the preview shoved down by the event that
            // just replaced it. Text and reasoning match on the block index;
            // `tool_call_started` carries no `BlockRef` — the mapper builds it
            // from the committed `assistant` message rather than from the
            // stream — so it matches on the tool_use id the two do share. Index
            // alone for the first: the CLI runs one block at a time, but a
            // stale preview from an earlier message would share indices.
            const payload = agentEvent.payload;
            const supersedes =
              (payload.type === "assistant_text" || payload.type === "reasoning") && payload.block
                ? (b: StreamingBlock) => b.index === payload.block!.index
                : payload.type === "tool_call_started"
                  ? (b: StreamingBlock) => b.callId === payload.callId
                  : null;
            const preview = supersedes && peekStreamingBlock(agentEvent.sessionId);
            const retiring = !!preview && supersedes(preview);

            // A new array and a transcript rebuilt for each of the several a
            // second a thinking model reports, for a counter no row draws: the
            // indicator reads it below.
            //
            // Nor for a chat nobody has loaded: its log has the event for
            // whoever opens it, and a queued update renders `App` even where it
            // changes nothing.
            const loaded = sessionsRef.current.some((s) => s.sessionId === agentEvent.sessionId);
            if (agentEvent.payload.type !== "usage_update" && (loaded || worthHolding(agentEvent))) setSessions((prev) => {
            // Held rather than dropped where the session is not here yet. See
            // `earlyEvents`: its child streams before its row exists.
            if (!prev.some((s) => s.sessionId === agentEvent.sessionId)) {
                if (worthHolding(agentEvent)) holdEarlyEvent(agentEvent);
                return prev;
            }

            return prev.map((s) =>
                s.sessionId === agentEvent.sessionId
                ? { ...s, events: appendLive(s.events, agentEvent) }
                : s,
            );
            });
            // Beside the commit above, so one render draws the row and takes
            // its preview down: see `useShown`.
            if (retiring) retireStreamingBlock(agentEvent.sessionId);

            // A held prompt reached the CLI, so the pending row it was drawn as
            // gives way to the real one now in the transcript. Matched by
            // position rather than by id — the flush delivers oldest-first and
            // the event carries the event's own id, not the queue entry's — so
            // dropping the head is exact.
            // A relayed prompt was never drawn as a row (`publish_queue`
            // leaves it out), so its delivery retires none.
            if (
              agentEvent.payload.type === "user_message" &&
              agentEvent.payload.queued &&
              !agentEvent.payload.from
            ) {
              // The oldest row a `queue_changed` has named: a send's reply can
              // draw a newer row before the server's word on it, and that row
              // is still waiting. A server too old to say keeps the head.
              const seen = queueSeenRef.current[agentEvent.sessionId] ?? [];
              setQueuedBySession((prev) => {
                const cur = prev[agentEvent.sessionId];
                if (!cur?.length) return prev;
                const at = seen.length ? cur.findIndex((q) => seen.includes(q.message.id)) : 0;
                if (at < 0) return prev;
                // Idempotent, so React invoking this twice carries nothing twice.
                carryImages(imagesOf(cur[at].attachments), agentEvent);
                return { ...prev, [agentEvent.sessionId]: cur.filter((_, i) => i !== at) };
              });
            }

            // The CLI announces a model request within 30ms of every tool
            // result, and again at the top of each turn — so this marks the
            // start of every blank stretch, which is what the old "nothing has
            // rendered yet" rule could only approximate.
            if (agentEvent.payload.type === "model_request_started") {
              setWorking(agentEvent.sessionId, () => ({ tokens: 0 }));
            }

            // A prompt going out is the other start of a blank stretch, and
            // the only one on fx: it mints `model_request_started` with the
            // *first update it gets back*, so a queue flushed by Send now
            // leaves the turn open and the screen dead until the model speaks.
            // `handleSendMsg` writes the wait optimistically for a prompt the
            // reader sent from the composer; this covers one the backend hands
            // over — a flushed queue, a relayed `dray send`.
            //
            // The event is logged *before* the transport write, so it says the
            // prompt is on its way rather than that a child took it. That is
            // the right side to err on: a send that fails releases the turn,
            // and a status off `in_progress` clears the wait below.
            if (agentEvent.payload.type === "user_message") {
              setWorking(agentEvent.sessionId, () => ({ tokens: 0 }));
            }

            // Any message brings a set-aside session back — a relayed one too,
            // which no send here saw. The backend clears the index at the send
            // and again at a queued one's delivery, so the two agree.
            if (agentEvent.payload.type === "user_message") {
              const modified = new Date().toISOString();
              patchIndex(agentEvent.sessionId, (i) => ({
                ...i,
                aside: false,
                continueAt: undefined,
                continueOff: false,
                modified,
              }));
            }

            // A thinking block reports its size on `usage_update` and nowhere
            // else. Only a non-null reading counts: the same payload carries
            // every other usage field, so a turn-level update would otherwise
            // reset the counter to zero mid-thought.
            if (agentEvent.payload.type === "usage_update") {
              const { reasoningTokens } = agentEvent.payload;
              if (reasoningTokens !== null) {
                setWorking(agentEvent.sessionId, (cur) => cur && { ...cur, tokens: reasoningTokens });
              }
            }

            // The turn is over whether or not a block ever opened. One cut short
            // may leave a preview whose `block_stop` was never sent, the chat not
            // being open, and the next turn would draw it.
            if (agentEvent.payload.type === "turn_completed") {
              setWorking(agentEvent.sessionId, () => null);
              if (!agentEvent.subagent) retireStreamingBlock(agentEvent.sessionId);
            }

            // The CLI moved the session to another model for good — a refusal's
            // fallback. The index already says so; a composer on this session
            // follows too, or its next send restates the model the CLI left.
            if (
              agentEvent.payload.type === "notice" &&
              agentEvent.payload.model &&
              agentEvent.sessionId === selectedSessionIdRef.current
            ) {
              setModelId(agentEvent.payload.model);
            }

            // Republished whole on every change, so the latest set replaces
            // rather than merges. The backend mints an empty one when the child
            // exits, which is what clears a dead child's tasks from here.
            if (agentEvent.payload.type === "background_tasks_changed") {
              const { tasks } = agentEvent.payload;
              setTasksBySession((prev) => ({ ...prev, [agentEvent.sessionId]: tasks }));
              setServingBySession(({ [agentEvent.sessionId]: _, ...rest }) => rest);
              // The other half of the guard in `session_status`: a turn that
              // ended with a task still open kept its asks, since the task's
              // subagent could be the one asking. With the set drained and no
              // turn running, nothing is left that could answer them.
              if (tasks.length === 0 && statusOf(agentEvent.sessionId) !== "in_progress") {
                const { sessionId } = agentEvent;
                void turnOver(
                  () => serverStatusRef.current[sessionId],
                  () => invoke<SessionIndexItem | null>("session_index_item", { sessionId }),
                ).then((over) => {
                  if (over) setAsksBySession((prev) => (prev[sessionId]?.length ? { ...prev, [sessionId]: [] } : prev));
                });
              }
            }

            // The agent has stopped and is waiting on the reader. Announced like
            // a completion because it is the same kind of news — the difference
            // is that this one holds the turn until it is answered, which is why
            // its notice does not time out.
            if (
              agentEvent.payload.type === "permission_requested" ||
              agentEvent.payload.type === "questions_asked"
            ) {
              const { requestId } = agentEvent.payload;
              const asking =
                agentEvent.payload.type === "questions_asked"
                  ? "Needs an answer"
                  : "Needs permission";

              setAsksBySession((prev) => {
                const cur = prev[agentEvent.sessionId] ?? [];
                if (cur.includes(requestId)) return prev;
                return { ...prev, [agentEvent.sessionId]: [...cur, requestId] };
              });
              // Ahead of the render, which reassigns it: an eviction already
              // queued judges "holding a card" off this ref, and the card is
              // never logged, so dropping the transcript now loses it.
              const held = asksBySessionRef.current[agentEvent.sessionId] ?? [];
              if (!held.includes(requestId)) {
                asksBySessionRef.current = { ...asksBySessionRef.current, [agentEvent.sessionId]: [...held, requestId] };
              }
              announce(agentEvent.sessionId, "asking", asking);
            }

            if (agentEvent.payload.type === "secret_requested" && !agentEvent.payload.bot) {
              const { requestId } = agentEvent.payload;
              setSecretAsks((prev) => {
                const cur = prev[agentEvent.sessionId] ?? [];
                return cur.includes(requestId) ? prev : { ...prev, [agentEvent.sessionId]: [...cur, requestId] };
              });
              announce(agentEvent.sessionId, "asking", "Needs a secret");
            }
            if (agentEvent.payload.type === "vault_unlock_requested") {
              const { requestId } = agentEvent.payload;
              setSecretAsks((prev) => {
                const cur = prev[agentEvent.sessionId] ?? [];
                return cur.includes(requestId) ? prev : { ...prev, [agentEvent.sessionId]: [...cur, requestId] };
              });
              announce(agentEvent.sessionId, "asking", "Vault locked");
            }
            if (agentEvent.payload.type === "secret_answered") {
              const { requestId } = agentEvent.payload;
              setSecretAsks((prev) => {
                const cur = prev[agentEvent.sessionId];
                if (!cur?.includes(requestId)) return prev;
                return { ...prev, [agentEvent.sessionId]: cur.filter((id) => id !== requestId) };
              });
              if (!asksBySessionRef.current[agentEvent.sessionId]?.length) dismissNotice(agentEvent.sessionId, "asking");
            }

            // The card is answered, so both the rail mark and the notice
            // pointing at it have nothing left to point at.
            if (agentEvent.payload.type === "permission_decided") {
              const { requestId } = agentEvent.payload;
              setAsksBySession((prev) => {
                const cur = prev[agentEvent.sessionId];
                if (!cur?.length) return prev;
                return {
                  ...prev,
                  [agentEvent.sessionId]: cur.filter((id) => id !== requestId),
                };
              });
              dismissNotice(agentEvent.sessionId, "asking");
              questionDrafts.delete(requestId);
            }

            // Busy is no longer inferred from `turn_completed` here: a result
            // can land while a background subagent is still running, so the
            // backend's status machine owns the call and reports it on the
            // `session_status` channel instead.
            //
            // An `error` payload is deliberately **not** mirrored into the
            // composer's slot. It belongs to the session that raised it, is
            // persisted, and `EventRow` already draws it as a red row in that
            // session's transcript — where the slot is one value for the whole
            // app, so a mirrored copy followed the reader to every other
            // session and to the new-task composer, outliving the conversation
            // it was about. One decision for every harness: persisted errors
            // live in the transcript, the slot reports the reader's own last
            // action failing.
        } else {
            const payload = agentEvent.payload;

            const sessionId = agentEvent.sessionId;

            // A subagent's stream is not this conversation's. There is one
            // preview per session, so its text landed in the main transcript,
            // streamed to the end, then vanished when the committed message
            // filed itself under the run — and the primary agent's reply began
            // streaming into the space it left. Claude Code sends no deltas for
            // subagent output at all, which is why this only ever showed up
            // under Codex, where the whole run arrives on the same connection.
            //
            // Dropped rather than routed: the panel draws the committed message
            // and has no preview of its own to feed.
            if (agentEvent.subagent) return;

            if (payload.delta == "block_start") {
                // Which kind opens decides whether the wait is over. Text and a
                // tool call both start drawing immediately, so the indicator
                // steps aside; a thinking block draws nothing at all, so the
                // wait continues under a name it can finally be given. The
                // counter restarts here — `usage_update` reports the block's own
                // size, not a running session total.
                //
                // Except on fx, where the wait runs for the whole turn. Every
                // other harness announces a model request within 30ms of each
                // tool result *and* streams a tool call's arguments as a block
                // of its own, so a cleared indicator is always replaced by
                // something drawing. fx does neither: a tool call arrives whole
                // with no `block_start`, so the turn's first text block cleared
                // the indicator and nothing put it back until that tool
                // finished — leaving the first tool call of every turn bare and
                // every later one lit, which is one turn drawn two ways. So the
                // turn itself is the wait here: opened with `TurnStarted`, and
                // closed by `turn_completed` or by status leaving
                // `in_progress`, which is what a stop comes back as.
                if (agentEvent.harness !== "fx") {
                  setWorking(sessionId, () => (payload.blockType.type === "thinking" ? { tokens: 0 } : null));
                }

                // The block announces its kind up front — this is the only
                // frame that knows thinking from text, since thinking deltas
                // arrive as plain text_delta afterwards.
                startStreamingBlock(sessionId, {
                    index: payload.block.index,
                    text: "",
                    type: payload.blockType.type,
                    // Carried rather than dropped: on a large `Write` this is the
                    // only thing identifying the call for the ~40s its arguments
                    // take to stream, and the row drawn from it is what stands in
                    // for the committed event that arrives at the end.
                    name: payload.blockType.type === "tool_use" ? payload.blockType.name : null,
                    callId: payload.blockType.type === "tool_use" ? payload.blockType.id : null,
                });
            } else if (payload.delta == "text_delta") {
                appendStreamingText(sessionId, payload.block.index, payload.text);
            } else if (payload.delta == "input_delta") {
                appendStreamingText(sessionId, payload.block.index, payload.partialJson);
            } else {
                retireStreamingBlock(sessionId);
            }
        }

    };
    const unlisten = await listen<AgentEvent>("agent_event", onEvent);
    // A card answered while its server is down closes here as a real answer would.
    const unhold = onHeldClose((payload) => onEvent({ payload }));
    return () => {
      unlisten();
      unhold();
    };
  };

  const listenerPromise = setupListener();

  return () => {
    listenerPromise.then((unlisten) => unlisten());
  };
}, []);

/// The selection the reader last *asked* for, written at call time rather than
/// at render.
///
/// Not interchangeable with `selectedSessionIdRef` below, which mirrors state
/// and so lags a render behind: a click landing while a read is in flight has
/// already changed this, and has not yet changed that. Only this one can answer
/// "is my answer still the one being waited on", which is what stops a slow
/// read from overwriting a newer click.
const selectionRequestRef = useRef<string | null>(selectedSessionId);

// Inside the listener the closure would see the mount-time selection; the ref
// tracks the live one so "already being viewed" is judged against reality.
const selectedSessionIdRef = useRef(selectedSessionId);
selectedSessionIdRef.current = selectedSessionId;
// The pick a bot with no chat yet opened on. It may name a model its agent
// doesn't list, which the list landing must not replace.
const newBotPick = useRef<Bot["firstPick"]>(undefined);
useEffect(() => setShownChats([selectedSessionId, ...onScreenRef.current]), [selectedSessionId]);

// Same reason as the selection ref above: the status listener is registered
// once, so it needs the live index to name the session that just finished, and
// the live statuses to answer "is the one on screen still unread".
const knownRowsRef = useRef(knownRows);
knownRowsRef.current = knownRows;
// A space is a tag on the project, so `announce` needs the live project list to
// answer whether the session that just spoke is one the reader has put away.
// The inherited tags, or a copy drawn in a space would be refused its notices.
const projectsRef = useRef(orderedProjects);
projectsRef.current = orderedProjects;
const statusBySessionRef = useRef(statusBySession);
statusBySessionRef.current = statusBySession;
/// A session's status: the live reading where one has arrived, the index's
/// otherwise. The live map starts empty and every `live_state` empties it
/// again, so read alone it calls a session idle that is mid-turn on its server
/// — which evicted its transcript and released its status on a failed send.
/// What each session's server last said of its status, apart from the
/// optimistic writes a send makes: the reading a failed send goes back to.
const serverStatusRef = useRef<Record<string, SessionStatus>>({});
const serverStatusOf = (sessionId: string): SessionStatus | undefined =>
  serverStatusRef.current[sessionId]
  ?? knownRowsRef.current.find((i) => i.sessionId === sessionId)?.status;
const statusOf = (sessionId: string): SessionStatus | undefined =>
  statusBySessionRef.current[sessionId]
  ?? knownRowsRef.current.find((i) => i.sessionId === sessionId)?.status;
const tasksBySessionRef = useRef(tasksBySession);
tasksBySessionRef.current = tasksBySession;

// And again for the archived split: `session_created` is registered once, so
// without this it would judge every arriving session against whichever view was
// open at mount.
const showArchivedRef = useRef(showArchived);
showArchivedRef.current = showArchived;

/// The loaded sessions as of now, for the one reader that runs after an `await`
/// and so cannot trust the copy its closure captured. `deleteSession` empties a
/// row out of `sessions` without touching the selection unless that row *was*
/// the selection — so a session validated before a read can be gone by the time
/// the read answers.
const sessionsRef = useRef(sessions);
sessionsRef.current = sessions;
const asksBySessionRef = useRef(asksBySession);
asksBySessionRef.current = asksBySession;
/// What This Mac's events said while the `live_state` asked for at startup
/// was out. That one comes back as a reply, which the server's writer can send
/// after events newer than its snapshot, so laid over the snapshot rather than
/// under it — or a card raised in that gap went, its agent waiting on nothing.
const localResyncRef = useRef<LocalResync | null>(null);
const secretAsksRef = useRef(secretAsks);
secretAsksRef.current = secretAsks;

/// Where each session's unfinished catch-up started; see `catchUp`.
const catchUpFrom = useRef(new Map<string, AgentEvent[]>());

/// Appends what a session's log gained since `held` — what the socket to a
/// `dray-serve` missed while down, or what a kept transcript missed while
/// evicted. Deltas are not logged and need nothing, being previews of what
/// this delivers. Answers false where the server no longer has the session.
const catchUp = async (
  sessionId: string,
  given?: AgentEvent[],
  // The server already said what is still queued, so a missed delivery must
  // not retire a row by position: that row is one still waiting.
  queueKnown = false,
) => {
  // A catch-up that failed keeps its place: events arriving live meanwhile
  // would move "after the newest held" past the ones it never got.
  const held =
    catchUpFrom.current.get(sessionId)
    ?? given
    ?? sessionsRef.current.find((s) => s.sessionId === sessionId)?.events
    ?? [];
  catchUpFrom.current.set(sessionId, held);
  const fresh = (await newSince(sessionId, held)) ?? (await missedFromTail(sessionId, held));
  if (catchUpFrom.current.get(sessionId) === held) catchUpFrom.current.delete(sessionId);
  if (!fresh) return false;
  if (!fresh.length) return true;

  setSessions((prev) => caughtUp(prev, sessionId, held, fresh));
  const flushed = fresh.filter((e) => e.payload.type === "user_message" && e.payload.queued).length;
  if (flushed && !queueKnown) {
    setQueuedBySession((prev) =>
      prev[sessionId]?.length ? { ...prev, [sessionId]: prev[sessionId].slice(flushed) } : prev,
    );
  }
  return true;
};

/// `catchUp` for a transcript already drawn, where nobody waits on the answer.
const catchUpOrDrop = (sessionId: string, held?: AgentEvent[], queueKnown?: boolean) => {
  catchUp(sessionId, held, queueKnown)
    .then((found) => {
      if (found) return;
      // Deleted on the server while held: the copy is all that is left of it,
      // and drawing it would resume a session that is gone.
      setSessions((prev) => prev.filter((s) => s.sessionId !== sessionId));
      if (selectionRequestRef.current !== sessionId) return;
      selectionRequestRef.current = null;
      setSelectedSessionId(null);
      setError("Session not found.");
    })
    .catch((e) => console.error("could not catch up", sessionId, e));
};

/// A held remote transcript coming on screen asks for what it lacks, since
/// nothing else repairs one that missed events on a socket that stayed up (#780).
/// Never from a hover, which stays free.
///
/// The queue counts as known: `queue_changed` keeps it current over the live
/// socket, so a flush that also arrived live must not retire a second row. A
/// session with no index row is mid-send, its log not written yet, and would
/// read as deleted. A server that is down catches up when it reconnects.
const refreshHeld = (sessionId: string) => {
  const server = serverOfSession(sessionId);
  if (server === LOCAL || !serverConnected(server)) return;
  const held = sessionsRef.current.find((s) => s.sessionId === sessionId);
  if (!held) return;
  if (!knownRowsRef.current.some((i) => i.sessionId === sessionId)) return;
  catchUpOrDrop(sessionId, undefined, true);
};

/// The events logged after the newest one `held` names, asked of the server
/// directly. The ids sent are the newest few, since the last held events may
/// be unlogged ones — a card, a provisional prompt. `null` where none of them
/// were logged, or the server predates the command, and `missedFromTail`
/// answers instead.
const newSince = (sessionId: string, held: AgentEvent[]): Promise<AgentEvent[] | null> =>
  held.length
    ? invoke<AgentEvent[] | null>("get_session_since", {
        sessionId,
        after: held.slice(-64).map((e) => e.id),
      }).catch(() => null)
    : Promise.resolve(null);

/// The same answer from the tail, paged back until the log meets an event
/// already held: what an older server is asked.
const missedFromTail = async (sessionId: string, held: AgentEvent[]) => {
  const tail = await invoke<SessionSnapshot | null>("get_session_by_id", { sessionId, turns: FIRST_MOUNT });
  if (!tail) return null;
  let fetched = tail.events;
  let before = tail.olderBefore;
  let missed = missedEvents(held, fetched);
  while (missed === null && before != null) {
    const older = await invoke<SessionPage>("get_session_page", { sessionId, before, turns: 16 });
    fetched = [...older.events, ...fetched];
    before = older.olderBefore;
    missed = missedEvents(held, fetched);
  }
  // Nothing held was ever logged — a session whose only event is the
  // provisional prompt — so the whole log is news.
  return missed ?? fetched;
};

/// A `dray-serve` sends this on every connect, the first included, and it
/// replaces rather than adds to what is held: a card answered while the socket
/// was down must go, and one raised meanwhile must be drawn, or an agent waits
/// on a question nobody can see. Applied quietly — none of it is news.
///
/// Only the sending server's sessions are touched: another server's cards and
/// statuses are that server's to say, and its socket never dropped.
useEffect(() => {
  const listenerPromise = listen<LiveState>("live_state", ({ payload, server }) => {
    let resync = server === LOCAL ? localResyncRef.current : null;
    // Only the reply is laid under the window. A reconnect's own frame is newer
    // than anything the window saw, so it stands alone and the reply is dropped.
    if (resync && !payload.reply) {
      localResyncRef.current = { ...resync, superseded: true };
      resync = null;
    } else if (resync) {
      localResyncRef.current = null;
      if (resync.superseded) return;
    }
    if (resync && Date.now() - resync.since > LOCAL_RESYNC_MS) resync = null;
    const requestOf = (e: AgentEvent) => ("requestId" in e.payload ? e.payload.requestId : null);
    // Newer than the snapshot where the read was a reply: see `localResyncRef`.
    const newer = (map: "queued" | "tasks", sessionId: string) => !!resync?.[map].has(sessionId);
    const tasks = payload.tasks.filter((t) => !newer("tasks", t.sessionId));
    // A card answered while this server was down stays closed until that answer lands.
    const unheld = (e: AgentEvent) => !("requestId" in e.payload && answerHeld(e.payload.requestId));
    let asks = payload.asks.filter(unheld);
    if (resync) {
      const { decided } = resync;
      const open = (e: AgentEvent) => !decided.has(requestOf(e) ?? "");
      const raised = [...resync.asks.values()].filter((e) => open(e) && !asks.some((a) => requestOf(a) === requestOf(e)));
      asks = [...asks.filter(open), ...raised.filter(unheld)];
    }
    const secrets = (payload.secrets ?? []).filter(unheld);
    for (const e of [...asks, ...tasks]) noteSession(e.sessionId, server);
    const ours = (sessionId: string) => serverOfSession(sessionId) === server;
    const without = <T,>(map: Record<string, T>): Record<string, T> =>
      Object.fromEntries(Object.entries(map).filter(([id]) => !ours(id)));
    dropStaleEarly(ours, !!payload.reply);
    setSessions((prev) => {
      for (const ask of asks) {
        if (!prev.some((s) => s.sessionId === ask.sessionId)) holdEarlyEvent(ask);
      }
      return prev.map((s) => {
        if (!ours(s.sessionId)) return s;
        const kept = s.events.filter((e) => !isAsk(e));
        const mine = asks.filter((a) => a.sessionId === s.sessionId);
        return kept.length === s.events.length && !mine.length ? s : { ...s, events: [...kept, ...mine] };
      });
    });

    const open: Record<string, string[]> = {};
    for (const ask of asks) {
      if (ask.payload.type === "permission_requested" || ask.payload.type === "questions_asked") {
        (open[ask.sessionId] ??= []).push(ask.payload.requestId);
      }
    }
    const secretOpen: Record<string, string[]> = {};
    for (const card of secrets) {
      noteSession(card.sessionId, server);
      if (card.payload.type === "secret_requested" || card.payload.type === "vault_unlock_requested") {
        (secretOpen[card.sessionId] ??= []).push(card.payload.requestId);
      }
    }
    for (const id of new Set([...Object.keys(asksBySessionRef.current), ...Object.keys(secretAsksRef.current)])) {
      if (ours(id) && !open[id] && !secretOpen[id]) dismissNotice(id, "asking");
    }
    setAsksBySession((prev) => ({ ...without(prev), ...open }));
    // Ahead of the render, as the agent_event listener does: see there.
    asksBySessionRef.current = { ...without(asksBySessionRef.current), ...open };
    setSecretAsks((prev) => ({ ...without(prev), ...secretOpen }));
    setTasksBySession((prev) => ({
      ...without(prev),
      ...Object.fromEntries(Object.entries(prev).filter(([id]) => newer("tasks", id))),
      ...Object.fromEntries(
        tasks.flatMap((t) => (t.payload.type === "background_tasks_changed" ? [[t.sessionId, t.payload.tasks]] : [])),
      ),
    }));
    // Status is written to the index on every change, so the re-read below is
    // the server's answer; a live reading held from before the drop would
    // outrank it.
    setStatusBySession(without);
    for (const id of Object.keys(serverStatusRef.current)) {
      if (ours(id)) delete serverStatusRef.current[id];
    }
    // Absent from a server older than `queue_changed`, which says nothing.
    if (payload.queued) {
      const held = Object.fromEntries(payload.queued.map((q) => [q.sessionId, q.queued]));
      for (const id of Object.keys(queuedRef.current)) {
        if (ours(id) && !held[id] && !newer("queued", id)) void applyQueue(id, []);
      }
      for (const [id, queued] of Object.entries(held)) {
        noteSession(id, server);
        if (!newer("queued", id)) void applyQueue(id, queued);
      }
    }
    setServingBySession((prev) => ({
      ...without(prev),
      ...Object.fromEntries((payload.serving ?? []).map((s) => [s.sessionId, s.ports])),
    }));
    readServer(server);
    if (server !== LOCAL) flushHeld(server);

    for (const s of sessionsRef.current) {
      if (!ours(s.sessionId)) continue;
      retireStreamingBlock(s.sessionId);
      catchUp(s.sessionId, undefined, !!payload.queued).catch((e) => console.error("could not catch up", s.sessionId, e));
      // The list read covers the sidebar alone. An open transcript holds its
      // own flags, and a settle made while the socket was down reached nobody.
      const writes = indexWrites.get(s.sessionId);
      const title = heardTitles.get(s.sessionId);
      invoke<SessionIndexItem | null>("session_index_item", { sessionId: s.sessionId }, server)
        .then((item) => {
          if (item && indexWrites.get(s.sessionId) === writes) {
            applyIndexItemRef.current(retitled(item, title, heardTitles.get(s.sessionId)));
          }
        })
        .catch((e) => console.error("could not reread", s.sessionId, e));
    }
    // A transcript opened while this server was down never loaded, so there is
    // nothing above to catch up — it is read now rather than left blank.
    for (const id of [selectedSessionIdRef.current, ...onScreenRef.current]) {
      if (!id || !ours(id) || sessionsRef.current.some((s) => s.sessionId === id)) continue;
      loadTail(id)
        .then((found) => {
          // Deleted on the server while it was down: leave the selection on
          // it and the composer resumes a session that is gone. Selecting
          // takes the same way out when its own read finds nothing.
          if (found || selectionRequestRef.current !== id) return;
          selectionRequestRef.current = null;
          setSelectedSessionId(null);
          setError("Session not found.");
        })
        .catch((e) => console.error("failed to load a transcript", e));
    }
  });
  // Remote servers connected before this webview was listening, so their
  // `live_state` went nowhere: reopened once it is, every server says it
  // again. Listeners registered before this one are already in place.
  void listenerPromise.then(() => {
    localResyncRef.current = { since: Date.now(), asks: new Map(), decided: new Set(), queued: new Set(), tasks: new Set() };
    invoke("reconnect_servers", {}, LOCAL).catch(() => {
      localResyncRef.current = null;
    });
  });
  return () => {
    listenerPromise.then((unlisten) => unlisten());
  };
}, []);

/// Every session a split view has on screen beside the selected one. Read by
/// the listeners below, which are registered once — so a ref, written by `App`
/// whenever the active group changes.
const onScreenRef = useRef<Set<string>>(new Set());
/// Panes arriving get what selecting a session gets — a finished one is read
/// the moment it is looked at, window focus permitting — and every pane
/// entering or leaving is stamped, so a peer's idle clock starts when it
/// leaves the screen rather than reading as never viewed.
const setOnScreen = (ids: string[]) => {
  const next = new Set(ids);
  const prev = onScreenRef.current;
  const now = Date.now();
  for (const id of prev) if (!next.has(id)) lastViewedRef.current.set(id, now);
  for (const id of next) {
    if (prev.has(id)) continue;
    lastViewedRef.current.set(id, now);
    if (isWindowFocused()) {
      forgetUnreadWorking(id);
      if (statusOf(id) === "completed") markSessionRead(id);
    }
    // Selecting a session already asked for it, and a group opens that way.
    if (id !== selectionRequestRef.current) refreshHeld(id);
  }
  onScreenRef.current = next;
  setShownChats([selectedSessionIdRef.current, ...next]);
};

const onScreen = (sessionId: string) =>
  sessionId === selectedSessionIdRef.current || onScreenRef.current.has(sessionId);

/// Every session the crew column is drawing a strip for, written by `App`.
///
/// Deliberately not folded into `onScreenRef`, and the two answer different
/// questions. That one is "is this transcript being read", which is what
/// read-marking promises and what eviction is safe against — and a crew strip
/// is on screen with its transcript unloaded, so a session joining this set has
/// not been read and its green mark must stay. This one is narrower: a crew row
/// opens itself for a card, so an *ask* raised for one of these is already in
/// front of the reader. See `announce`, its only reader.
const crewSeenRef = useRef<ReadonlySet<string>>(new Set());
const setCrewSeen = (ids: string[]) => {
  crewSeenRef.current = new Set(ids);
};

/// How a transcript is asked for. A bot's chat draws the conversation and the
/// tasks it started, never the work between, so it is read as that alone, on
/// every server, older pages included: most of a bot's log is tool calls its
/// chat has no row for. Anything else over a network comes with its tool
/// bodies cut, the first frame and every page above it alike, and a row that
/// needs one asks for its call (`readCalls`). This Mac reads its own disk and
/// asks whole. So does a cloud machine: what is read from one is saved as the
/// copy its task opens from once the machine is gone (`keepCloudTranscript`),
/// when no call could be asked for. A server older than either argument
/// answers whole.
const readAs = (server: ServerId, cwd: string | null | undefined): { bot?: true; lite?: true } =>
  isBotPath(cwd) ? { bot: true } : server !== LOCAL && !isCloud(server) ? { lite: true } : {};

/// The whole events of tool calls a first frame cut, asked for by the rows
/// that need them (`completeCall`) and laid over the cut ones by id. One call
/// is a few KB where the tail it sits in is hundreds, and most rows are never
/// opened. Asks made in one frame go out as one read. An id is held only
/// while its read is out, so a row re-rendering meanwhile does not ask twice,
/// and one whose read failed, or whose page was let go and read cut again
/// (`dropOlder`), asks afresh the next time it needs its body.
const callAsks = useRef(new Map<string, Set<string>>());
const callBatch = useRef(new Map<string, Set<string>>());
const readCalls = (sessionId: string, callId: string) => {
  const asked = callAsks.current.get(sessionId) ?? new Set<string>();
  if (asked.has(callId)) return;
  callAsks.current.set(sessionId, asked.add(callId));
  const first = callBatch.current.size === 0;
  callBatch.current.set(sessionId, (callBatch.current.get(sessionId) ?? new Set<string>()).add(callId));
  if (!first) return;
  setTimeout(() => {
    const batch = callBatch.current;
    callBatch.current = new Map();
    for (const [id, callIds] of batch) {
      invoke<AgentEvent[]>("get_session_calls", { sessionId: id, callIds: [...callIds] })
        .then((whole) => {
          const byId = new Map(whole.map((e) => [e.id, e]));
          if (!byId.size) return;
          setSessions((prev) =>
            prev.map((s) => (s.sessionId === id ? { ...s, events: s.events.map((e) => byId.get(e.id) ?? e) } : s)),
          );
        })
        .catch((e) => console.error("could not read calls", id, e))
        .finally(() => {
          for (const callId of callIds) callAsks.current.get(id)?.delete(callId);
        });
    }
  }, 16);
};
useEffect(() => setCallReader(readCalls), []);

/// Reads a session's newest `FIRST_MOUNT` turns and lands them, answering
/// whether the id resolved to anything. The rest of the log is read by
/// `loadOlder` as the reader scrolls up toward it — a 21MB log is ~1.8MB of
/// tail, and the webview's `JSON.parse` of the whole was ~400ms before the
/// newest turn could draw.
///
/// One read per session however many ask at once, so a hover's prefetch and
/// the click that follows share it rather than landing twice. `hover` is a
/// read only a pointer asked for, which `prefetchTranscript` may drop.
const tailReads = useRef(new Map<string, TailRead>());
/// What the newest eviction dropped. React can run that updater at the call,
/// a render before `sessions` loses the row, so a click in between would find
/// it loaded, return early, and leave a selection with no transcript.
const evictedRef = useRef(new Set<string>());
const deletedRef = useRef(new Set<string>());
const loadTail = (sessionId: string, touch = true, hover = false): Promise<boolean> => {
  const running = tailReads.current.get(sessionId);
  if (running) {
    if (hover) running.hovers++;
    else running.kept = true;
    return running.read;
  }
  // An evicted remote transcript draws now and asks only for what is new. Its
  // index fields are taken from the live index, which may have moved since.
  const copy = takeTranscript(sessionId);
  if (copy) {
    if (touch) lastViewedRef.current.set(sessionId, Date.now());
    const item = knownRowsRef.current.find((i) => i.sessionId === sessionId);
    upsertSession(item ? { ...copy, ...item } : copy);
    // `queue_changed` kept the rows current while it was evicted, and the
    // flushes it reads back already retired theirs live.
    catchUpOrDrop(sessionId, copy.events, true);
    evictSessionsRef.current();
    return Promise.resolve(true);
  }
  // A cloud task whose machine is stopped opens from the copy kept here, and
  // catches up once a send brings the machine back.
  const item = knownRowsRef.current.find((i) => i.sessionId === sessionId);
  const title = heardTitles.get(sessionId);
  const server = item ? serverOfPath(item.cwd) : serverOfSession(sessionId);
  const kept = isCloud(server) && !serverConnected(server) ? keptCloudTranscript(server, sessionId) : null;
  const abort = new AbortController();
  const entry: TailRead = { read: Promise.resolve(false), abort, hovers: hover ? 1 : 0, kept: !hover, started: Date.now() };
  expectTranscript(sessionId);
  let landed = false;
  entry.read = Promise.resolve(kept)
    .then(
      (copy) =>
        copy ??
        invoke<SessionSnapshot | null>(
          "get_session_by_id",
          {
            sessionId,
            turns: FIRST_MOUNT,
            ...readAs(server, item?.cwd),
          },
          undefined,
          abort.signal,
        ),
    )
    .then((snapshot) => {
      if (!snapshot) return false;
      // A read outlived by a delete must not put the transcript back.
      if (deletedRef.current.has(sessionId)) return false;
      // Stamped as touched, so the count cap takes the least recently used
      // transcript rather than the one a hover just warmed for its click. A
      // neighbour prefetch is not, so it is the first thing out once it stops
      // being a neighbour.
      if (touch) lastViewedRef.current.set(sessionId, Date.now());
      upsertSession(retitled(snapshot, title, heardTitles.get(sessionId)));
      evictSessionsRef.current();
      landed = true;
      return true;
    })
    .finally(() => {
      if (tailReads.current.get(sessionId) !== entry) return;
      tailReads.current.delete(sessionId);
      if (!landed) stopExpecting(sessionId);
    });
  tailReads.current.set(sessionId, entry);
  return entry.read;
};

/// Drops a read nobody but a pointer wanted. Out of the map at once, so a
/// hover landing before the rejection settles starts afresh rather than
/// joining a read that is already gone.
const dropTailRead = (sessionId: string, entry: TailRead) => {
  if (tailReads.current.get(sessionId) === entry) {
    tailReads.current.delete(sessionId);
    stopExpecting(sessionId);
  }
  entry.abort.abort();
};

/// Starts reading a transcript the reader is about to open — a pointer resting
/// on its row or card — and answers the call that lets it go. Letting go drops
/// the read, on the wire and on the server, once no other hover holds it and
/// nothing opened it meanwhile; a click joins the same read, which keeps it.
/// Already loaded, or already being read for an open, costs nothing.
///
/// At most `HOVER_READS` pointer-only reads run at once, the oldest dropped for
/// the newest, since the newest is where the pointer is.
const prefetchTranscript = (sessionId: string): (() => void) => {
  if (deletedRef.current.has(sessionId) || sessionsRef.current.some((s) => s.sessionId === sessionId)) return () => {};
  void loadTail(sessionId, true, true).catch((e) => {
    if (e !== CANCELLED) console.error("failed to prefetch a transcript", e);
  });
  const entry = tailReads.current.get(sessionId);
  if (!entry) return () => {};
  const loose = [...tailReads.current].filter(([, r]) => !r.kept).sort(([, a], [, b]) => a.started - b.started);
  for (const [id, r] of loose.slice(0, Math.max(0, loose.length - HOVER_READS))) dropTailRead(id, r);
  let held = true;
  return () => {
    if (!held) return;
    held = false;
    entry.hovers--;
    // A read already landed is out of the map, and is a transcript worth keeping.
    if (entry.hovers <= 0 && !entry.kept && tailReads.current.get(sessionId) === entry) dropTailRead(sessionId, entry);
  };
};

/// Loads a transcript without selecting it — a split pane, or a ⌘⇧↑/↓
/// neighbour. Touches no selection ref, so a prefetch cannot be read as a move
/// the rollback owns.
const ensureLoaded = async (sessionId: string, touch = true) => {
  if (sessionsRef.current.some((s) => s.sessionId === sessionId)) return;
  try {
    await loadTail(sessionId, touch);
  } catch (e) {
    console.error("failed to load a transcript", e);
  }
};

/// The sessions up to two ⌘⇧↑/↓ presses away, warmed so a press lands on a
/// loaded transcript. Held past the count cap and the idle clock while adjacent, never
/// stamped as touched, so they cannot push out a session the reader opened and
/// one that stops being adjacent goes at the next sweep. Mid-turn is skipped.
const neighboursRef = useRef<ReadonlySet<string>>(new Set());
const setNeighbours = (ids: string[]) => {
  neighboursRef.current = new Set(ids);
  for (const id of ids) {
    if (statusOf(id) !== "in_progress") void ensureLoaded(id, false);
  }
};
/// Lets the warmed neighbours go now rather than at the next sweep. One the
/// reader viewed recently stays, since the sweep's own clock still holds it.
const dropNeighbours = () => {
  neighboursRef.current = new Set();
  evictSessionsRef.current();
};

/// The turns before what a transcript holds, prepended in log order — never
/// sorted by `seq`, which a Claude Code subagent numbers from 0. Dropped where
/// the session was evicted or re-read meanwhile, since its `olderBefore` then
/// no longer names where this page ends.
///
/// A failed read is tried again after a pause, a few times, since the
/// transcript asks only when its window moves and would otherwise sit short of
/// its first turn for as long as it stays loaded.
const pageReads = useRef(new Set<string>());
/// Per session, the byte each event a page was read above begins at: what
/// `olderBefore` named when it was the first event held. True for the life of
/// the log, which is only ever appended to, so never cleared.
const pageStarts = useRef(new Map<string, Map<string, number>>());
const loadOlder = async (sessionId: string, turns = OLDER_PAGE_TURNS, attempt = 0) => {
  const session = sessionsRef.current.find((s) => s.sessionId === sessionId);
  const before = session?.olderBefore;
  if (before == null || pageReads.current.has(sessionId)) return;
  const first = session?.events[0]?.id;
  if (first) {
    const starts = pageStarts.current.get(sessionId) ?? new Map<string, number>();
    pageStarts.current.set(sessionId, starts.set(first, before));
  }
  pageReads.current.add(sessionId);
  try {
    const page = await invoke<SessionPage>("get_session_page", {
      sessionId,
      before,
      turns,
      ...readAs(serverOfSession(sessionId), session?.cwd),
    });
    setSessions((prev) =>
      prev.map((s) => {
        if (s.sessionId !== sessionId || s.olderBefore !== before) return s;
        const held = new Set(s.events.map((e) => e.id));
        const older = page.events.filter((e) => !held.has(e.id));
        return { ...s, events: [...older, ...s.events], olderBefore: page.olderBefore };
      }),
    );
  } catch (e) {
    console.error("failed to load older turns", e);
    if (attempt < OLDER_PAGE_RETRIES) {
      setTimeout(() => void loadOlder(sessionId, turns, attempt + 1), 1000 * 2 ** attempt);
    }
  } finally {
    pageReads.current.delete(sessionId);
  }
};
useEffect(() => setOlderLoader((sessionId, turns) => void loadOlder(sessionId, turns)), []);

/// Lets go of every event above the nearest page start at or above `keepFrom`,
/// or with none named, above the tail the transcript opened on, so they are
/// read from the log again if wanted. Nothing is set where nothing would go,
/// since a new sessions array re-renders the whole app.
const dropOlder = (sessionId: string, keepFrom?: string) => {
  const starts = pageStarts.current.get(sessionId);
  const session = sessionsRef.current.find((s) => s.sessionId === sessionId);
  if (!starts || !session) return;
  const tail = [...starts].reduce<[string, number] | null>((a, b) => (a && a[1] > b[1] ? a : b), null)?.[0];
  let at = session.events.findIndex((e) => e.id === (keepFrom ?? tail));
  while (at > 0 && !starts.has(session.events[at].id)) at--;
  if (at <= 0) return;
  const id = session.events[at].id;
  setSessions((prev) =>
    prev.map((s) => {
      const from = s.sessionId === sessionId ? s.events.findIndex((e) => e.id === id) : -1;
      return from > 0 ? { ...s, events: s.events.slice(from), olderBefore: starts.get(id)! } : s;
    }),
  );
};
useEffect(() => setOlderDropper(dropOlder), []);

// When each loaded transcript was last on screen. Stamped on arrival and on
// leaving, so the idle clock starts the moment the reader looks away.
const lastViewedRef = useRef(new Map<string, number>());
useEffect(() => {
  if (!selectedSessionId) return;
  lastViewedRef.current.set(selectedSessionId, Date.now());
  return () => {
    lastViewedRef.current.set(selectedSessionId, Date.now());
  };
}, [selectedSessionId]);

/// Turns per page read above a transcript's tail.
const OLDER_PAGE_TURNS = 16;
const OLDER_PAGE_RETRIES = 3;

/// How long a loaded transcript may sit unviewed before it is dropped.
const IDLE_EVICT_MS = 10 * 60 * 1000;

/// How many transcripts stay loaded however recently they were viewed, least
/// recently touched going first. Flicking down the sidebar otherwise kept every
/// one for the whole idle window. What the rules below hold is never dropped
/// for it, so the count can sit above the cap while they do.
const LOADED_CAP = 8;

/// Drops idle transcripts from memory. Every transcript opened since launch
/// stayed resident before this — hundreds of megabytes by the end of a day.
/// The log on disk is complete, so an evicted session reloads through the
/// ordinary select path, which reads what its child logged meanwhile too.
/// `force` names a session just
/// archived or settled, which skips the clock but not the safety checks;
/// `status` beside it is the status that write just queued, since the ref
/// still reads the old one until React commits.
///
/// "Selected" is judged against both refs. `selectionRequestRef` is claimed
/// synchronously on a click and `handleSelectSessionIndexItem` returns early
/// when the transcript is already loaded — so between that click and its
/// render, the rendered ref still names the previous session and a tick here
/// would drop the one just picked, leaving a selection with no snapshot and
/// nothing to reload it.
const evictSessions = (force?: { sessionId: string; status?: SessionStatus }) => {
  // Settled or archived: nothing comes back for it soon, so no copy is kept.
  if (force) forgetTranscript(force.sessionId);
  const now = Date.now();
  const viewed = (id: string) => lastViewedRef.current.get(id) ?? 0;
  // Never the session on screen, one whose prompt is still on its way, or one
  // holding a card only its child can redraw. One mid-turn goes on the idle
  // clock alone: a task that ran for hours after one look kept growing here.
  const held = (s: SessionSnapshot, midTurn = true) => {
    const forced = s.sessionId === force?.sessionId;
    const status = forced && force.status ? force.status : statusOf(s.sessionId);
    return (
      onScreen(s.sessionId)
      || s.sessionId === selectionRequestRef.current
      || (midTurn && status === "in_progress")
      || s.events.some(isProvisional)
      || (asksBySessionRef.current[s.sessionId]?.length ?? 0) > 0
      || (secretAsksRef.current[s.sessionId]?.length ?? 0) > 0
    );
  };
  setSessions((prev) => {
    const neighbour = (s: SessionSnapshot) => neighboursRef.current.has(s.sessionId);
    let kept = prev.filter((s) => {
      if (held(s, s.sessionId === force?.sessionId)) return true;
      if (s.sessionId === force?.sessionId) return false;
      // Never viewed since load counts as idle.
      return neighbour(s) || now - viewed(s.sessionId) < IDLE_EVICT_MS;
    });
    // Neighbours sit outside the cap, or warming four would drop four the
    // reader opened.
    const counted = kept.filter((s) => !neighbour(s));
    if (counted.length > LOADED_CAP) {
      const drop = new Set(
        counted
          .filter((s) => !held(s))
          .sort((a, b) => viewed(a.sessionId) - viewed(b.sessionId))
          .slice(0, counted.length - LOADED_CAP)
          .map((s) => s.sessionId),
      );
      kept = kept.filter((s) => !drop.has(s.sessionId));
    }
    evictedRef.current = new Set(prev.filter((s) => !kept.includes(s)).map((s) => s.sessionId));
    if (kept.length === prev.length) return prev;
    // Inside the updater, and idempotent by id, so a second invocation keeps
    // the same copy again.
    for (const s of prev) {
      if (!kept.includes(s) && s.sessionId !== force?.sessionId && serverOfSession(s.sessionId) !== LOCAL) {
        keepTranscript(s);
      }
    }
    return kept;
  });
};
// Each loaded cloud transcript is kept on disk once its turn is over, so it
// opens while its machine is stopped.
useEffect(() => {
  for (const s of sessions) {
    const server = serverOfSession(s.sessionId);
    if (isCloud(server) && statusBySession[s.sessionId] !== "in_progress") {
      keepCloudTranscript(server, s, isBotPath(s.cwd) ? { bot: true } : {});
    }
  }
}, [sessions, statusBySession]);
// A cloud bot's chat is kept before it is ever opened here, and again after
// each turn: a launch with the machine asleep has nothing else to draw it from.
const keptChats = useRef(new Map<string, string>());
const cloudUp = useSyncExternalStore(subscribeServers, () =>
  remoteServers()
    .filter((s) => isCloud(s.id) && serverConnected(s.id))
    .map((s) => s.id)
    .join(","),
);
useEffect(() => {
  const up = new Set(cloudUp.split(",").filter(Boolean));
  if (up.size === 0) return;
  const loaded = new Set(sessions.map((s) => s.sessionId));
  for (const item of knownRows) {
    const server = serverOfPath(item.cwd);
    if (!up.has(server) || item.archived || !isBotPath(item.cwd) || loaded.has(item.sessionId)) continue;
    if ((statusBySession[item.sessionId] ?? item.status) === "in_progress") continue;
    if (keptChats.current.get(item.sessionId) === item.modified) continue;
    keptChats.current.set(item.sessionId, item.modified);
    void invoke<SessionSnapshot | null>("get_session_by_id", { sessionId: item.sessionId, turns: FIRST_MOUNT, bot: true }, server)
      .then((snap) => snap && keepCloudTranscript(server, snap, { bot: true }))
      .catch(() => keptChats.current.delete(item.sessionId));
  }
}, [cloudUp, knownRows, sessions, statusBySession]);
const evictSessionsRef = useRef(evictSessions);
evictSessionsRef.current = evictSessions;
useEffect(() => {
  const timer = setInterval(() => evictSessionsRef.current(), 60_000);
  return () => clearInterval(timer);
}, []);

// `completed` means finished *and unread*. Reading is what retires it, so every
// path to a read funnels through here: the status landing on the session already
// on screen, the user clicking a finished one in the sidebar, and coming back to
// a window that finished its turn while it was in the background.
/// `ending` is the turn's own completion being read on arrival. Every other
/// caller judged "completed" off the rendered status, a frame behind, so a
/// turn that started since keeps its `in_progress` rather than reading idle.
const markSessionRead = (sessionId: string, ending = false) => {
  setStatusBySession((prev) =>
    !ending && prev[sessionId] === "in_progress" ? prev : withEntry(prev, sessionId, "idle"),
  );
  forgetUnreadWorking(sessionId);
  // The notice and the unread dot report the same thing, so the read that
  // retires one retires the other.
  dismissNotice(sessionId, ANSWERED_BY_OPENING);
  // Cleared locally first — the click must feel instant. Losing the write
  // costs one stale unread dot after a restart, so a failure isn't surfaced.
  void invoke("mark_session_read", { sessionId, read: true }).catch(() => {});
};

const forgetUnreadWorking = (sessionId: string) =>
  setUnreadWorking((prev) => {
    if (!prev.has(sessionId)) return prev;
    const next = new Set(prev);
    next.delete(sessionId);
    return next;
  });

/// The reader asked for the unread mark back, from the row's own menu. The
/// reverse of `markSessionRead`, and it has to hold against the path that would
/// take it straight off again: the session may be the one on screen, so
/// `keptUnreadRef` is what the focus listener reads to leave a deliberate mark
/// alone. One id rather than a set — the mark is only under threat while the
/// reader is looking at the session, and they look at one at a time.
const keptUnreadRef = useRef<string | null>(null);
const markSessionUnread = (sessionId: string) => {
  keptUnreadRef.current = sessionId;
  setStatusBySession((prev) => withEntry(prev, sessionId, "completed"));
  void invoke("mark_session_read", { sessionId, read: false }).catch(() => {});
};

/// A session as `canAnnounce` and `announce` both read it: the index's row,
/// else the loaded copy, since a settled row is held only while its side is up.
const announcedItem = (sessionId: string) =>
  knownRowsRef.current.find((i) => i.sessionId === sessionId) ??
  sessionsRef.current.find((s) => s.sessionId === sessionId);

/// Whether a session may say anything at all right now — the space rule, asked
/// once for every channel.
///
/// Exported from the hook because the cards raised outside `announce` are the
/// ones most able to break it: both worktree notices land after an `await`, so
/// the reader can be in another space by the time one arrives, and both carry
/// the session's own **title**. Read at the call, since these listeners and
/// handlers are registered once and a held copy would be the space the app
/// launched in.
///
/// Both lists, since the index holds one side of the archived split at a time.
/// `allowedInSpace` is what refuses a session neither can name — see its own
/// note for why that direction.
///
/// `kind` adds the hidden rule, `leftToParent`: a hidden session's done and
/// ready-to-merge are its parent's to report, on every channel at once.
const canAnnounce = (sessionId: string, kind?: NoticeKind): boolean => {
  const item = announcedItem(sessionId);
  if (leftToParent(item, kind)) return false;

  const space = activeSpace(
    projectsRef.current,
    readLocalStorage<string | null>(SPACE_KEY, null),
    readLocalStorage<string[]>(SPACE_LIST_KEY, []),
  );
  return allowedInSpace(projectsRef.current, space, item?.projectPath ?? null);
};

/// The away half of `announce`: Dray Island where it takes this kind, the
/// desktop banner otherwise.
const raiseAway = (sessionId: string, kind: NoticeKind, label: string, title: string) => {
  // A card is the island's to raise while it runs: its pill counts what waits
  // and answers it in place, so a banner beside it says the same thing twice.
  // Every machine: the island follows this app's connections.
  if (kind === "asking") {
    void islandOn("asks", sessionId).then((on) => on || postOS(sessionId, kind, label, title));
    return;
  }
  // A finished turn is the island's done pill, which names the session and
  // offers Open in app, so the banner would say it twice. A failed hand-off
  // falls back to the banner rather than saying nothing.
  if (kind === "completed") {
    void islandOn("done", sessionId).then((on) =>
      on
        ? invoke("island_done", { sessionId }).catch(() => postOS(sessionId, kind, label, title))
        : postOS(sessionId, kind, label, title),
    );
    return;
  }
  // Same order as the card: the verb first, because *what is wanted* is the
  // one thing not on screen anywhere else. The session title follows as the
  // body — a banner lands in a stack beside every other app's, so it has to
  // say which session, where the card can lean on the sidebar rail for that.
  postOS(sessionId, kind, label, title);
};

/// Tell the reader about something that happened in a session, on exactly one
/// channel, chosen by where they are. Returns whether they were already looking
/// at it — the one case nothing is raised, since the transcript itself is the
/// notification.
///
/// Shared by every announcement rather than repeated per event: a desktop banner
/// in front of someone looking at the window is an interruption, and an in-app
/// card is invisible from another app, so the split has to be made the same way
/// everywhere or one event ends up on two channels. Away from the window, Dray
/// Island takes an ask or a finished turn while it runs and the banner stays
/// down.
///
/// Banner and card are worded apart on purpose. A desktop banner lands in a
/// stack beside every other app's, so it has to name the session or it says
/// nothing; the in-app card is the only card on screen next to a sidebar
/// already marking the row, so it needs the verb and nothing else.
const announce = (sessionId: string, kind: NoticeKind, label: string): boolean => {
  const item = announcedItem(sessionId);

  // A session in another space keeps running; it just has no channel here.
  // Both channels name the session out loud, and naming a personal one over a
  // shared screen is the thing spaces exist to stop.
  //
  // A hidden session's finish is read rather than withheld: left unread, it
  // would hold the dock badge up with no row of its own to clear it from.
  if (!canAnnounce(sessionId, kind)) return leftToParent(item, kind);

  if (!isWindowFocused()) {
    // A chat another client shows, the reader's phone say, is read there: the
    // desk should not chime about it.
    void viewedElsewhere(sessionId).then((held) => held || raiseAway(sessionId, kind, label, item?.title ?? ""));
    return false;
  }
  if (onScreen(sessionId)) return true;

  // The sound is the signal; the card is a thing to click. Fired side by side
  // rather than one from the other, so dropping either leaves the other
  // working.
  void viewedElsewhere(sessionId).then((held) => held || playNotification());

  // A crew strip draws its own card, so an ask raised for a session the crew is
  // showing is already in front of the reader and gets the sound alone — and
  // this is asked separately because `onScreen` cannot answer it yet: a crew
  // child joins that set through `row.asking`, which this very event is what
  // sets, so the reading there is one render behind the question and the
  // notice went up beside the card it duplicates, with its click dragging the
  // main column onto a child already on screen.
  //
  // The sound still plays, and that is not the table's "on screen" case: the
  // crew is watched out of the corner of the eye, and a card that opens itself
  // in a column the reader is not reading is a change with nothing to say it
  // happened. The card is what is withheld — there is nothing for a click to
  // go to that is not already there.
  //
  // The kind is load-bearing. A *completion* opens no row — the strip's title
  // turns green and the turn itself stays unread — so that one still announces.
  if (kind === "asking" && crewSeenRef.current.has(sessionId)) return true;

  pushNotice({ sessionId, kind, label });
  return false;
};

// Reading requires *looking*, which an unfocused window rules out however
// selected the session is. So the completion below only counts as read when the
// app has focus, and this covers the other half: the reader coming back to a
// window that finished while they were away.
useEffect(
  () =>
    onFocusChange((focused) => {
      if (!focused) return;
      const shown = [selectedSessionIdRef.current, ...onScreenRef.current];
      for (const sessionId of shown) {
        if (sessionId === keptUnreadRef.current) continue;
        if (sessionId && statusOf(sessionId) === "completed") {
          markSessionRead(sessionId);
        }
      }
    }),
  [],
);

/// Takes a session's queue whole, as the server holds it. A row already drawn
/// keeps its attachments; one queued elsewhere has its own read here.
const applyQueue = async (sessionId: string, queued: QueuedMessage[]) => {
  const n = (queueReadRef.current[sessionId] ?? 0) + 1;
  queueReadRef.current[sessionId] = n;
  const seen = (queueSeenRef.current[sessionId] ?? []).filter((id) => !queued.some((m) => m.id === id));
  queueSeenRef.current[sessionId] = [...seen, ...queued.map((m) => m.id)].slice(-QUEUE_SEEN_MAX);
  const held = queuedRef.current[sessionId] ?? [];
  const paths = queued
    .filter((m) => !held.some((q) => q.message.id === m.id))
    .flatMap((m) => m.attachmentPaths);
  const server = serverOfSession(sessionId);
  const read = paths.length
    ? await invoke<Attachment[]>("read_attachments", { paths }, server).catch(() => [])
    : [];
  if (queueReadRef.current[sessionId] !== n) return;
  setQueuedBySession((prev) => {
    const cur = prev[sessionId] ?? [];
    if (!queued.length) {
      if (!cur.length) return prev;
      const { [sessionId]: _, ...rest } = prev;
      return rest;
    }
    return { ...prev, [sessionId]: queueRows(cur, queued, read, server) };
  });
};

useEffect(() => {
  const listenerPromise = listen<QueueChangedEvent>("queue_changed", ({ payload, server }) => {
    if (server === LOCAL) localResyncRef.current?.queued.add(payload.sessionId);
    noteSession(payload.sessionId, server);
    void applyQueue(payload.sessionId, payload.queued);
  });
  return () => {
    listenerPromise.then((unlisten) => unlisten());
  };
}, []);

useEffect(() => {
  const listenerPromise = listen<SessionStatusEvent>("session_status", (event) => {
    const { sessionId, status, modified } = event.payload;
    // Its child dying is the last thing a deleted session says.
    if (deletedRef.current.has(sessionId)) return;
    serverStatusRef.current[sessionId] = status;

    // Only completion moves this, and the sidebar sorts by it — so a session
    // finishing in the background rises to the top the moment it does, rather
    // than sitting wherever its last send left it until the next refetch.
    // Applied before the read branch below, which returns.
    if (modified) {
      patchIndex(sessionId, (i) => ({ ...i, modified }));
    }

    // Whatever ended the turn — a result, an interrupt, a dead child — the
    // agent is no longer waiting on anything. The backend's status machine is
    // the one signal that covers every one of those exits, so the wait is
    // cleared from here rather than from each of them.
    if (status !== "in_progress") {
      setWorking(sessionId, () => null);
      retireStreamingBlock(sessionId);
      // A request can only be answered by the child that asked, so one still
      // open when the turn ends is stranded rather than pending — see the
      // stranded-request note in CLAUDE.md. Dropping it here is what stops the
      // sidebar marking a dead session as waiting on the reader forever.
      //
      // Unless the child still holds a background task: the turn ends on its
      // `result` now, and a background subagent can be the one asking.
      if (!tasksBySessionRef.current[sessionId]?.length) {
        setAsksBySession((prev) => (prev[sessionId]?.length ? { ...prev, [sessionId]: [] } : prev));
      }
    }

    // Finishing in front of the reader is read the moment it does; everything
    // else is announced.
    if (status === "completed" && announce(sessionId, "completed", "Done")) {
      markSessionRead(sessionId, true);
      return;
    }

    if (status === "in_progress" && statusOf(sessionId) === "completed") {
      setUnreadWorking((prev) => (prev.has(sessionId) ? prev : new Set(prev).add(sessionId)));
    }
    setStatusBySession((prev) => withEntry(prev, sessionId, status));
  });

  return () => {
    listenerPromise.then((unlisten) => unlisten());
  };
}, []);

useEffect(() => {
  const listenerPromise = listen<SessionServingEvent>("session_serving", ({ payload }) => {
    const { sessionId, ports } = payload;
    setServingBySession(({ [sessionId]: _, ...rest }) => (ports.length ? { ...rest, [sessionId]: ports } : rest));
  });
  return () => {
    listenerPromise.then((unlisten) => unlisten());
  };
}, []);

// A session created by something other than the composer — an agent calling the
// `dray` CLI, which reaches the backend over its own socket. The row has to
// appear without a refetch, the way a composer-created one does.
//
// The index item alone, never a `SessionSnapshot`: `agent_event` writes into
// sessions this hook already holds and drops events for ids it doesn't, so a
// snapshot here would start a transcript in memory that later events could miss.
// Left as an index item, `handleSelectSessionIndexItem` loads it whole from disk
// on first open — and `session_status` and `session_title` still land, since
// both write by id into maps the sidebar reads rather than into `sessions`.
//
// Deliberately not selected. The user is mid-conversation in the session that
// spawned this one; yanking them out of it is the opposite of what fanning work
// out is for.
useEffect(() => {
  const listenerPromise = listen<SessionIndexItem>("session_created", (event) => {
    const item = event.payload;
    noteWrite(item.sessionId);
    moveActive((rows) => withChanged(rows, item));
    // A new session is never archived, so it belongs to the active list only.
    if (showArchivedRef.current) return;

    setSessionIndexItems((prev) =>
      prev.some((i) => i.sessionId === item.sessionId)
        ? patchRow(prev, item.sessionId, () => item)
        : [...prev, item],
    );
  });

  return () => {
    listenerPromise.then((unlisten) => unlisten());
  };
}, []);

// An import attached projects (#2294): merged without moving the composer's pick.
useEffect(() => {
  const listenerPromise = listen<Project[]>("projects_changed", ({ payload, server }) => {
    setProjects((prev) => mergeFrom(prev, server, payload, pathOfProject));
  });
  return () => {
    listenerPromise.then((unlisten) => unlisten());
  };
}, []);

// Another client deleted a session: a phone's row menu, or `dray`.
const forgetDeletedRef = useRef(forgetDeleted);
forgetDeletedRef.current = forgetDeleted;
useEffect(() => {
  const listenerPromise = listen<SessionDeletedEvent>("session_deleted", ({ payload }) => {
    forgetDeletedRef.current(payload.sessionId);
  });
  return () => {
    listenerPromise.then((unlisten) => unlisten());
  };
}, []);

/// A phone's Mark unread arrives as the entry, never as `session_status`,
/// which reads `completed` as a turn finishing and announces it. Only the read
/// mark's own move is taken: a turn's status still comes from `session_status`.
const followReadMarkRef = useRef((_: SessionIndexItem) => {});
followReadMarkRef.current = ({ sessionId, status }: SessionIndexItem) => {
  const now = statusOf(sessionId);
  if ((now === "idle" && status === "completed") || (now === "completed" && status === "idle")) {
    setStatusBySession((prev) => withEntry(prev, sessionId, status));
  }
};

// `dray session settle`, `unsettle`, `set-aside` and their undoing, which reach
// Rust over the orchestration socket, so the sidebar hears of them only here.
const applyIndexItemRef = useRef(applyIndexItem);
applyIndexItemRef.current = applyIndexItem;
const reportWorktreeFailureRef = useRef(reportWorktreeFailure);
reportWorktreeFailureRef.current = reportWorktreeFailure;
useEffect(() => {
  const listenerPromise = listen<SessionIndexItem>("session_changed", (event) => {
    applyIndexItemRef.current(event.payload);
    followReadMarkRef.current(event.payload);
  });
  // A held flag written once its server came back: the row as that server
  // answered, in case its own `session_changed` is still on the way.
  // A held settle's worktree removal that failed says so as the app's own does.
  const unlanded = onLanded(({ item, worktreeError }) => {
    applyIndexItemRef.current(item);
    if (worktreeError) reportWorktreeFailureRef.current(item.sessionId, item.title, worktreeError);
  });

  return () => {
    unlanded();
    listenerPromise.then((unlisten) => unlisten());
  };
}, []);

// `dray session model` moved a session's pick from outside the composer. An
// unsent pick held for it here would carry the old model back out on the next
// send, so it goes, and a composer showing the session takes the new one. Its
// own event because only this write may override the reader's pick: a
// `session_changed` row can lag a send the composer already made.
const followModelPickRef = useRef((_: SessionIndexItem) => {});
followModelPickRef.current = (item: SessionIndexItem) => {
  modelMoves.current.set(item.sessionId, (modelMoves.current.get(item.sessionId) ?? 0) + 1);
  const pick = unsentPicks.current.get(item.sessionId);
  if (pick) {
    const { harness: _harness, model: _model, effort: _effort, efforts: _efforts, ...rest } = pick;
    unsentPicks.current.set(item.sessionId, rest);
  }
  if (item.sessionId === selectedSessionIdRef.current) restoreSessionControls(item);
};
useEffect(() => {
  const listenerPromise = listen<SessionIndexItem>("session_model_changed", (event) => {
    followModelPickRef.current(event.payload);
  });
  return () => {
    listenerPromise.then((unlisten) => unlisten());
  };
}, []);

// An Edit bot stance change records the pick on the chat's index entry. Sync
// the composer's own pick to it, or that chat's next send carries the old
// stance back and quietly undoes the edit. Its own event for the same reason
// `session_model_changed` has one: a `session_changed` row can lag a send.
const followPermissionRef = useRef((_: SessionIndexItem) => {});
followPermissionRef.current = (item: SessionIndexItem) => {
  const pick = unsentPicks.current.get(item.sessionId);
  if (pick?.permissionMode !== undefined) {
    const { permissionMode: _permissionMode, ...rest } = pick;
    unsentPicks.current.set(item.sessionId, rest);
  }
  if (item.sessionId === selectedSessionIdRef.current) {
    setPermissionModeState(item.permissionMode);
  }
};
useEffect(() => {
  const listenerPromise = listen<SessionIndexItem>("bot_permission_changed", (event) => {
    followPermissionRef.current(event.payload);
  });
  return () => {
    listenerPromise.then((unlisten) => unlisten());
  };
}, []);

// `dray issue link` or `dray issue unlink`, which reach Rust over the
// orchestration socket without this hook asking for anything — so the Issue tab
// used to wait on the next send's `SendOutcome.issues`, a reselect or a restart
// (#256). The whole list rides the event, so `applyIssues` is the same merge
// those already take, and the tab hides itself once the last link goes.
useEffect(() => {
  const listenerPromise = listen<IssuesChangedEvent>("issues_changed", (event) => {
    applyIssues(event.payload.sessionId, event.payload.issues);
  });

  return () => {
    listenerPromise.then((unlisten) => unlisten());
  };
}, []);

// The backend generates a title a few seconds after a session starts and writes
// it to the index itself, so this only mirrors what's already on disk. Its own
// listener rather than a branch in `agent_event`: nothing here came from the
// agent, and it must not land in the session's event list.
useEffect(() => {
  const listenerPromise = listen<SessionTitleEvent>("session_title", (event) => {
    const { sessionId, title, titleLocked } = event.payload;
    heardTitles.set(sessionId, event.payload);
    // A generated title can arrive after the rename that locked the row out of
    // order, so an unlocked one never lands on a locked row.
    const takes = (s: { sessionId: string; titleLocked: boolean }) =>
      s.sessionId === sessionId && (titleLocked || !s.titleLocked);

    patchIndex(sessionId, (i) => (takes(i) ? { ...i, title, titleLocked } : i));
    setSessions((prev) =>
      prev.map((s) => (takes(s) ? { ...s, title, titleLocked } : s)),
    );
  });

  return () => {
    listenerPromise.then((unlisten) => unlisten());
  };
}, []);

// A model list that has just learned something the composer is drawing wrong.
//
// fx is the one harness that emits it, and the one that has to: the effort
// ladder is per *model*, and until a session runs on one nothing can say which
// levels it takes — so the picker draws a guess by provider, offers effort on a
// model that does no reasoning, and fx refuses it. The session's own
// `configOptions` settle it, and this is how that answer reaches the menu
// instead of waiting on a harness switch or a restart. Only fired when the
// answer is news, so an ordinary send costs nothing.
useEffect(() => {
  const listenerPromise = listen("models_changed", () => reloadModels());
  return () => {
    listenerPromise.then((unlisten) => unlisten());
  };
}, []);

// A brand-new session has no id until its first send, so nothing can be in flight.
// The live map wins over the index item: it's the one the backend pushes to.
const selectedStatus: SessionStatus = selectedSessionId
  ? statusBySession[selectedSessionId]
    ?? knownRows.find((i) => i.sessionId === selectedSessionId)?.status
    ?? "idle"
  : "idle";
const busy = selectedStatus === "in_progress";

// The sessions standing still behind a card the reader has to answer. A set
// rather than the id lists themselves: the sidebar only asks whether a row is
// waiting, and passing the lists would re-render every row on each request.
const allAsks = useMemo(() => {
  const merged: Record<string, string[]> = { ...asksBySession };
  for (const [id, ids] of Object.entries(secretAsks)) merged[id] = [...(merged[id] ?? []), ...ids];
  return merged;
}, [asksBySession, secretAsks]);
const askingSessions = useMemo(
  () =>
    new Set(
      Object.entries(allAsks)
        .filter(([, ids]) => ids.length > 0)
        .map(([sessionId]) => sessionId),
    ),
  [allAsks],
);

// The dock badge counts the same rows the rail marks, so it lives beside the
// two maps that decide them rather than in `App`.
useDockBadge(statusBySession, allAsks, sessionIndexItems);

// Prompts typed into the running turn and not yet handed to the CLI. Not gated
// on `busy` like the live state below: a queue only exists while a turn runs,
// and the flush that empties it is the thing that clears these.
const queuedMessages = selectedSessionId ? queuedBySession[selectedSessionId] ?? [] : [];

// Not gated on `busy`, unlike the two around it: a task outlives the turn that
// spawned it, and that is the whole point of the set having its own indicator.
const backgroundTasks: BackgroundTask[] = useMemo(
  () => (selectedSessionId ? tasksBySession[selectedSessionId] ?? [] : []),
  [tasksBySession, selectedSessionId],
);
// The join the transcript uses to keep a task's spawning call pending after
// the turn ends. One set per session, memoised together so every pane's
// transcript memo holds while nothing changed.
const liveTaskIdsBySession = useMemo(
  () =>
    Object.fromEntries(
      Object.entries(tasksBySession).map(([id, tasks]) => [
        id,
        new Set(tasks.map((t) => t.taskId)),
      ]),
    ) as Record<string, Set<string>>,
  [tasksBySession],
);
const liveTaskIds = liveTaskIdsBySession[selectedSessionId ?? ""] ?? NO_TASKS;

/// The live state one split pane draws — what the selected session's own
/// fields above answer, for any loaded session.
const paneState = (sessionId: string): PaneState => {
  const session = sessions.find((s) => s.sessionId === sessionId) ?? null;
  const status =
    statusBySession[sessionId]
    ?? knownRows.find((i) => i.sessionId === sessionId)?.status
    ?? "idle";
  const paneBusy = status === "in_progress";
  return {
    session,
    busy: paneBusy,
    working: paneBusy ? workingRef.current[sessionId] ?? null : null,
    backgroundTaskCount: tasksBySession[sessionId]?.length ?? 0,
    liveTaskIds: liveTaskIdsBySession[sessionId] ?? NO_TASKS,
    compacting: compactingOf(session, paneBusy),
    apiRetry: apiRetryOf(session, paneBusy),
    queuedMessages: queuedBySession[sessionId] ?? [],
  };
};

// The rows as drawn: a flag held for a server that is down sits over its row.
const heldFlags = useHeldFlags();
const shownIndexItems = useMemo(() => overlayHeld(sessionIndexItems, heldFlags), [sessionIndexItems, heldFlags]);
const activeItems = useMemo(() => overlayHeld(activeRows, heldFlags), [activeRows, heldFlags]);
const knownItems = useMemo(() => overlayHeld(knownRows, heldFlags), [knownRows, heldFlags]);

// What the harness said about fast mode on the newest turn — drawn beside the
// switch, never folded back into the composer's pick. `fast` is what was asked
// for; this is what the CLI did with it, and the two disagreeing is the whole
// point of drawing it.
const fastNote = fastNotice(selectedSession?.events ?? []);

// How full the model's context is. Derived from the log rather than tracked,
// because both things that move it are already persisted there — a turn's own
// occupancy, and what a compaction left behind.
//
// The two counts are collected independently because they arrive on different
// events: a compaction reports what it kept but not how large the window is,
// and the turn before it does the reverse. Not gated on `busy` like the two
// above — occupancy is a fact about the conversation, not about a live run, so
// a settled session's last reading is still the right one.
const contextUsage: { used: number; max: number } | null = (() => {
  if (!selectedSession) return null;

  let used: number | null = null;
  let usedSettled = false;
  let max: number | null = null;
  const events = selectedSession.events;

  for (let i = events.length - 1; i >= 0 && !(usedSettled && max !== null); i--) {
    const p = events[i].payload;

    if (p.type === "context_compacted") {
      // Settles `used` whether or not it carried a count. Everything before it
      // left the window, so an earlier turn's figure isn't a fallback here —
      // it's the wrong answer, and a high one. An aborted one left nothing.
      if (!usedSettled && !p.aborted) {
        used = p.postTokens;
        usedSettled = true;
      }
    } else if (p.type === "turn_completed" && p.usage?.contextWindow) {
      const w = p.usage.contextWindow;
      if (!usedSettled) {
        used = w.usedTokens;
        usedSettled = true;
      }
      max ??= w.maxTokens;
    }
  }

  return used !== null && max !== null ? { used, max } : null;
})();

return {harness, setHarness, sessions, selectedSessionId, selectedSession, knownRow, sessionIndexItems: shownIndexItems, activeItems, knownItems, statusBySession, unreadWorking, askingSessions, archivedShown, archivedRequested: showArchived, setShowArchived, models, modelName, refreshModels, reloadModels, seedFxModels, loadingModels, modelId, effort, fast, setFast, fastNote, permissionMode, projects: orderedProjects, projectPath, branches, branch, useWorktree, worktreeBranch, setWorktreeBranch, refreshBranches, busy, backgroundTasks, liveTaskIds, tasksBySession, servingBySession, contextUsage, error, setError, handleModelChange, setPermissionMode, handleAttachProject, handleSelectProject, handleRemoveProject, setProjectSpace, setProjectRunsOn, moveProject, retagSpace, canAnnounce, handleSelectBranch, pendingBranch: pendingSwitch?.branch ?? null, confirmBranchSwitch, cancelBranchSwitch, setUseWorktree, handleSendMsg, handleInterrupt, handleStopTask, queuedMessages, handleCancelQueued, handleRespondPermission, handleAnswerQuestions, handleSelectSessionIndexItem, handleNewSession, handleNewBotSession, restoreDraftControls, markSessionUnread, setSessionFlags, forkSession, unlinkIssue, detachSession, attachSession, deleteSession, removeWorktree, ensureLoaded, prefetchTranscript, setNeighbours, dropNeighbours, setOnScreen, setCrewSeen, paneState, indexSide, navGen, activeServer, botServer, setBotServer};

}