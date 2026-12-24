import { lazy, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";

import { invoke, listen, LOCAL, qualify, serverOfPath, serverOfSession, type ServerId } from "@/lib/transport";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { CircleDashed } from "lucide-react";
import PrStateIcon from "@/components/PrStateIcon";


import "./App.css";
import Chat from "@/components/Chat";
import ChatInput from "@/components/ChatInput";
import DiffWorkerPool from "@/components/DiffWorkerPool";
import { HolidayBackdrop, HolidayFoot, HolidayWordmark } from "@/components/Holiday";
import NoticeStack from "@/components/NoticeStack";
import BreakOverlay from "@/components/BreakOverlay";
import { useBreakDue } from "@/lib/breaks";
import { askToFixConflicts } from "@/lib/fixConflicts";
import LinkDialog from "@/components/chat/LinkDialog";
import QuitDialog from "@/components/QuitDialog";
import type { SettingsTab } from "@/lib/settingsTabs";
import WorktreeDialog, { type WorktreePrompt } from "@/components/WorktreeDialog";
import { useInstallWithServers } from "@/components/ServerUpdateDialog";
import MorePanel from "@/components/MorePanel";
import PlanPanel from "@/components/PlanPanel";

// Nothing here is on first paint, so each is its own chunk, fetched the first
// time its view opens (`MountOnce`) rather than parsed on every launch.
const ChangesPanel = lazy(() => import("@/components/ChangesPanel"));
const ChangesView = lazy(() => import("@/components/changes/ChangesView"));
const FilesView = lazy(() => import("@/components/files/FilesView"));
const TerminalView = lazy(() => import("@/components/TerminalPane"));
const DocsPanel = lazy(() => import("@/components/DocsPanel"));
const SettingsPage = lazy(() => import("@/components/SettingsPage"));
const IssuePanel = lazy(() => import("@/components/IssuePanel"));
const IssuesView = lazy(() => import("@/components/IssuesView"));
const PullsView = lazy(() => import("@/components/PullsView"));
const PullDetail = lazy(() => import("@/components/PullDetail"));
const PrPanel = lazy(() => import("@/components/PrPanel"));
const BrowserPane = lazy(() => import("@/components/browser/BrowserPane"));
import {
  activateTab,
  clearOpenError,
  closeTab,
  describePick,
  recordedTab,
  navigate,
  openInBrowser,
  reachableUrl,
  setPendingTab,
  trackBrowserOpen,
  closeBlankTab,
  useBlankTabs,
  setPickHandler,
  useBrowserTabs,
  usePendingTab,
  fileSessionSpaces,
  renameSpaceProfile,
} from "@/lib/browser";
import { openLink, setLinkOpener } from "@/lib/openLink";
import { repoChanged } from "@/lib/prSync";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useChanges } from "@/hooks/useChanges";
import { useHolidayDays } from "@/hooks/useHoliday";
import { setTranscriptPrefetch } from "@/hooks/useHoverPrefetch";
import { keptPrMark, knownRepo, knownSlug, readPrMentionKey, subscribePrMentionKey, usePrMarks } from "@/hooks/usePrMarks";
import { usePrReady } from "@/hooks/usePrReady";
import { useAutoMergeCards } from "@/hooks/useAutoMergeCards";
import { useWorkStatus } from "@/hooks/useWorkStatus";
import HandoffRow from "@/components/composer/HandoffRow";
import { trackFeature } from "@/lib/analytics";
import { handoffActions } from "@/lib/handoff";
import { usePrDetail } from "@/hooks/usePrDetail";
import { prTabVisible, usePullRequest } from "@/hooks/usePullRequest";
import RightPanel, {
  MountOnce,
  PANEL_MIN,
  PanelActions,
  PanelToggle,
  TabBody,
  tabOrder,
  type PanelSide,
  type PanelTab,
} from "@/components/RightPanel";
import {
  CHAT_MIN,
  useChatColumnFloor,
  usePaneWidth,
  useViewportWidth,
} from "@/components/ResizeHandle";
import Sidebar, {
  SIDEBAR_MIN,
  SIDEBAR_RAIL,
  SEARCH_INPUT_ID,
  SettingsButton,
  SidebarToggle,
  useStaleCount,
  SpaceSwitcher,
  filterSessions,
  placeDrafts,
  sessionUnits,
  sortSessions,
} from "@/components/Sidebar";
import { useChord } from "@/hooks/useShortcuts";
import { type Chord, formatChords } from "@/lib/shortcuts";
import Crew, { CREW_BESIDE, CREW_STACK_WITH_PANEL_W, CREW_W } from "@/components/Crew";
import TasksPanel, { taskCounts } from "@/components/TasksPanel";
import BotRuns from "@/components/BotRuns";
import StalledTasks from "@/components/chat/StalledTasks";
import Subtasks from "@/components/chat/Subtasks";
import { MergeCardHostContext, type MergeCardHost } from "@/components/chat/MergeCard";
import { cardRepos } from "@/lib/mergeCard";
import BotWelcome from "@/components/chat/BotWelcome";
import { type DrayBotAsk, onboardingThisRun, takeDrayBotAsk, useDrayBotAsk } from "@/components/onboarding/state";
import SplitView, { DragGhost, DropZone, type PaneChat } from "@/components/SplitView";
import SplitPanes, { cardOrder, SplitFile } from "@/components/SplitPanes";
import { pruneSplits, removeSplit, useLitGroup, useSplitGroups, useSplitPanes, useSplitWeight } from "@/lib/splitPanes";
import { DROP_ATTR, useSessionDrag, type DropTarget } from "@/lib/dragSession";
import {
  closePane,
  dropLabel,
  EMPTY_VIEW,
  GROUPS_KEY,
  groupName,
  members,
  groupOf,
  openBeside,
  paneOrder,
  pruneGroups,
  type SplitGroup,
} from "@/lib/groups";
import { keepValues } from "@/lib/keep";
import ComposerToolbar from "@/components/composer/ComposerToolbar";
import DictateControl from "@/components/composer/DictateControl";
import AgentBeam from "@/components/browser/AgentBeam";
import { DEVICE, HAS_DICTATION, IS_MAC, localNow } from "@/lib/platform";
import AppShell from "@/components/layout/AppShell";
import WindowControls from "@/components/layout/WindowControls";
import { offersFast } from "@/lib/fastMode";
import { lockedMidTurn } from "@/lib/liveControls";
import { nextEffort } from "@/components/composer/ModelSelector";
import { agentLabel as labelOfAgent, HARNESS_ORDER, isUnsetModel, nextHarness } from "@/lib/model";
import { cycledModels } from "@/lib/starredModels";
import ViewTabs, { closeActiveTab, ItemTab, NewTaskTabs, type ViewTab } from "@/components/layout/ViewTabs";
import { NEW_TASK_ROW, closeTerminal, unlightTerminal, useTerminalTabs } from "@/lib/terminal";
import { lightNewTaskBrowser, useNewTaskBrowser } from "@/lib/newTaskBrowser";
import ShortcutKeys from "@/components/ShortcutKeys";
import { TooltipProvider } from "@/components/ui/tooltip";
import { clearAttachments, pickAttachments, readAttachments, restoreAttachments } from "@/hooks/useAttachments";
import { useCodeTheme } from "@/hooks/useCodeTheme";
import { docsFor, filesDocKey, isDirty, refreshActiveDoc, saveActiveDoc, saveDoc, useDocs } from "@/hooks/useDocs";
import { isMarkdownPath } from "@/lib/markdown";
import {
  closeFile,
  forgetOpenFiles,
  forgetOpenFilesUnder,
  openFilesFor,
  useOpenFiles,
  type FilesScope,
} from "@/hooks/useOpenFiles";
import BotAvatar, { faceOf } from "@/components/BotAvatar";
import Orb from "@/components/Orb";
import PickTarget, { type PickOption } from "@/components/PickTarget";
import { seededAvatar } from "@/lib/botAvatar";
import { SecretPartiesContext, type SecretParties } from "@/hooks/useSecretParties";
import { useFullscreen } from "@/hooks/useFullscreen";
import { useGlass } from "@/hooks/useGlass";
import { warmHighlighter } from "@/hooks/useHighlighter";
import {
  hotkeysSuspended,
  setHotkeysSuspended,
  useDigitHotkey,
  useHotkey,
} from "@/hooks/useHotkey";
import { stepZoom } from "@/lib/zoom";
import { cycleTheme, toggleMode } from "@/hooks/useTheme";
import { useLocalStorage } from "@/hooks/useLocalStorage";
import {
  digitSlot,
  heldMods,
  jumpBadges,
  modsFor,
  registryHolder,
  sameMods,
  showJumpBadges,
} from "@/lib/digitChords";
import { dismissNotice, getNotices, pushNotice } from "@/hooks/useNotices";
import { checkChangelog, markChangelogSeen, type Announcement } from "@/lib/changelog";
import { isSettingsTab } from "@/lib/settingsTabs";
import WhatsNewCard from "@/components/WhatsNewCard";
import WhatsNewPage from "@/components/WhatsNewPage";
import StarCard from "@/components/StarCard";
import { noteMergeForStar, useStarPrompt } from "@/hooks/useStarPrompt";
import { useIntegrations } from "@/hooks/useIntegrations";
import { readIssueDetail, useSessionIssues } from "@/hooks/useIssues";
import { IssueComposer, IssueStartContext, IssueTasks, type IssueStarter } from "@/components/IssueStart";
import { sessionsAnswered, useSessions } from "@/hooks/useSessions";
import { useAgentAvailability, useMissingAgent } from "@/hooks/useAgentAvailability";
import AgentMissingNotice from "@/components/composer/AgentMissingNotice";
import ServerOfflineNotice from "@/components/composer/ServerOfflineNotice";
import BoatNotice from "@/components/composer/BoatNotice";
import { CloudFailedNotice, CloudNotice, CloudSetupNotice } from "@/components/composer/CloudNotice";
import { needsSetup, openCloudProject, useCloudAccount } from "@/lib/cloudAccount";
import BoatWarnings from "@/components/BoatWarnings";
import { boatAsleep, restoreHeld } from "@/lib/boat";
import { githubSlug, onCloud, setCloudFailure, useCloud, useCloudFailure, useCloudPicks, usePlacing } from "@/lib/cloud";
import { providerLabel, providerOf, sandboxOf, useBoatPicks, useSandboxAccounts } from "@/lib/byoBoat";
import TranscriptSkeleton from "@/components/chat/TranscriptSkeleton";
import { checkoutsOf, groupProjects, keyOfPath, lastUsedCheckout, nextCheckout } from "@/lib/projectGroups";
import { isProjectless, isScratchPath, projectTitle } from "@/lib/scratch";
import { cloudServer, serverConnected, serverName, shownOffline, useServers } from "@/lib/servers";
import { isUnknownCommand, ServerTooOld } from "@/lib/serverUpdate";
import { notePrMerged, prMergedNoted } from "@/lib/signInNudge";
import { canTagFrom } from "@/lib/sessionTag";
import { useReachableSessions } from "@/hooks/useReachableSessions";
import AgentUpdateLine from "@/components/composer/AgentUpdateLine";
import { useAgentUpdates, useAutoUpdateAgents } from "@/hooks/useAgentUpdates";
import { overwritesInPlace, turnRunningOn } from "@/lib/agentUpdates";
import LoginExpiredNotice from "@/components/composer/LoginExpiredNotice";
import AcpSignInNotice from "@/components/composer/AcpSignInNotice";
import AttachLine from "@/components/composer/AttachLine";
import { isAttachPick } from "@/lib/attachPick";
import { attachSlug, blocksClone, useRepoAccess } from "@/lib/repoAccess";
import AutoContinueNotice from "@/components/composer/AutoContinueNotice";
import type { Attachment, Bot, BotPreview, CloneProgress, Harness, IssueRef, IssueTracker, MergeMethod, PrMark, Project, SessionIndexItem, SessionSnapshot, WorktreeDisposition } from "@/types/events";
import { useSlashCommands } from "@/hooks/useSlashCommands";
import { useRecorder } from "@/hooks/useTranscription";
import { localTurnRunning, useUpdater } from "@/hooks/useUpdater";
import { appendToDraft, onDraftWrite, readDraft, replaceInDraft, writeDraft } from "@/hooks/useDraft";
import { draftKey, useDrafts } from "@/hooks/useDrafts";
import { sameIssueRef, setIssueOpener, trackerOf } from "@/lib/issue";
import { isPluginTracker, trackerPlugin } from "@/lib/trackerPlugins";
import { setCardIssueOpener } from "@/lib/issueCard";
import { issuePrompt, issueRemote, issueRepo, issueSlug, lastTaskPicks, projectForIssue, tasksForIssue, usablePicks, type IssuePicks } from "@/lib/issueStart";
import { baseFixPrompt, type BaseFix } from "@/lib/baseFix";
import { readIssueTracker, setIssueRepo, setIssueTracker } from "@/lib/issueTracker";
import { authFailedTurn } from "@/lib/auth";
import { focusComposer } from "@/lib/composerFocus";
import { askQuestions, cardQuestions, dismissQuestion, listenForQuestions, useQuestions } from "@/lib/questions";
import { clearReply, readReply, setReply } from "@/lib/replyTarget";
import { changeRange, lastToolResult, writingTurns } from "@/lib/changes";
import { useOlderWrites } from "@/hooks/useOlderWrites";
import { usePlan } from "@/lib/plan";
import { currentTodos, startsNewList, type Todo } from "@/lib/todos";
import { cliMissing, marksRepo, prBadgeCount, prRepoSlug, sessionBranch, slugKey, slugOf } from "@/lib/pr";
import { usePrSearch } from "@/hooks/usePrSearch";
import { failedReadRepo, inboxRows, pullsReads, searchedOwner, searchErrors, sessionsForPr, slugRepo, type InboxRow, type PrCheckout, type PrMachines, type PrPicks } from "@/lib/prInbox";
import type { PullsScope } from "@/components/PullsView";
import type { PeopleFilter } from "@/lib/prInbox";
import { botServerOf, holdSettle, onLanded } from "@/lib/heldFlags";
import { startOnce } from "@/lib/lostSends";
import { confirmMerge, mergeBlock, readLogin, useMergeAccess } from "@/lib/mergeAccess";
import { keptRepo } from "@/lib/serverCache";
import { botAt, botBrowser, botChat, botEntries, botOf, botSession, greetingOf, inBotTree, listenForBots, noteWorking, readPreviews, refreshBots, serverOfBot, useBots } from "@/lib/bots";
import NewBotDialog from "@/components/NewBotDialog";
import { watchBotMoves } from "@/lib/botMove";
import AgentIcon from "@/components/AgentIcon";
import ModelSelector from "@/components/composer/ModelSelector";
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
import { crewRows, crewSeen, inSidebar, kidsByParent, ownPr, withHiddenAsks, type CrewRow } from "@/lib/crew";
import type { Stall } from "@/lib/stalled";
import { useStalledTasks } from "@/hooks/useStalledTasks";
import { useLibrary } from "@/hooks/useLibrary";
import { useRoutines } from "@/hooks/useRoutines";
import {
  addPickTab,
  closePickTab,
  closePicksOn,
  closeTaskTab,
  newPickTarget,
  openTaskTab,
  pickFilesKey,
  repickTab,
  rowBotOf,
  stripOf,
  type PickTab,
  type PickTabs,
  type TaskTabs,
} from "@/lib/taskTabs";
import { panelMove } from "@/lib/sidebarAuto";
import { playCelebration, playNotification } from "@/lib/sound";
import {
  activeSpace,
  allowedInSpace,
  inSpace,
  moveSpace,
  sessionInSpace,
  sessionSpace,
  spaceNames,
  SPACE_KEY,
  SPACE_LIST_KEY,
} from "@/lib/space";
import { holdsWork, UNCHECKED, worktreeNoticeDetail } from "@/lib/worktree";
import { useEnabledAgents, useOff, usePickerAgents } from "@/hooks/useEnabledAgents";
import { isAcpHarness } from "@/lib/acpAgents";
import { useHandlers } from "@/hooks/useHandlers";
import { useHandoffConfig } from "@/hooks/useHandoffConfig";
import { buildTranscript, canOpenTab, hiddenInBotChat, opensTab, runningRuns, sessionMedia } from "@/lib/transcript";
import SubagentView from "@/components/SubagentView";
import { cn } from "@/lib/utils";
import { onUnhandledEscape } from "@/lib/escape";
import { playSwipeTick } from "@/lib/tick";

/// What a project filter reopens when the reader comes back to it.
type FilterPick = { session: string } | { bot: string } | null;

/// Commits only with its Suspense siblings, so its layout effect says the lazy
/// settings page is drawn, before paint.
function SettingsReady({ onReady }: { onReady: (ready: boolean) => void }) {
  useLayoutEffect(() => onReady(true), [onReady]);
  return null;
}

const NO_STALLS: Stall[] = [];

function App() {
  const {
    selectedSessionId,
    selectedSession,
    knownRow,
    sessions,
    sessionIndexItems,
    statusBySession,
    unreadWorking,
    askingSessions,
    archivedShown,
    archivedRequested,
    setShowArchived,
    models,
    refreshModels,
    reloadModels,
    seedFxModels,
    loadingModels,
    harness,
    setHarness,
    modelId,
    effort,
    fast,
    setFast,
    fastNote,
    permissionMode,
    projects,
    projectPath,
    branches,
    branch,
    useWorktree,
    worktreeBranch,
    setWorktreeBranch,
    refreshBranches,
    busy,
    backgroundTasks,
    liveTaskIds,
    contextUsage,
    error,
    setError,
    handleModelChange,
    setPermissionMode,
    handleAttachProject,
    handleSelectProject,
    handleRemoveProject,
    setProjectSpace,
    setProjectRunsOn,
    moveProject,
    retagSpace,
    canAnnounce,
    handleSelectBranch,
    pendingBranch,
    confirmBranchSwitch,
    cancelBranchSwitch,
    setUseWorktree,
    handleSendMsg,
    handleInterrupt,
    handleStopTask,
    queuedMessages,
    handleCancelQueued,
    handleRespondPermission,
    handleAnswerQuestions,
    handleSelectSessionIndexItem,
    navGen,
    handleNewSession,
    handleNewBotSession,
    restoreDraftControls,
    markSessionUnread,
    setSessionFlags,
    forkSession,
    unlinkIssue,
    detachSession,
    attachSession,
    deleteSession,
    removeWorktree,
    ensureLoaded,
    prefetchTranscript,
    setNeighbours,
    dropNeighbours,
    setOnScreen,
    setCrewSeen,
    paneState,
    indexSide,
    activeServer,
    botServer,
    setBotServer,
    tasksBySession,
    servingBySession,
  } = useSessions();

  // Tasks saved to start later. One is open while the new-task composer shows
  // it: its text sits under `draftKey(id)` rather than the new-task key, and
  // edits to the text and the picks save back as they happen.
  const {
    drafts,
    save: saveDraft,
    update: updateDraft,
    remove: removeDraft,
    get: getDraft,
    discardIfEmpty,
  } = useDrafts((e) => setError(String(e)));
  const [openDraftId, setOpenDraftId] = useState<string | null>(null);
  // The sidebar's third view beside active and settled, in memory only.
  const [draftsShown, setDraftsShown] = useState(false);
  // Read from the text listener, which registers once, and written ahead of
  // state on send — see `sendFromComposer`.
  const openDraftRef = useRef(openDraftId);
  openDraftRef.current = openDraftId;
  useEffect(() => {
    if (selectedSessionId) setOpenDraftId(null);
  }, [selectedSessionId]);
  const prefetchRef = useRef(prefetchTranscript);
  prefetchRef.current = prefetchTranscript;
  useEffect(() => {
    setTranscriptPrefetch((id) => prefetchRef.current(id));
    return () => setTranscriptPrefetch(null);
  }, []);
  // Dray Island opens on this session when tapped over Dray's window.
  useEffect(() => {
    void invoke("set_app_selection", { sessionId: selectedSessionId }).catch(() => {});
  }, [selectedSessionId]);
  // `dray draft rm` or `start` can take the open draft away; leave it then.
  useEffect(() => {
    if (openDraftId && !drafts.some((d) => d.id === openDraftId)) setOpenDraftId(null);
  }, [drafts, openDraftId]);
  const composerKey = selectedSessionId ?? (openDraftId ? draftKey(openDraftId) : null);
  // Esc takes the sidebar back to the active list, the way the toggles do —
  // closing the open draft with its view. Last in line for the key, so
  // anything else on screen that answers Escape keeps it.
  useEffect(
    () =>
      onUnhandledEscape(() => {
        if (draftsShown) {
          setOpenDraftId(null);
          setDraftsShown(false);
          return true;
        }
        if (archivedRequested) {
          setShowArchived(false);
          return true;
        }
        return false;
      }),
    [draftsShown, archivedRequested, setShowArchived],
  );

  useEffect(
    () =>
      onDraftWrite(() => {
        const id = openDraftRef.current;
        if (id) updateDraft(id, { prompt: readDraft(draftKey(id)) });
      }),
    [updateDraft],
  );
  useEffect(() => {
    if (!openDraftId || !projectPath) return;
    updateDraft(openDraftId, {
      harness,
      model: modelId,
      effort,
      permissionMode,
      fast,
      useWorktree,
      projectPath,
      base: worktreeBranch,
    });
  }, [openDraftId, harness, modelId, effort, permissionMode, fast, useWorktree, projectPath, worktreeBranch, updateDraft]);

  // A draft emptied and then left says nothing, so it goes rather than sitting
  // in the list as an empty row. Every way out lands here, since each one
  // moves `openDraftId`.
  const leftDraft = useRef(openDraftId);
  useEffect(() => {
    const left = leftDraft.current;
    leftDraft.current = openDraftId;
    if (left && left !== openDraftId) discardIfEmpty(left);
  }, [openDraftId, discardIfEmpty]);

  /// The composer's send. On an open draft the draft is closed *before* the
  /// send, since the composer clears its text straight after handing it over
  /// and that clear would otherwise be saved as the draft's prompt. It goes
  /// once a session exists, and comes back open if none was made.
  const sendFromComposer = async (message: string, attachments: Attachment[]) => {
    // A new task in a project other than the filtered one would land outside
    // the list it was started from, so the filter follows it. All Projects
    // already shows it and stays.
    if (
      !selectedSessionId &&
      projectFilter &&
      projectPath &&
      !sameProject(projectPath, projectFilter) &&
      spaceProjects.some((p) => p.path === projectPath)
    ) {
      filterSelection.current[projectFilter] = null;
      filterGen.current++;
      setProjectFilter(projectPath);
    } else if (!selectedSessionId && projectFilter && isProjectless(projectPath)) {
      filterSelection.current[projectFilter] = null;
      filterGen.current++;
      setProjectFilter(null);
    }
    const id = openDraftRef.current;
    if (!id || selectedSessionId) {
      // Taken with the text, and put back with it if the send fails.
      const reply = readReply(selectedSessionId);
      clearReply(selectedSessionId);
      const sending = handleSendMsg(message, attachments, null, reply);
      const nav = navGen.current;
      // The composer cleared both on handing them over, and a failed upload
      // is no reason to type the message or pick the files again.
      if (!(await sending) && nav === navGen.current) {
        if (!readDraft(selectedSessionId)) writeDraft(selectedSessionId, message);
        restoreAttachments(selectedSessionId, attachments);
        if (reply && selectedSessionId && !readReply(selectedSessionId)) setReply(selectedSessionId, reply);
      }
      return;
    }
    const prompt = getDraft(id)?.prompt ?? message;
    const base = getDraft(id)?.base ?? null;
    openDraftRef.current = null;
    // A send is not leaving: an attachment-only prompt has no text, and the
    // empty-draft sweep would delete a draft whose send may yet fail.
    leftDraft.current = null;
    setOpenDraftId(null);
    const sending = handleSendMsg(message, attachments, base, null, true);
    // Taken after the send's own bump, so only a move the reader makes while
    // it is out counts as leaving.
    const nav = navGen.current;
    if (await sending) {
      removeDraft(id);
      writeDraft(draftKey(id), "");
    } else if (nav === navGen.current) {
      // The composer cleared both on handing them over.
      writeDraft(draftKey(id), prompt);
      restoreAttachments(draftKey(id), attachments);
      setOpenDraftId(id);
    }
  };

  /// Sends what a failed cloud step left in the composer, as Enter would.
  const retryCloud = () => {
    const text = readDraft(composerKey).trim();
    const attachments = readAttachments(composerKey);
    setCloudFailure(null);
    if (!text && !attachments.length) return;
    writeDraft(composerKey, "");
    clearAttachments(composerKey);
    void sendFromComposer(text, attachments);
  };

  // ⌘S inside a draft has nothing to do, so the "Changes auto-saved" hint
  // lights up for a moment to say why.
  const [draftNudge, setDraftNudge] = useState(false);
  const nudgeTimer = useRef<ReturnType<typeof setTimeout>>(undefined);

  /// ⌘S on any composer: its text and picks become a draft in the sidebar, and
  /// the composer empties for the next task. From a session the draft is a new
  /// task on that session's settings — the picks already mirror it — started
  /// from the default branch like any other, never from the session's work.
  const saveAsDraft = async () => {
    if (openDraftId) {
      setDraftNudge(true);
      clearTimeout(nudgeTimer.current);
      nudgeTimer.current = setTimeout(() => setDraftNudge(false), 2500);
      return;
    }
    const key = selectedSessionId;
    const source = key ? sessionIndexItems.find((i) => i.sessionId === key) : null;
    if (key && !source) return;
    const prompt = readDraft(key);
    const draftProject = source ? source.projectPath : projectPath;
    if (!draftProject || !prompt.trim()) return;
    const id = crypto.randomUUID();
    const saved = await saveDraft({
      id,
      prompt,
      projectPath: draftProject,
      harness,
      model: modelId,
      effort,
      permissionMode,
      fast,
      useWorktree: source ? !!source.worktreeName || source.worktreeRemoved : useWorktree,
      base: !source && useWorktree ? worktreeBranch : null,
      created: new Date().toISOString(),
    });
    if (!saved) return;
    // Only what was saved leaves: text typed while the write was out stays.
    const now = readDraft(key);
    writeDraft(key, now.startsWith(prompt) ? now.slice(prompt.length) : now);
    pushNotice({ sessionId: id, kind: "draft-saved", label: "Saved as draft" });
    playNotification();
  };
  const draftChord = useChord("composer.draft");

  // Whether the agent the composer is pointed at can actually be run. Null
  // while the first read is out and null when it is installed — both mean
  // there is nothing to say, so the composer sends as it always did.
  const missingAgent = useMissingAgent(harness, activeServer);
  // The open session's server, while it cannot be reached. Shown in place of
  // the error a read or send would raise, and cleared by the reconnect itself.
  const allServers = useServers();
  // A cloud machine is neither: it is Dray's own, and a send wakes it.
  const offlineServer = allServers.find(
    (s) => !!selectedSessionId && s.id === activeServer && s.status !== "connected" && !s.cloud,
  );
  // Stopped or waking, which a send can do something about, unlike offline.
  const sleepingBoat = allServers.find((s) => s.id === activeServer && boatAsleep(s) && !s.cloud);
  const placing = usePlacing();
  // A new task on a machine without the project: cloned there on send, or held
  // while that machine's GitHub can't reach the repo.
  const attachingTo = !selectedSessionId && isAttachPick(projectPath) ? projectPath : null;
  const attachName = (attachingTo && checkoutsOf(projects, attachingTo)[0]?.name) || "the project";
  const attachBlocked = blocksClone(useRepoAccess(attachingTo && serverOfPath(attachingTo), attachSlug(attachingTo)));
  const cloudFailure = useCloudFailure();
  useCloud();
  useCloudPicks();
  // A new task bound for Cloud runs wherever placement puts it, so an agent
  // missing from the picked checkout's machine says nothing about it.
  const cloudTask = !selectedSessionId && onCloud(projects, projectPath);
  useSandboxAccounts();
  useBoatPicks();
  // The same for a task bound for the reader's own Boat account.
  const boatSandbox = selectedSessionId ? null : sandboxOf(projects, projectPath);
  const boatTask = boatSandbox !== null;
  // A Cloud task in a project whose base isn't built says so first, until the
  // reader starts it anyway.
  const cloudAccount = useCloudAccount(cloudTask);
  const [bareCloudOk, setBareCloudOk] = useState<string | null>(null);
  const cloudSlug = cloudTask ? githubSlug(projects.find((p) => p.path === projectPath)?.remote) : null;
  const unbuiltOrg = cloudSlug && cloudSlug !== bareCloudOk ? needsSetup(cloudAccount.orgs, cloudSlug) : null;
  const cloudUnbuilt = unbuiltOrg ? cloudSlug : null;
  useEffect(restoreHeld, []);
  // A turn or a background task on that server, which auto-extend keeps alive.
  // Read off the live maps, which hold every session whatever the sidebar
  // shows: the index list is one side of the archived split at a time. Its own
  // status counts only where no live one has arrived yet, since a turn ending
  // moves the live map and leaves the list's copy saying in progress.
  const boatBusy = useCallback(
    (server: string) => {
      const here = (id: string) => serverOfSession(id) === server;
      return (
        Object.entries(statusBySession).some(([id, s]) => s === "in_progress" && here(id)) ||
        Object.entries(tasksBySession).some(([id, tasks]) => tasks.length > 0 && here(id)) ||
        sessionIndexItems.some(
          (i) => !(i.sessionId in statusBySession) && i.status === "in_progress" && serverOfPath(i.cwd) === server,
        )
      );
    },
    [sessionIndexItems, statusBySession, tasksBySession],
  );
  // Only pi and fx, whose update overwrites files a child reads. The other three
  // install beside the running binary, and an update can land at any moment, so
  // holding Send for them blocks the reader to save one old-version session.
  // Keyed on the running update alone, never on the update list, which a
  // check landing mid-update may already have cleared.
  const agentUpdates = useAgentUpdates();
  const agentLabel = useAgentAvailability(activeServer)?.find((a) => a.harness === harness)?.label ?? harness;
  const sendHeld =
    agentUpdates.running === harness &&
    activeServer === LOCAL &&
    overwritesInPlace(harness)
      ? `Updating ${agentLabel}. Send once it finishes.`
      : null;
  // A new CLI version can ship new models, and every list but Claude's table is
  // cached for the life of the process.
  const updatedHarness = agentUpdates.done;
  useEffect(() => {
    if (updatedHarness) refreshModels();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- fires on a landed update alone
  }, [updatedHarness]);

  // The turn that died for want of a login, and whether the reader has already
  // been handed the cure for that one. Held by event id rather than by session:
  // a second failure mints a new id, so the notice comes back on its own
  // without anything having to clear a flag.
  const authTurn = useMemo(
    () => authFailedTurn(selectedSession?.events ?? []),
    [selectedSession?.events],
  );
  const [loginHandled, setLoginHandled] = useState<string | null>(null);
  // `useAgentAvailability` rather than `useMissingAgent`: that one answers only
  // for a CLI that is absent, and this agent's CLI ran well enough to report
  // being logged out.
  const agents = useAgentAvailability(activeServer);
  const loggedOutAgent =
    authTurn && authTurn !== loginHandled
      ? (agents?.find((agent) => agent.harness === harness) ?? null)
      : null;
  // An added agent says it needs signing in on this machine before any turn
  // could fail, as pi ACP does opening a session. Held per machine and agent.
  const acpSignedOut = isAcpHarness(harness)
    ? (agents?.find((agent) => agent.harness === harness && agent.acp?.signedOut) ?? null)
    : null;
  const acpKey = acpSignedOut ? `${activeServer}:${harness}` : null;
  const [acpHandled, setAcpHandled] = useState<string | null>(null);
  const acpSignIn =
    loggedOutAgent && isAcpHarness(loggedOutAgent.harness)
      ? loggedOutAgent
      : acpKey !== acpHandled
        ? acpSignedOut
        : null;

  const [collapsed, setCollapsed] = useLocalStorage("ade.sidebarCollapsed", false);
  // The Browser view takes the right pane with it and gives it back on the way
  // out, since a page is somebody else's content and wants the width. The
  // sidebar is never taken: pages are tabs of the titlebar now, flipped as
  // often as any other, and a sidebar that came and went with them jumped.
  const [autoHidePanel, setAutoHidePanel] = useLocalStorage("ade.autoHidePanelInBrowser", true);
  // Owned here for the same reason: `RightPanel`, the shell and the settings
  // row all read it.
  const [panelSide, setPanelSide] = useLocalStorage<PanelSide>("ade.panelSide", "right");
  // The sidebar's scope, not the composer's: `projectPath` decides where a new
  // session runs, and switching what you're *looking at* must not quietly move
  // where the next prompt would land.
  const [projectFilter, setProjectFilter] = useLocalStorage<string | null>(
    "ade.projectFilter",
    null,
  );
  // The wider scope the filter sits inside: a space is a tag on a project, so
  // this narrows the project list itself and everything reading it follows.
  // Stored under the key `announce` reads, since notifications answer to the
  // same scope and there is only one right answer to which space is up.
  const [storedSpace, setStoredSpace] = useLocalStorage<string | null>(SPACE_KEY, null);
  // Spaces the reader has made but not yet filled. Membership is the tag on the
  // project, so this list only has to carry the ones no project names yet —
  // `spaceNames` reads the two as one set.
  const [declaredSpaces, setDeclaredSpaces] = useLocalStorage<string[]>(
    SPACE_LIST_KEY,
    [],
  );
  const spaces = useMemo(
    () => spaceNames(projects, declaredSpaces),
    [projects, declaredSpaces],
  );
  // Derived rather than corrected in place: a space that was removed takes its
  // stored name with it, and rewriting that from a render would be a write
  // nobody asked for.
  const space = activeSpace(projects, storedSpace, declaredSpaces);
  const spaceProjects = useMemo(() => inSpace(projects, space), [projects, space]);
  const sameProject = (a: string, b: string) => a === b || keyOfPath(projects, a) === keyOfPath(projects, b);
  /// Points the composer at a project, on the machine it last ran on.
  const selectLastUsed = (path: string) => {
    const checkouts = checkoutsOf(spaceProjects, path);
    handleSelectProject(checkouts.length ? lastUsedCheckout(checkouts).path : path);
  };
  const {
    status: updateStatus,
    manual: updateManual,
    install: installAppUpdate,
    checkNow: checkForUpdates,
    channel: updateChannel,
    setChannel: setUpdateChannel,
  } = useUpdater();
  const { request: installUpdate, dialog: serverUpdateDialog } = useInstallWithServers(updateChannel, installAppUpdate);

  // Any session mid-turn on This Mac, not just the open one: the install
  // relaunches the app, so a local child is one this could kill mid-turn.
  const anyRunning = localTurnRunning(statusBySession);

  const [selectedSubagentId, setSelectedSubagentId] = useState<string | null>(null);
  // Subagents open as tabs in a session's row, by the spawning call's id, and
  // the one lit in each. The title is kept from the open, since a transcript
  // evicted and loaded again has no run to name it for a moment. In memory,
  // like `viewTabs`.
  const [subagentTabs, setSubagentTabs] = useState<Record<string, { id: string; title: string }[]>>({});
  const [subagentLit, setSubagentLit] = useState<Record<string, string>>({});

  // Per session and not persisted: which view you were last on is working
  // context for one session rather than a standing preference, and reopening
  // the app onto a repo view for every session would be wrong more often than
  // right.
  const [viewTabs, setViewTabs] = useState<Record<string, ViewTab>>({});
  // A bot's tasks open as tabs in its row, and the bot a task tab was last
  // picked from — see `stripOf`. Both by bot id. In memory, like `viewTabs`.
  const [taskTabs, setTaskTabs] = useState<TaskTabs>({});
  const [taskTabVia, setTaskTabVia] = useState<string | null>(null);
  // A bot's Diff and Files tabs, each on a session it picked (#892), and
  // which one is on screen while its chat's view is `pick`. By bot id, like
  // `taskTabs`; a target equal to the bot id is the bot's own folder.
  const [pickTabs, setPickTabs] = useState<PickTabs>({});
  const [pickLit, setPickLit] = useState<Record<string, string>>({});
  const pickSeen = useRef(new Map<string, SessionIndexItem>());
  const bots = useBots();
  /// A bot's current chat session: its newest, since an agent switch starts one.
  const chatOfBot = useCallback(
    (id: string) => {
      const bot = bots.find((b) => b.id === id);
      return bot && botSession(sessionIndexItems, bot)?.sessionId;
    },
    [bots, sessionIndexItems],
  );
  // Whether the issues page is what the main column is showing. Not a session
  // and not a per-session tab, so it is neither in `viewTabs` nor in the
  // selection: it is a place the reader goes and comes back from, and the
  // session they were in is still there when they do.
  // Which page covers the column in place of a session, if any. Most of `App`
  // asks only whether one does (`pageOpen`); the few places that draw a page's
  // own pane ask which.
  const [page, setPage] = useState<"issues" | "pulls" | null>(null);
  const issuesOpen = page === "issues";
  const pullsOpen = page === "pulls";
  const pageOpen = page !== null;

  /// The issues page's own refresh, so ⌘R can reach it. A ref rather than
  /// state: the page owns the read and hands its handle up, and re-rendering
  /// the whole app every time that handle is re-made would be a render per
  /// keystroke in the page's search box.
  const issuesRefreshRef = useRef<(() => void) | null>(null);

  /// The issue the pane is showing while the issues page has the column.
  ///
  /// Kept as a whole row rather than an identifier: the list already read every
  /// field a header draws, so the pane can be complete before its own detail
  /// read lands — the same bargain the session panel makes with a session's
  /// links. A *link* rather than an `Issue`, since a tag clicked in a prompt
  /// carries one of those and nothing more, and every field this holds for is
  /// on it.
  const [pickedIssue, setPickedIssue] = useState<IssueRef | null>(null);
  // The pull requests page's own state, beside the issues page's: the PR its
  // pane shows, and whether it lists this space or every one.
  const [pickedPr, setPickedPr] = useState<InboxRow | null>(null);
  // Who the page lists, and which workspace's projects: two filters that
  // compose, the first choosing where rows come from.
  // Kept across visits and launches, as the issues page keeps its repository:
  // the page is opened far more often than it is filtered.
  const [storedPeople, setPullsPeople] = useLocalStorage<PeopleFilter>("ade.pullsPeople", "involving");
  const [storedScope, setPullsScope] = useLocalStorage<PullsScope>("ade.pullsScope", "space");
  // Local storage holds whatever an older build wrote, so an unknown pick reads as the default.
  const pullsPeople: PeopleFilter = ["all", "involving", "mine", "review"].includes(storedPeople) ? storedPeople : "involving";
  const pullsScope: PullsScope = storedScope === "all" ? "all" : "space";
  // Every people filter but All lists from one GitHub search across every
  // repo; All lists the projects added to Dray, through their marks.
  const pullsSearch = pullsPeople !== "all";
  const pullsFilter = pullsPeople === "mine" ? "author" : pullsPeople === "review" ? "review_requested" : "involves";
  // The owner the "involving me" search is narrowed to, or every one.
  const [storedOwner, setPullsOwner] = useLocalStorage<string | null>("ade.pullsOwner", null);
  const pullsOwner = typeof storedOwner === "string" && storedOwner ? storedOwner : null;

  const storedViewTab: ViewTab = selectedSessionId ? viewTabs[selectedSessionId] ?? "chat" : "chat";
  const selectedBotId = botAt(bots, sessionIndexItems.find((i) => i.sessionId === selectedSessionId)?.cwd ?? "")?.id;
  const litPick =
    storedViewTab === "pick" && selectedBotId
      ? pickTabs[selectedBotId]?.find((t) => t.id === pickLit[selectedBotId])
      : undefined;
  // A pick closed while it was on screen leaves its session on Chat.
  const litSubagent =
    storedViewTab === "subagent" && selectedSessionId
      ? subagentTabs[selectedSessionId]?.find((t) => t.id === subagentLit[selectedSessionId])
      : undefined;
  const viewTab: ViewTab =
    (storedViewTab === "pick" && !litPick) || (storedViewTab === "subagent" && !litSubagent)
      ? "chat"
      : storedViewTab;

  /// The picked issue as the one-element list the panel reads.
  ///
  /// Memoized because it is an array: a fresh one each render would re-run the
  /// detail read on every keystroke in the page's search box.
  const pickedIssueRefs = useMemo(() => (pickedIssue ? [pickedIssue] : []), [pickedIssue]);

  const pickedIssueData = useSessionIssues(pickedIssueRefs, issuesOpen && !!pickedIssue);

  // Owned here rather than by any one surface: the settings row, the issues
  // page's own connect form and the composer's placeholder all read it, and a
  // hook per surface is a second answer to "are we connected" free to disagree
  // with the first.
  // An issue still open from a tracker just taken off goes with it.
  const closeIssueOf = useCallback(
    (tracker: IssueTracker) => setPickedIssue((open) => (open && trackerOf(open.identifier) === tracker ? null : open)),
    [],
  );
  const integrations = useIntegrations(true, closeIssueOf);
  // Any one is enough to draw the page and open the picker: they are
  // alternatives rather than halves of one connection, and a reader with only
  // `gh` signed in has issues to read.
  const issuesConnected = Object.values(integrations.connected).some(Boolean);

  // Not persisted: settings are opened to change something and closed again, so
  // reopening the app into them would be the app remembering the wrong half of
  // a session.
  const [settingsOpen, setSettingsOpen] = useState(false);
  // The shell hides only once the lazy page has committed (`SettingsReady`
  // shares its Suspense boundary), or a first open drew a frame of bare window.
  // Mounted closed on idle, it is already resolved when wanted, so the open is
  // instant rather than a beat late; closed it draws nothing.
  const [settingsReady, setSettingsReady] = useState(false);
  const [settingsWarm, setSettingsWarm] = useState(false);
  useEffect(() => {
    const warm = () => setSettingsWarm(true);
    if ("requestIdleCallback" in window) {
      const id = window.requestIdleCallback(warm);
      return () => window.cancelIdleCallback(id);
    }
    const id = setTimeout(warm, 2000);
    return () => clearTimeout(id);
  }, []);
  // Which tab the *next* open lands on. Reset to the first tab, Servers, as settings close,
  // so a mic press that sent the reader to Transcription does not leave every
  // later ⌘, opening there too.
  const [settingsTab, setSettingsTab] = useState<SettingsTab>("servers");
  // Whether that open should land with the new-space field already up. Same
  // reset as the tab, and for the same reason: it describes the way in, not the
  // dialog.
  const [namingSpace, setNamingSpace] = useState(false);
  const closeSettings = useCallback(() => {
    setSettingsOpen(false);
    setSettingsTab("servers");
    setNamingSpace(false);
  }, []);
  const openChangelog = useCallback(() => {
    setSettingsTab("changelog");
    setSettingsOpen(true);
  }, []);
  // Once a launch: highlights the reader runs and has not dismissed yet get the
  // full-window What's New, and failing those a release flagged `notify` gets the
  // card.
  const [whatsNew, setWhatsNew] = useState<Announcement | null>(null);
  const starPrompt = useStarPrompt();
  // Not on a run that shows onboarding; the next launch announces it, since
  // only a dismissal marks it seen. The page is a modal dialog: under the bot's
  // pages its focus trap and theirs took focus off each other until the stack
  // overflowed (#2331), and opened as they end it kept focus off the composer.
  useEffect(() => {
    if (onboardingThisRun()) return;
    checkChangelog().then(setWhatsNew, () => {});
  }, []);
  const closeWhatsNew = (view: boolean) => {
    if (whatsNew) markChangelogSeen(whatsNew.seen);
    setWhatsNew(null);
    if (view) openChangelog();
  };
  // Layout, not ordinary: the switch must be down before the page paints, or a
  // keystroke in that frame reaches a shell nobody can see.
  const breakDue = useBreakDue();
  useLayoutEffect(() => setHotkeysSuspended(settingsOpen || breakDue), [settingsOpen, breakDue]);

  // Dictation writes into the composer's draft through the module-level store,
  // not through a prop: the controls reach `ChatInput` as an opaque node, so
  // they cannot hand it the text. Same bargain `useAttachments` makes.
  //
  // A press with no model downloaded opens settings on Transcription rather
  // than pulling hundreds of megabytes nobody asked for.
  const recorder = useRecorder({
    // Pinned when recording starts, so a dictation survives switching sessions
    // and still lands where it was spoken. Drafts are per session, so it is
    // waiting there on the way back.
    target: composerKey,
    onText: (text, session) => {
      appendToDraft(session, text);
      // Straight back to typing: the words landed in a draft the reader is
      // most likely about to add to or send. Only where they are still looking
      // at the session they spoke into — a dictation outlives the screen it
      // began on, and focusing a composer holding somebody else's draft is
      // worse than not focusing at all.
      if (session === composerKey) focusComposer();
    },
    onReplace: (old, next, session) => replaceInDraft(session, old, next),
    onNeedsModel: () => {
      setSettingsTab("transcription");
      setSettingsOpen(true);
    },
    // Drawn in the composer's own error slot, which is where every other thing
    // that went wrong with a message already reports.
    onMessage: setError,
    readDraft,
    onDraftWrite,
  });

  // ⌘ only. `platformOnly` is what keeps this off ⌃D, which macOS already
  // assigns to delete-forward in every text field — including the composer this
  // shortcut is for. Enabled always: pressed with nothing downloaded it opens
  // settings, which is the answer the reader needs rather than a dead key.
  // On for a remote session too: mic, model and transcription all run on this
  // machine, and the words land in a local draft.
  useHotkey("dictate", () => void recorder.toggle(), { platformOnly: true, enabled: HAS_DICTATION });

  // One dialog at a time: two merges close together each ask. The gap between
  // them keeps a double click on the first from answering the second.
  const [worktreePrompts, setWorktreePrompts] = useState<WorktreePrompt[]>([]);
  const [worktreeGap, setWorktreeGap] = useState(false);
  const askWorktree = (prompt: WorktreePrompt) =>
    setWorktreePrompts((prev) => [...prev.filter((p) => p.sessionId !== prompt.sessionId), prompt]);
  const closeWorktreePrompt = () => {
    setWorktreePrompts((prev) => prev.slice(1));
    setWorktreeGap(true);
    setTimeout(() => setWorktreeGap(false), 400);
  };

  // Reads what the removal would cost *before* deciding whether to ask, so a
  // worktree that isn't there any more — deleted by hand, or by a `claude` run
  // that had an exit prompt of its own — is tidied up without a question.
  // Asking about a directory the reader can no longer see is a question with
  // one answer.
  //
  // `ask` is the whole difference between the two routes in. Settling raises a
  // notice that expires into "keep it", because the reader was doing something
  // else and this is an offer. The settled bar's own button raises the dialog,
  // because there the reader asked for the deletion and is owed a confirm
  // naming what it costs. A merge deletes the tree without a word, and raises
  // the same dialog only where something unsaved would go with it.
  const askAboutWorktree = async (
    sessionId: string,
    worktreeName: string,
    title: string,
    ask: "notice" | "dialog" | "merge",
  ) => {
    let disposition: WorktreeDisposition;
    try {
      disposition = await invoke<WorktreeDisposition>("worktree_disposition", { sessionId });
    } catch {
      // An offer, not a step: a session whose state can't be read keeps its
      // worktree and says nothing. The button on the settled bar is still
      // there to try again. A press is owed an answer.
      if (ask === "notice") return;
      disposition = UNCHECKED;
    }

    if (!disposition.exists || (ask === "merge" && !holdsWork(disposition))) {
      // Skipping the question is right either way — there is nothing left to
      // weigh — but *who asked* still decides whether a failure is reported.
      // The dialog route is a button the reader pressed and watched close, so
      // a relocation that then fails has to say so, or that press is the click
      // with nothing to show for it this whole change is about. Settling asked
      // for nothing and hears nothing.
      removeWorktree(sessionId, ask === "notice" ? "tidy" : "asked", title);
      return;
    }

    if (ask !== "notice") {
      askWorktree({ sessionId, worktreeName, disposition });
      return;
    }

    // The disposition read above is an `await`, so this card can arrive in a
    // space the reader has moved to since settling the session — and it names
    // the session's own title. The dialog route above is deliberately not
    // guarded: the reader pressed a button and is owed its answer.
    if (!canAnnounce(sessionId)) return;

    pushNotice({
      sessionId,
      kind: "worktree",
      // The action leads. This card arrives unasked-for while the reader is
      // doing something else, so the first line has to be what it wants rather
      // than what happened — "Settled …" reads as a receipt, and a receipt is
      // something you look away from.
      label: "Delete worktree?",
      detail: worktreeNoticeDetail(disposition),
      // Which task, named by its own title rather than the generated worktree
      // name: `calm-navy-beacon` names a directory the reader never chose,
      // where the title is the work they just settled.
      subject: title,
    });
  };
  // A merge while the task's machine was down settles it on reconnect, and
  // leaves a tree with unsaved work in it. That was a while ago, so it is an offer.
  const askAboutWorktreeRef = useRef(askAboutWorktree);
  askAboutWorktreeRef.current = askAboutWorktree;
  useEffect(
    () =>
      onLanded(({ item, worktreeError }) => {
        if (!item.archived || !item.worktreeName || item.worktreeRemoved || worktreeError) return;
        void askAboutWorktreeRef.current(item.sessionId, item.worktreeName, item.title, "notice");
      }),
    [],
  );

  const setViewTab = (tab: ViewTab) => {
    if (selectedSessionId) setViewTabs((prev) => ({ ...prev, [selectedSessionId]: tab }));
  };

  // Themes and Shiki's engine are shared by every code surface, so they load
  // once here instead of on the first diff the user happens to open.
  const { pair: codeThemePair } = useCodeTheme();
  useEffect(() => warmHighlighter(codeThemePair), [codeThemePair]);

  // The chat derives this too, but the panel and the header count need it here
  // and the memo makes the second pass free.
  const { subagents, resultByCallId } = useMemo(
    // Same `busy` and task set the chat passes. Left off, a subagent's
    // in-flight call would show in the panel as one that never finished.
    () => buildTranscript(selectedSession?.events ?? [], busy, liveTaskIds),
    [selectedSession?.events, busy, liveTaskIds],
  );
  const panelRuns = useMemo(
    () => runningRuns(subagents, selectedSubagentId),
    [subagents, selectedSubagentId],
  );

  // A bot's folder is a git repository only for its own history, which Dray
  // commits, and a scratch folder is none at all — so no Commit button, no
  // branch and no pull request lookup.
  const noRepoWork = !!selectedSession && (!!botAt(bots, selectedSession.cwd) || isScratchPath(selectedSession.cwd));

  // What the composer's handoff row draws itself from, and — one line down —
  // which branch the pull requests are looked up by. Read on the same falling
  // edge as those, since a turn is what moves all of it.
  const { status: workStatus, refresh: refreshWorkStatus } = useWorkStatus(
    noRepoWork ? "" : selectedSession?.cwd ?? "",
    busy,
    selectedSession?.sessionId,
  );
  const handoffConfig = useHandoffConfig();

  // Filtered here rather than inside the sidebar, so the list and the ⌘⇧↑/↓ walk
  // read one array. `projectPath` on the item is the repo root, so a worktree
  // session stays under the project it forked from.
  // The space is the outer scope and the filter the inner one, both applied
  // here: this list is what the sidebar draws, what the chords walk and what
  // the PR marks and the ready notice are read from, so narrowing it once is
  // the whole of "another space is running, out of sight".
  const visibleSessions = useMemo(
    () =>
      sessionIndexItems.filter(
        (i) =>
          sessionInSpace(projects, space, i.projectPath) &&
          (!projectFilter || sameProject(i.projectPath, projectFilter)),
      ),
    [sessionIndexItems, projects, space, projectFilter],
  );

  // A space's browser profile follows its sessions wherever they are filed, so
  // the browser is told every session's space as projects and sessions move.
  // Every session, not `visibleSessions`: one in a space out of view still
  // opens tabs.
  // The New task page's browser counts as the task it will become, in the
  // composer's project.
  const newTaskBrowserId = useNewTaskBrowser().id;
  useEffect(() => {
    fileSessionSpaces({
      ...Object.fromEntries(sessionIndexItems.map((i) => [i.sessionId, sessionSpace(projects, i.projectPath)])),
      // Always named, `null` with no project, or it keeps the last one's space.
      [newTaskBrowserId]: projectPath ? sessionSpace(projects, projectPath) : null,
    });
  }, [sessionIndexItems, projects, projectPath, newTaskBrowserId]);

  // Split groups: frontend-only, filed under the space they were made in. A
  // member whose project has since left the space is not drawn, and a group
  // that leaves fewer than two is no group here. Not narrowed by the project
  // filter — the grid shows the whole group, and the sidebar's run narrows
  // itself to the rows it draws.
  const [groups, setGroups] = useLocalStorage<SplitGroup[]>(GROUPS_KEY, []);
  const spaceGroups = useMemo(() => {
    const shown = new Set(
      sessionIndexItems
        .filter((i) => sessionInSpace(projects, space, i.projectPath))
        .map((i) => i.sessionId),
    );
    return groups
      .filter((g) => g.space === space)
      .map((g) => ({
        ...g,
        columns: g.columns.map((c) => c.filter((id) => shown.has(id))).filter((c) => c.length),
      }))
      .filter((g) => members(g).length >= 2);
  }, [groups, space, projects, sessionIndexItems]);

  // A deleted or archived member leaves its group. Gated on the *loaded* list
  // being the live one — not on `showArchived`, which flips before the live
  // list lands, so a switch back from Settled would prune every group against
  // the archived list still on screen. `null` covers launch, where the index
  // is empty for a moment.
  useEffect(() => {
    if (indexSide !== false) return;
    const present = new Set(sessionIndexItems.map((i) => i.sessionId));
    setGroups((prev) => pruneGroups(prev, present));
  }, [sessionIndexItems, indexSide, setGroups]);

  // Whether the reader has ever made a group. Written once and never cleared:
  // the sidebar's drag tip retires on it, and a group dissolving later does
  // not make the drag un-learned.
  const [splitLearned, setSplitLearned] = useLocalStorage("ade.splitLearned", false);
  useEffect(() => {
    if (groups.length > 0 && !splitLearned) setSplitLearned(true);
  }, [groups, splitLearned, setSplitLearned]);

  // Selecting a member is what activates a group; the selected session is the
  // focused pane, so every control that serves one session keeps doing so.
  const activeGroup = groupOf(spaceGroups, selectedSessionId);
  // The pane's open flag and tab pick are held per session, like `viewTabs`
  // above and for the same reason: app-wide, a pane opened on one session's
  // PR sat blank beside the next session, which had none, and was gone again
  // on the way back. Not persisted, and a session never opened holds no entry,
  // which is also what keeps a new task from inheriting whichever pane the
  // last session left up — the reads there have nothing to answer from until
  // the first turn lands.
  //
  // The open flag alone is keyed by the *group* while the session sits in one.
  // The pane stands beside the whole grid, and the selected session is
  // whichever pane has focus, so a per-session flag snapped it open and shut
  // as focus moved between panes. Open is a question about the column's
  // layout; the tab is a question about the focused session's content, and
  // so stays with the session. The two keys hand state across: a group
  // forming takes the focused session's flag, and every write lands on both,
  // so a group dissolving leaves each session holding the last state it saw.
  //
  // The pick's `null` is "never picked", and it is the whole of the default-tab
  // rule: seeding `"changes"` would make a fresh session indistinguishable from
  // one where the reader chose Changes, so an open PR could never lead — see
  // `activeTab`.
  const [panelOpens, setPanelOpens] = useState<Record<string, boolean>>({});
  const [panelTabs, setPanelTabs] = useState<Record<string, PanelTab | null>>({});
  // A bot's row is one arrangement too (#881): its chat and every task open
  // in it share one pane, open flag and tab pick alike, so the pane stays put
  // across the row and shows whatever tab is lit. A pick the lit session does
  // not draw falls back to its default, as anywhere — see `activeTab`.
  const rowOf = useCallback(
    (id: string) => {
      const bot = rowBotOf(taskTabs, id, taskTabVia);
      return (bot && chatOfBot(bot)) || id;
    },
    [taskTabs, taskTabVia, chatOfBot],
  );
  const openKey = useCallback(
    (id: string) => {
      const group = groupOf(spaceGroups, id);
      return group ? `group:${group.id}` : rowOf(id);
    },
    [spaceGroups, rowOf],
  );
  useEffect(() => {
    if (!activeGroup || !selectedSessionId) return;
    const key = `group:${activeGroup.id}`;
    setPanelOpens((prev) =>
      key in prev ? prev : { ...prev, [key]: prev[selectedSessionId] ?? false },
    );
  }, [activeGroup, selectedSessionId]);
  const panelTab = selectedSessionId ? (panelTabs[rowOf(selectedSessionId)] ?? null) : null;
  // Both take the session because one caller opens a session and its pane in
  // the same breath, before the selection has moved.
  const setPanelTab = useCallback(
    (tab: PanelTab | null, id = selectedSessionId) => {
      if (id) setPanelTabs((prev) => ({ ...prev, [rowOf(id)]: tab }));
    },
    [selectedSessionId, rowOf],
  );

  const memberKey = activeGroup ? members(activeGroup).join("\n") : "";
  const paneColumns = useMemo(
    () =>
      (activeGroup?.columns ?? []).map((column) =>
        column.flatMap((id) => sessionIndexItems.find((i) => i.sessionId === id) ?? []),
      ),
    [activeGroup, sessionIndexItems],
  );

  // What the composer names as its target in a grid: the focused session's
  // title, with its project in front where the panes span projects and a
  // title alone could belong to either.
  // A bot's chat is titled with the bot's name, so "<bot> / <title>" says it twice.
  const withProject = (s: SessionIndexItem, project: string) =>
    botAt(bots, s.cwd)?.name ?? `${project} / ${s.title}`;

  const splitTarget = (() => {
    if (!activeGroup || !selectedSession) return null;
    const projects = new Set(paneColumns.flat().map((i) => i.projectPath));
    const named =
      projects.size > 1
        ? withProject(selectedSession, projectTitle(selectedSession.projectPath))
        : selectedSession.title;
    const server = serverOfPath(selectedSession.projectPath);
    return server === LOCAL ? named : `${named} · ${serverName(server)}`;
  })();

  // **Whose preference the right pane follows.** A split group is one
  // arrangement and answers under the group's id; a lone session under its own.
  const panelKey = selectedSessionId && openKey(selectedSessionId);
  // The bare session id stands in for a group key the seeding effect below has
  // not filled yet, or a session reads shut for the commit before it lands.
  const panelOpen = panelKey
    ? (panelOpens[panelKey] ?? (selectedSessionId ? panelOpens[selectedSessionId] : undefined) ?? false)
    : false;
  const setPanelOpen = useCallback(
    (open: boolean | ((prev: boolean) => boolean), id?: string | null) => {
      // A caller naming a session means that one — it is opening a session and
      // its pane in the same breath, before the selection has moved — where the
      // default is the arrangement already on screen.
      const key = id ? openKey(id) : panelKey;
      if (!key) return;
      setPanelOpens((prev) => {
        const next = typeof open === "function" ? open(prev[key] ?? false) : open;
        // Both keys, as the note above promises: written to the group's alone,
        // the pane snapped back to its pre-group state when the group dissolved.
        const session = id ?? selectedSessionId;
        return session ? { ...prev, [key]: next, [session]: next } : { ...prev, [key]: next };
      });
    },
    [panelKey, openKey, selectedSessionId],
  );

  /// Opens the pane onto one tab. The pick moves as well as the pane opening:
  /// `activeTab` honours a standing pick over the derived default, so opening
  /// alone lands wherever the reader last left it.
  const showPanel = useCallback(
    (tab: PanelTab, id?: string | null) => {
      setPanelTab(tab, id ?? undefined);
      setPanelOpen(true, id);
    },
    [setPanelTab, setPanelOpen],
  );

  // The issue a chat's issue card last opened, per row like the tab pick. It
  // joins the row's links in the Issue tab without becoming one.
  const [cardIssues, setCardIssues] = useState<Record<string, { issue: IssueRef; click: number }>>({});
  useEffect(() => {
    setCardIssueOpener((sessionId, issue) => {
      // A bot's chat draws its sessions from before an agent switch as one,
      // so a card there can name an older session: the pane is the current one's.
      const cwd = sessionIndexItems.find((i) => i.sessionId === sessionId)?.cwd;
      const bot = cwd ? botAt(bots, cwd) : undefined;
      const owner = (bot && chatOfBot(bot.id)) || sessionId;
      setCardIssues((prev) => ({ ...prev, [rowOf(owner)]: { issue, click: Date.now() } }));
      showPanel("issue", owner);
    });
    return () => setCardIssueOpener(null);
  }, [rowOf, showPanel, sessionIndexItems, bots, chatOfBot]);

  /// Whether the right pane is actually on screen, as against whether the
  /// reader has asked for it.
  ///
  /// Two different questions, and conflating them was a bug worth naming: the
  /// issues page fills the main column, so a pane left open beside it went on
  /// describing the session the reader had *left* — its changes, its pull
  /// request, its issue — with nothing on screen to say whose they were. The
  /// preference is kept, so coming back restores the pane exactly as it was;
  /// everything that draws or reads reads this instead.
  const panelShown = panelOpen && !pageOpen;

  const selectedBot = useMemo(() => {
    // The held transcript answers too: a session an agent switch just started
    // reaches the index only once the send returns, and the chat must stay a
    // bot's chat for that while.
    const cwd = sessionIndexItems.find((i) => i.sessionId === selectedSessionId)?.cwd ?? selectedSession?.cwd;
    return cwd ? botAt(bots, cwd) : undefined;
  }, [bots, sessionIndexItems, selectedSessionId, selectedSession?.cwd]);

  // A bot chat's sessions from before the selected one: each agent switch
  // started a new one, and the chat draws them all as one conversation. A
  // selected session not on the index yet is the newest, just started.
  const earlierIds = useMemo(() => {
    if (!selectedBot) return [];
    const chat = botChat(sessionIndexItems, selectedBot).map((i) => i.sessionId);
    const at = chat.indexOf(selectedSessionId ?? "");
    return at >= 0 ? chat.slice(0, at) : chat;
  }, [selectedBot, sessionIndexItems, selectedSessionId]);

  // Every session the selected one started, at any depth. The crew column
  // draws only the ones holding a card, and only while one is; a bot's Tasks
  // tab lists them all, its earlier sessions' tasks included. Off every held
  // session, not the space's: a bot hands work to whichever project it likes,
  // in any space.
  const crew = useMemo(
    () => crewRows(sessionIndexItems, selectedSessionId, { statusBySession, askingSessions, tasksBySession, servingBySession }, earlierIds),
    [sessionIndexItems, selectedSessionId, statusBySession, askingSessions, tasksBySession, servingBySession, earlierIds],
  );
  const crewAsks = useMemo(() => crew.filter((r) => r.asking), [crew]);
  // A task's own subtasks, carded above its composer. Not in a bot's chat,
  // whose Tasks tab lists them already, nor beside a split.
  const subtaskRows = useMemo(
    () => (selectedBot || activeGroup || pageOpen || viewTab !== "chat" ? [] : crew.filter((r) => !r.nested)),
    [crew, selectedBot, activeGroup, pageOpen, viewTab],
  );
  // The sidebar's subtask spinner: hidden subtasks alone, since it draws the
  // rest nested under their parent.
  const subtasks = useMemo(
    () => kidsByParent(sessionIndexItems, { statusBySession, askingSessions }, (i) => !!i.hidden),
    [sessionIndexItems, statusBySession, askingSessions],
  );
  // A split has no crew column: it is already several conversations side by
  // side, with nowhere for one to go. Its children's cards raise notices.
  const crewAvailable = crew.length > 0 && !activeGroup && !pageOpen && viewTab === "chat";
  const crewDrawn = crewAvailable && crewAsks.length > 0;
  // **Beside the chat only where it fits, judged on minimums alone.** The
  // column never gives width back, so on a narrow window it crushed the
  // sidebar to a sliver. Measured off the sidebar's *drawn* width this would
  // chase itself — the column's floor is what clamps that width — so it reads
  // the floor, and where it does not fit the cards stack above the composer.
  // Up to a 14" MacBook's width, an open panel stacks it even where the
  // minimums fit: all four at their floors reads as cramped, not as fitting.
  // What the sidebar is drawn at, 0 while shut: where the sheet starts.
  const sidebarDrawn = usePaneWidth("sidebar");
  // The rail is its own floor: a width the reader picked, never one clamped to.
  const sidebarW = sidebarDrawn === SIDEBAR_RAIL ? SIDEBAR_RAIL : Math.max(SIDEBAR_MIN, sidebarDrawn);
  const viewportW = useViewportWidth();
  const crewFits =
    viewportW >= CHAT_MIN + CREW_W + (collapsed ? 0 : sidebarW) + (panelShown ? PANEL_MIN : 0);
  const crewBeside =
    CREW_BESIDE && crewFits && !(panelShown && viewportW <= CREW_STACK_WITH_PANEL_W);
  // One conversation keeps a readable floor whatever the panes beside it are
  // dragged to; a split holds several deliberately small ones, so the same
  // floor there would refuse the layout the reader asked for. The crew column
  // rides on top of it because it is fixed-width and never gives any back.
  const mainGroup = activeGroup;
  useChatColumnFloor(!mainGroup, crewDrawn && crewBeside ? CREW_W : 0);

  // The composer says where it sends whenever that is not the transcript
  // under it — a grid's focused pane. One box under several conversations is
  // one box that can send into the wrong one, so it says which first.
  const composerTarget = (mainGroup && splitTarget) ?? null;

  // A card is read out of its session's own events, so an asking row has to be
  // loaded. Gated on the column being *drawn*, since being on screen is what
  // read-marking promises.
  const crewShown = (crewDrawn ? crewAsks : []).map((row) => row.item.sessionId).join("\n");

  // Every pane loaded and held: eviction and read-marking treat the whole grid
  // as on screen. One effect for the grid and the crew together, since
  // `setOnScreen` takes the whole set rather than adding to it — two callers
  // would each wipe the other's.
  // A bot chat's earlier sessions are drawn with it, so they are on screen too.

  // Every row the column would draw a card for, for `announce` alone — see
  // `crewSeen`. Wider than `crewShown` on purpose: that one loads and
  // read-marks, where this one answers whether a card would land in front of
  // the reader.
  //
  // **A layout effect, not an ordinary one, because a stale reading here
  // suppresses a notice.** After paint, a column flipped behind another view
  // tab would go on naming its rows for a frame and silence an ask with
  // nothing on screen; a render-time write could describe a render React threw
  // away. A layout effect publishes exactly what was committed, before paint.
  const crewSeenKey = crewSeen(crew, crewAvailable).join("\n");
  useLayoutEffect(() => {
    setCrewSeen(crewSeenKey.split("\n").filter(Boolean));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [crewSeenKey]);

  // The dropped session is the one just opened, so it takes the focus. Only
  // on a drop that opens something: selecting after a refused one would swap
  // the grid for that session's single view.
  const dropSession = ({ sessionId: anchor, region }: DropTarget, dropped: string) => {
    if (!dropLabel(spaceGroups, anchor, dropped, region)) return;
    // Nothing open, so the drop is the click: the session opens whole.
    if (anchor !== EMPTY_VIEW) setGroups((prev) => openBeside(prev, anchor, dropped, region, space));
    void handleSelectSessionIndexItem(dropped);
  };

  const closeSessionPane = (sessionId: string) => {
    setGroups((prev) => closePane(prev, sessionId));
    if (sessionId !== selectedSessionId || !activeGroup) return;
    const next = members(activeGroup).find((id) => id !== sessionId);
    if (next) void handleSelectSessionIndexItem(next);
  };

  // The single view's own drop zone; a grid's panes draw theirs. The empty
  // column is one too, drawn whole: the drop opens the session, so there is
  // no side to the zone.
  const drag = useSessionDrag();
  const singleDrop =
    drag?.over && !activeGroup && drag.over.sessionId === (selectedSessionId ?? EMPTY_VIEW)
      ? {
          region: selectedSessionId ? drag.over.region : ("center" as const),
          label: dropLabel(spaceGroups, drag.over.sessionId, drag.sessionId, drag.over.region),
        }
      : null;

  // The search narrows what is drawn, and only that — the sidebar's own row is
  // where it is typed, but the list it filters is this one, so the ⌘⇧↑/↓ walk
  // below steps exactly the rows on screen.
  //
  // Layered over `visibleSessions` rather than folded into it, deliberately: the
  // marks and the ready-to-merge notice read that list to decide what to watch,
  // and a session dropping out of it as a query is typed would stop its repo
  // being polled and make the notice forget a pull request was already ready.
  const [search, setSearch] = useState("");
  // Whether the sidebar's search row is drawn as a field. Up here rather than in
  // the sidebar, since ⌘F has to open it from a collapsed one, which is not
  // mounted at all.
  const [searchOpen, setSearchOpen] = useState(false);
  // Every server's list is first read with its projects, in `readServer`.
  useEffect(() => listenForBots(), []);
  useEffect(() => watchBotMoves(), []);
  useEffect(() => noteWorking(sessionIndexItems, statusBySession), [bots, sessionIndexItems, statusBySession]);
  const searchedSessions = useMemo(
    () => filterSessions(inSidebar(visibleSessions, bots, sessionIndexItems), search),
    [visibleSessions, bots, sessionIndexItems, search],
  );
  // Off every session held, not the space-filtered list: a bot is no project and
  // belongs to no space, so filtering would hide its chat and open a new one.
  // The settled side holds no active chat, so while it is loaded the bots' rows
  // keep the active side as last seen; `openBot` switches back before opening one.
  const activeSide = useRef<SessionIndexItem[]>([]);
  if (!archivedShown) activeSide.current = sessionIndexItems;
  const botItems = archivedShown ? activeSide.current : sessionIndexItems;
  const botChats = useMemo(
    () => botEntries(bots, botItems).flatMap((b) => (b.session ? [b.session] : [])),
    [bots, botItems],
  );
  // Each chat's inbox line, read off the end of its log rather than loading the
  // transcript. Read again whenever a chat's status or last activity moves.
  const [botPreviews, setBotPreviews] = useState<Record<string, BotPreview>>({});
  const previewKey = botChats
    .map((c) => `${c.sessionId}:${statusBySession[c.sessionId] ?? c.status}:${c.modified}`)
    .join("|");
  useEffect(() => {
    const sessionIds = botChats.map((c) => c.sessionId);
    if (sessionIds.length === 0) return;
    void readPreviews(sessionIds).then((next) => setBotPreviews((prev) => keepValues(prev, next)));
    // The key carries everything that moves a preview.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [previewKey]);
  const botList = useMemo(
    () => botEntries(bots, botItems, botPreviews),
    [bots, botItems, botPreviews],
  );
  const [newBotOpen, setNewBotOpen] = useState(false);
  const [botToDelete, setBotToDelete] = useState<Bot | null>(null);
  const [botToEdit, setBotToEdit] = useState<Bot | null>(null);
  // What Edit bot shows as the bot's current stance and agent: its chat's, not
  // the composer's, which may be pointed at some other session.
  const editChat = botToEdit ? botSession(sessionIndexItems, botToEdit) : undefined;
  // A bot clicked while the settled list was up, opened once the active side lands.
  const [botWaiting, setBotWaiting] = useState<Bot | null>(null);
  const openBot = (bot: Bot) => {
    if (archivedShown) {
      setShowArchived(false);
      setBotWaiting(bot);
      return;
    }
    const chat = botList.find((b) => b.bot.id === bot.id)?.session;
    // Read before the select: opening the chat marks it read, and the NEW
    // divider has to know it was not.
    setOpenedUnread(
      chat && (statusBySession[chat.sessionId] ?? chat.status) === "completed" ? chat.sessionId : null,
    );
    goToSession(() =>
      chat ? void handleSelectSessionIndexItem(chat.sessionId) : handleNewBotSession(bot),
    );
  };
  const [openedUnread, setOpenedUnread] = useState<string | null>(null);

  // A launch opens on the first bot rather than the new-task page (#1076),
  // once the live index is in so its chat is found rather than a new one
  // aimed at its folder. Only while the reader has gone nowhere yet.
  const launchNav = useRef<number | null>(navGen.current);
  useEffect(() => {
    if (launchNav.current === null) return;
    if (navGen.current !== launchNav.current || selectedSessionId || settingsOpen || pageOpen) {
      launchNav.current = null;
      return;
    }
    const first = bots[0];
    // The first bot's own server must have sent its sessions: a remote one's
    // land apart from This Mac's, and opened early its chat reads as none.
    if (indexSide !== false || !first || !sessionsAnswered(serverOfBot(first))) return;
    launchNav.current = null;
    openBot(first);
    // `openBot` is rebuilt every render; the bots and each index landing are what this waits on.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bots, indexSide, sessionIndexItems, selectedSessionId, settingsOpen, pageOpen]);

  // After a delete, the first bot left, else the new-task page (#1076). Run
  // once the list without it has landed, so the bot opened is one still here.
  const [botDeleted, setBotDeleted] = useState<string | null>(null);
  useEffect(() => {
    if (!botDeleted || bots.some((b) => b.id === botDeleted)) return;
    setBotDeleted(null);
    const first = bots[0];
    if (first) openBot(first);
    else goToSession(handleNewSession);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [botDeleted, bots]);

  useEffect(() => {
    if (!botWaiting || archivedShown) return;
    setBotWaiting(null);
    openBot(botWaiting);
    // `openBot` is rebuilt every render; the side landing is what this waits on.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [botWaiting, archivedShown]);

  // A bot moved to another server opens once its chat there is listed, so the
  // reader lands on the moved chat rather than an empty composer.
  const [botMoved, setBotMoved] = useState<Bot | null>(null);
  useEffect(() => {
    if (!botMoved || !botList.some((b) => b.bot.id === botMoved.id && b.session)) return;
    setBotMoved(null);
    openBot(botMoved);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [botMoved, botList]);
  // Narrowed the way the sessions above are, so a draft never sits under a
  // project the list is not drawing.
  const sidebarDrafts = useMemo(() => {
    const needle = search.trim().toLowerCase();
    return drafts.filter(
      (d) =>
        sessionInSpace(projects, space, d.projectPath) &&
        (!projectFilter || sameProject(d.projectPath, projectFilter)) &&
        d.prompt.toLowerCase().includes(needle),
    );
  }, [drafts, projects, space, projectFilter, search]);
  // A hidden session's card lights its parent's row, the only row it has.
  const sidebarAsking = useMemo(
    () => withHiddenAsks(sessionIndexItems, askingSessions),
    [sessionIndexItems, askingSessions],
  );

  // The sidebar's marks: one `gh` per repo on screen rather than one per row —
  // see `usePrMarks`. Distinct paths, and the *active* list's only: a settled
  // session is work the reader has already dealt with, so a repo that appears
  // nowhere but the archived list is one nobody is waiting to land. Marks
  // already fetched still draw over there, since the cache outlives this — what
  // is dropped is the spending, not the answer.
  // A bot's tasks run hidden, so their repos are added while their Tasks tab
  // can be on screen: that tab draws their marks.
  // A merge card's task may be settled and out of every list, so the repos the
  // cards on screen name are read too: the open chat's, and every split pane's.
  const cardRepoKey = useMemo(
    () =>
      cardRepos(
        sessions
          .filter(
            (s) =>
              s.sessionId === selectedSessionId ||
              earlierIds.includes(s.sessionId) ||
              memberKey.split("\n").includes(s.sessionId),
          )
          .flatMap((s) => s.events),
      ).join("\n"),
    [sessions, selectedSessionId, earlierIds, memberKey],
  );
  // Every task's too, wherever the reader is, hidden or filtered away: its PR
  // turning ready posts a merge card in the chat that started it, and a bot's
  // stalled task is judged by its PR. A bot's tasks are tasks like any other.
  // A task whose machine is down is read by its GitHub repo through This Mac
  // as well (#1178), so its PR stays current on the card and merges from here.
  const offlineRepo = useCallback(
    (item: SessionIndexItem) => {
      void allServers; // re-made on every server change, so callers re-read
      // A stopped Boat or Cloud machine is down here too, though never drawn
      // offline: it answers nothing until a send wakes it.
      if (serverConnected(serverOfPath(item.cwd))) return undefined;
      return prRepoSlug(keptPrMark(item.projectPath, sessionBranch(item))?.url) ?? keptRepo(item);
    },
    [allServers],
  );
  const botRepoKey = useMemo(() => {
    const tasks = sessionIndexItems.filter((i) => !i.archived && i.parentSessionId && i.parentSessionId !== i.sessionId);
    const offline = tasks.flatMap((i) => {
      const repo = offlineRepo(i);
      return repo ? [slugKey(repo)] : [];
    });
    return [...new Set([...tasks.map((i) => i.projectPath), ...offline])].join("\n");
  }, [sessionIndexItems, offlineRepo]);
  // The pull requests page's repos, read only while it is up: the projects in
  // scope first, so a PR two keys share is read through a checkout here, then
  // every bot task's repo, which the space check spares as the sidebar does
  // (`inBotTree`).
  const pullsWanted = useMemo(
    () =>
      // "Involving me" lists from one GitHub search and reads no repo here.
      pullsOpen && !pullsSearch
        ? [
            ...new Set([
              ...(pullsScope === "all" ? projects : spaceProjects).map((p) => p.path),
              ...(botRepoKey ? botRepoKey.split("\n") : []),
            ]),
          ]
        : [],
    [pullsOpen, pullsSearch, pullsScope, projects, spaceProjects, botRepoKey],
  );
  // A key on a machine that is down is read by its GitHub repo through This
  // Mac, or not at all where another key reads that repo already: the PRs
  // come from GitHub, not the machine. Planned every render, since what is
  // down and which repo each key is change without these deps moving. A
  // stopped checkout of a repo on another host has no PRs to miss.
  const pullsPlan = pullsReads(
    pullsWanted.filter((key) => {
      const remote = projects.find((p) => p.path === key)?.remote;
      return !remote || remote.startsWith("github.com/") || serverConnected(serverOfPath(key)) || !!knownRepo(key);
    }),
    (key) => !serverConnected(serverOfPath(key)),
    (key) => {
      const remote = projects.find((p) => p.path === key)?.remote;
      const task = sessionIndexItems.find((i) => i.projectPath === key && offlineRepo(i));
      return (
        knownSlug(key) ??
        (remote?.startsWith("github.com/") ? remote : undefined) ??
        (task ? offlineRepo(task) : undefined)
      );
    },
  );
  const pullsKeyList = pullsPlan.keys.join("\n");
  const pullsKeys = useMemo(() => (pullsKeyList ? pullsKeyList.split("\n") : []), [pullsKeyList]);
  // Machines holding a project whose repo nothing here can name, said once.
  // A stopped task machine is expected, not offline, so it goes unnamed.
  const pullsOffline = [
    ...new Set(pullsPlan.unnamed.map(serverOfPath).filter(shownOffline).map(serverName)),
  ];
  // The repo the composer's `#` menu is listing pull requests from, while it is.
  const prMentionKey = useSyncExternalStore(subscribePrMentionKey, readPrMentionKey);
  const listedKeys = useMemo(
    () => (prMentionKey && !pullsKeys.includes(prMentionKey) ? [...pullsKeys, prMentionKey] : pullsKeys),
    [pullsKeys, prMentionKey],
  );
  // Whichever sidebar list is up: a card on screen is still being read.
  const repoPaths = useMemo(
    () => [
      ...new Set([
        ...(archivedShown ? [] : [...visibleSessions, ...crew.map((r) => r.item)].map((i) => i.projectPath)),
        ...(cardRepoKey ? cardRepoKey.split("\n") : []),
        ...(botRepoKey ? botRepoKey.split("\n") : []),
        ...listedKeys,
      ]),
    ],
    [archivedShown, visibleSessions, crew, cardRepoKey, botRepoKey, listedKeys],
  );
  const botRepos = useMemo(() => (botRepoKey ? botRepoKey.split("\n") : []), [botRepoKey]);
  const prMarks = usePrMarks(repoPaths, botRepos, listedKeys);

  // "This can land now" — raised off the sidebar's marks rather than the
  // panel's own read, which is the only way it can be noticed at all: the
  // panel's poll is gated on its tab being on screen, and a tab on screen is
  // exactly the case with nothing to announce.
  usePrReady({ sessions: visibleSessions, prFor: prMarks.prFor, canAnnounce });
  // The same marks, turned into a merge card in the chat that started a task,
  // so landing it never waits on an agent remembering to post one.
  useAutoMergeCards({ items: sessionIndexItems, bots, prFor: prMarks.prFor, readAt: prMarks.readAt, statusBySession });
  // A task's PR merged, from the app, a bot or GitHub: one of the two things
  // the sign-in nudge waits on.
  useEffect(() => {
    if (prMergedNoted()) return;
    if (sessionIndexItems.some((i) => prMarks.prFor(i.projectPath, sessionBranch(i))?.state === "MERGED")) notePrMerged();
  }, [sessionIndexItems, prMarks.prFor]);

  // Each bot's tasks that have sat untouched: drawn at the foot of its chat,
  // and a banner per bot when new ones land while the window is away.
  // A task whose machine is down reads its repo's marks from here: its own
  // key's are a relaunch away from gone, and stale until then.
  const itemsById = useMemo(() => new Map(sessionIndexItems.map((i) => [i.sessionId, i])), [sessionIndexItems]);
  const taskPr = useCallback(
    (row: CrewRow): PrMark | undefined => {
      const prOf = (item: SessionIndexItem) => {
        const branch = sessionBranch(item);
        const repo = offlineRepo(item);
        const own = prMarks.prFor(item.projectPath, branch);
        return repo ? (prMarks.prFor(slugKey(repo), branch) ?? own) : own;
      };
      return ownPr(row, prOf, itemsById);
    },
    [prMarks.prFor, offlineRepo, itemsById],
  );
  const taskPrReadAt = useCallback(
    (row: CrewRow) => {
      const repo = offlineRepo(row.item);
      return (repo && prMarks.readAt(slugKey(repo))) || prMarks.readAt(row.item.projectPath);
    },
    [prMarks.readAt, offlineRepo],
  );
  const taskCount = useMemo(() => taskCounts(crew, taskPr), [crew, taskPr]);
  const stalled = useStalledTasks({
    bots,
    items: sessionIndexItems,
    statusBySession,
    askingSessions,
    tasksBySession,
    servingBySession,
    prOf: taskPr,
    prReadAt: taskPrReadAt,
  });
  const stalls = (selectedBot && stalled.byBot.get(selectedBot.id)?.card) || NO_STALLS;
  // This chat's open questions (#1937), on its card with any stalled tasks.
  useEffect(() => listenForQuestions(), []);
  const heldQuestions = useQuestions(selectedSessionId);
  const askingHere = !!selectedSessionId && askingSessions.has(selectedSessionId);
  const questions = useMemo(() => cardQuestions(heldQuestions, askingHere), [heldQuestions, askingHere]);
  const selectedServer = selectedSession ? serverOfPath(selectedSession.cwd) : null;
  useEffect(() => {
    if (selectedServer) void askQuestions(selectedServer);
  }, [selectedServer]);
  const routines = useRoutines(selectedBot);
  const library = useLibrary(selectedBot, busy);

  // Read here rather than inside the panel: the tab row needs to know whether
  // there is an open PR before that tab has ever been shown, so ordering it
  // first can't wait on the panel fetching for itself.
  //
  // `workStatus.branch` is git's own reading of HEAD and outranks the name the
  // index carries, which is only ever a guess made at creation — see
  // `sessionBranch`. It lands a frame late and the fallback covers that frame.
  const prBranch = selectedSession && !noRepoWork
    ? sessionBranch(selectedSession, workStatus?.branch)
    : null;
  // The header's way back from a hidden session, which has no sidebar row. The
  // loaded side first, else asked of the backend: with the sidebar on the other
  // side of the settled split the parent is not in the list, and still exists.
  const hiddenParentId = selectedSession?.hidden
    ? (sessionIndexItems.find((i) => i.sessionId === selectedSession.sessionId)?.adoptedBy ?? selectedSession.parentSessionId)
    : null;
  const loadedParent = sessionIndexItems.find((i) => i.sessionId === hiddenParentId);
  const [fetchedParent, setFetchedParent] = useState<SessionIndexItem | null>(null);
  useEffect(() => {
    if (!hiddenParentId || loadedParent) return;
    let live = true;
    void invoke<SessionIndexItem | null>("session_index_item", { sessionId: hiddenParentId })
      .then((item) => live && setFetchedParent(item))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [hiddenParentId, loadedParent]);
  const hiddenParent =
    loadedParent ?? (fetchedParent?.sessionId === hiddenParentId ? fetchedParent : undefined);
  // "The PR tab is on screen", read off the *pick* rather than off `activeTab`,
  // which cannot exist yet — it is derived from this hook's own answer. An
  // unset pick counts, since the derived default is the PR tab whenever there
  // is an open one. The one case the two disagree is a session whose only PRs
  // are merged: the pick is unset, the default resolves to Changes, and this
  // reads true — harmless, because a merged PR never settles and the poll is
  // gated on that too.
  const pullRequests = usePullRequest(
    selectedSession?.cwd ?? "",
    prBranch,
    panelShown && (panelTab === "pr" || panelTab === null),
    // No opening the pane when a PR appears: an agent posts a merge card in
    // the chat for that (`dray session merge-card`), and the pane opens by hand.
    // A merge or a reopen changes what the sidebar's mark should say, and that
    // mark comes from a different read with a two-minute freshness window — so
    // without this the row keeps its open-PR glyph until the window expires or
    // a turn ends.
    //
    // `refreshAfterWrite`, not `refresh`: the write can land after the reader
    // has filtered the mutated repo off screen, and a plain refresh only reads
    // what is visible then. See the hook.
    () => prMarks.refreshAfterWrite(),
  );
  // The pull requests page. Its rows come off the marks above; the picked one
  // is re-found among them on every read, so its pane follows the latest mark.
  // One that has left the list stays only while its repo is still one the page
  // reads — a PR merged from the pane keeps its pane — and goes with a space
  // or scope switch that takes its repo away, the spaces rule for the screen.
  const prSearch = usePrSearch(pullsOpen && pullsSearch, pullsOwner, pullsFilter);
  // Each searched repo's checkout among This Mac's projects, matched on their
  // git remotes, so a row reads and starts through the checkout where there is
  // one and through its `github:` slug, cloning on start, where there is none.
  const [searchCheckouts, setSearchCheckouts] = useState<Record<string, string>>({});
  // Which searched repos a project of this space checks out, matched the same
  // way: by any remote, through an SSH host alias, not `origin`'s spelling.
  const [spaceCheckouts, setSpaceCheckouts] = useState<string[]>([]);
  const searchRepoKey = [...new Set((prSearch.answer?.prs ?? []).map((p) => marksRepo([p.mark]) ?? ""))].filter(Boolean).sort().join("\n");
  const localProjectKey = projects.filter((p) => serverOfPath(p.path) === LOCAL).map((p) => p.path).join("\n");
  useEffect(() => {
    if (!searchRepoKey || !localProjectKey) return;
    let gone = false;
    invoke<Record<string, string>>("repo_checkouts", { paths: localProjectKey.split("\n"), repos: searchRepoKey.split("\n") }, LOCAL)
      .then((found) => !gone && setSearchCheckouts(found))
      .catch(() => {});
    return () => {
      gone = true;
    };
  }, [searchRepoKey, localProjectKey]);
  const localSpaceKey = spaceProjects.filter((p) => serverOfPath(p.path) === LOCAL).map((p) => p.path).join("\n");
  useEffect(() => {
    if (!searchRepoKey || !localSpaceKey) return setSpaceCheckouts([]);
    let gone = false;
    invoke<Record<string, string>>("repo_checkouts", { paths: localSpaceKey.split("\n"), repos: searchRepoKey.split("\n") }, LOCAL)
      .then((found) => !gone && setSpaceCheckouts(Object.keys(found)))
      .catch(() => {});
    return () => {
      gone = true;
    };
  }, [searchRepoKey, localSpaceKey]);
  // Who "Involving me" narrows to: the reader, every owner a search has turned
  // up — a personal repo of someone else's included — then the reader's orgs.
  // Gathered, never dropped, so narrowing to one keeps the others on offer.
  const [pullsOwners, setPullsOwners] = useState<string[]>([]);
  useEffect(() => {
    const found = prSearch.answer;
    if (!found) return;
    const seen = [found.viewer, ...found.prs.map(searchedOwner), ...found.orgs].filter(Boolean);
    setPullsOwners((prev) => {
      const next = [...new Set([...prev, ...seen])];
      return next.length === prev.length ? prev : next;
    });
  }, [prSearch.answer]);
  // The repos "This space" holds, as the search spells them: the space's
  // projects by their remote, and every bot task's repo, which the space
  // check spares as the sidebar does.
  const spaceRepoKey = [
    ...new Set(
      [
        ...spaceCheckouts,
        // Another machine's checkout is known by its recorded remote alone.
        ...spaceProjects.map((p) => p.remote),
        ...(botRepoKey ? botRepoKey.split("\n") : []).map(
          (key) => slugRepo(key) ?? projects.find((p) => p.path === key)?.remote ?? prMarks.repoOf(key),
        ),
      ].filter((r): r is string => !!r),
    ),
  ].join("\n");
  const pullRows = useMemo(() => {
    if (!pullsSearch) return inboxRows(pullsKeys, prMarks.marksIn);
    const inSpace = new Set(spaceRepoKey ? spaceRepoKey.split("\n") : []);
    return (prSearch.answer?.prs ?? []).flatMap(({ repo, mark }) => {
      const key = marksRepo([mark]);
      if (!key || !mark.listing) return [];
      // All spaces is the whole search, repos with no project here included.
      if (pullsScope === "space" && !inSpace.has(key)) return [];
      return [{ key: searchCheckouts[key] ?? slugKey(repo), repo: key, mark, listing: mark.listing }];
    });
  }, [pullsSearch, pullsScope, spaceRepoKey, pullsKeys, prMarks.marksIn, prSearch.answer, searchCheckouts]);
  const pickedRow =
    (pickedPr && pullRows.find((r) => r.mark.url === pickedPr.mark.url)) ??
    (pickedPr &&
    (pullsSearch
      ? pullsScope === "all" || spaceRepoKey.split("\n").includes(pickedPr.repo)
      : pullsKeys.includes(pickedPr.key))
      ? pickedPr
      : null);
  const pickedPrData = usePullRequest(
    pickedRow?.key ?? "",
    pickedRow?.mark.headRefName ?? null,
    pullsOpen && !!pickedRow,
    () => {
      prMarks.refreshAfterWrite();
      if (pullsSearch) void prSearch.refresh();
    },
  );
  // Keyed on the freshest `updatedAt` either read has, so a PR that moved is
  // read again and one that did not costs nothing.
  const pickedPrDetail = usePrDetail(
    pullsOpen && pickedRow
      ? {
          cwd: pickedRow.key,
          number: pickedRow.mark.number,
          url: pickedRow.mark.url,
          updatedAt:
            pickedPrData.prs.find((p) => p.number === pickedRow.mark.number)?.updatedAt ??
            pickedRow.listing.updatedAt,
        }
      : null,
  );
  const refreshPickedPr = () => {
    pickedPrData.refresh();
    pickedPrDetail.refresh();
  };
  // Matching a PR to its session needs both sides of the index — a settled
  // session is what a new one takes its picks from, and a live one must never
  // be missed for the archived view being up — so the side the sidebar is not
  // holding is read while the page is open, from every server.
  // Re-read when a PR is picked too, since that is when the answer is acted
  // on, and keyed on the servers' ids rather than the list, which changes on
  // every status a server reports.
  const [otherIndexSide, setOtherIndexSide] = useState<SessionIndexItem[]>([]);
  const serverIds = allServers.map((s) => s.id).join("\n");
  const pickedUrl = pickedPr?.mark.url;
  useEffect(() => {
    if (!pullsOpen || indexSide === null) return;
    let gone = false;
    void Promise.all(
      [LOCAL, ...(serverIds ? serverIds.split("\n") : [])].map((server) =>
        invoke<SessionIndexItem[]>("list_session_index_items", { archived: !indexSide }, server).catch(() => []),
      ),
    ).then((lists) => !gone && setOtherIndexSide(lists.flat()));
    return () => {
      gone = true;
    };
  }, [pullsOpen, indexSide, serverIds, pickedUrl]);
  // By branch once, so each row asks about its own head rather than every
  // session on both sides of the index.
  const sessionsByBranch = useMemo(() => {
    const by = new Map<string, SessionIndexItem[]>();
    for (const item of [...sessionIndexItems, ...otherIndexSide]) {
      const branch = sessionBranch(item);
      if (branch) by.set(branch, [...(by.get(branch) ?? []), item]);
    }
    return by;
  }, [sessionIndexItems, otherIndexSide]);
  const sessionsForRow = useCallback(
    (row: InboxRow) => sessionsForPr(row, sessionsByBranch.get(row.mark.headRefName) ?? [], prMarks.repoOf),
    [sessionsByBranch, prMarks.repoOf],
  );
  const pullsMissing = useMemo(() => {
    if (pullRows.length > 0) return null;
    const searchError = pullsSearch ? prSearch.error : null;
    const searchMissing = cliMissing(searchError);
    if (searchMissing) return { error: searchMissing, cwd: "" };
    for (const key of pullsKeys) {
      const missing = cliMissing(prMarks.errorFor(key));
      if (missing) return { error: missing, cwd: key };
    }
    return null;
  }, [pullRows, pullsKeys, prMarks.errorFor, pullsSearch, prSearch.error]);
  const pullsErrors = pullsSearch
    ? searchErrors(prSearch.error, prSearch.answer)
    : pullsKeys.flatMap((key) => {
        // A machine that dropped since its read failed is the offline line's
        // business, never a red row.
        if (!serverConnected(serverOfPath(key))) return [];
        const error = prMarks.errorFor(key);
        const project = projects.find((p) => p.path === key);
        const name = project?.name ?? slugOf(key) ?? key.split("/").pop() ?? key;
        const remote = project?.remote?.startsWith("github.com/") ? project.remote : undefined;
        const repo = failedReadRepo(slugOf(key) ?? knownSlug(key) ?? remote);
        return error?.kind === "other" ? [{ name, repo, error }] : [];
      });
  const pullsAnswered = pullsSearch
    ? !!prSearch.answer
    : pullsKeys.some((key) => prMarks.marksIn(key) !== undefined);
  const pullsLoaded =
    pullsAnswered || (pullsSearch ? !!prSearch.error : pullsKeys.some((key) => prMarks.errorFor(key)));
  const [pullsReading, setPullsReading] = useState(false);
  /// The checkout a PR's new session is made in: the one the PR was read
  /// through, else any attached checkout of its repo — never a `github:` key,
  /// which has no checkout to make a tree in.
  const prCheckout = (row: InboxRow) =>
    projects.find((p) => p.path === row.key)?.path ??
    projects.find((p) => prMarks.repoOf(p.path) === row.repo)?.path;
  /// What Start Task does about a checkout first. A key that is a checkout on
  /// disk — a bot task's, read for the page though nobody attached it — is
  /// attached; a `github:` key with no checkout anywhere is cloned into
  /// `~/dray`, on This Mac, the attach dialog's own clone.
  const prCheckoutPlan = (row: InboxRow): PrCheckout => {
    const here = prCheckout(row);
    if (here) return { kind: "here", path: here };
    const slug = slugOf(row.key);
    return slug ? { kind: "clone", slug } : { kind: "attach", path: row.key };
  };
  /// Where a PR's task runs: its checkout's server, This Mac for a clone.
  const prServer = (plan: PrCheckout) => (plan.kind === "clone" ? (plan.server ?? LOCAL) : serverOfPath(plan.path));
  /// The machines a plain task for `repo` (git's own spelling, `remote`) can
  /// run on: every checkout of it, or one `also` names, then a stand-in at
  /// `~/dray/<name>` on each connected machine with none, never a Dray Cloud
  /// one, which a start there clones first.
  const repoMachines = (
    repo: string,
    also: (p: Project) => boolean,
    initial: (real: Project[], clones: Project[]) => string,
  ): PrMachines => {
    const name = repo.split("/").pop() ?? repo;
    const real = projects.filter((p) => !cloudServer(serverOfPath(p.path)) && (p.remote === repo || also(p)));
    const servers = [LOCAL, ...allServers.map((s) => s.id).filter((id) => id !== LOCAL && serverConnected(id) && !cloudServer(id))];
    const clones = servers
      .filter((server) => !real.some((p) => serverOfPath(p.path) === server))
      .map((server): Project => ({ path: qualify(`/~/dray/${name}`, server), name, space: null, remote: repo, lastSelected: "" }));
    return { projects: [...real, ...clones], clones: clones.map((c) => c.path), initial: initial(real, clones) };
  };
  /// The machines Start Task offers for a PR. The pick starts on the checkout
  /// the PR would use anyway.
  const prMachines = (row: InboxRow): PrMachines => {
    const plan = prCheckoutPlan(row);
    return repoMachines(
      row.repo,
      (p) => p.path === row.key || (plan.kind !== "clone" && p.path === plan.path),
      (_, clones) => (plan.kind === "clone" ? (clones[0]?.path ?? "") : plan.path),
    );
  };
  /// The bots a PR can go to: those on the server its task runs on, the only
  /// ones whose task can be made in that checkout.
  const botsForRow = (row: InboxRow) => {
    const server = prServer(prCheckoutPlan(row));
    return bots.filter((b) => serverOfBot(b) === server);
  };
  /// Which bot a PR's session is a task of, to name the bot beside it.
  const botOfPrSession = (item: SessionIndexItem) =>
    item.parentSessionId ? botOf(bots, [...sessionIndexItems, ...otherIndexSide], item.sessionId) : undefined;
  /// Opens a PR's session from the page: a bot's task as a tab in its bot's
  /// row, the way its Tasks list opens one, anything else on its own.
  const openPrSession = (item: SessionIndexItem) => {
    const bot = botOfPrSession(item);
    goToSession(() => {
      if (!bot) return void handleSelectSessionIndexItem(item.sessionId, item);
      setTaskTabs((prev) => openTaskTab(prev, bot.id, { sessionId: item.sessionId, title: item.title }));
      pickTaskTab(bot.id, item.sessionId, item);
    });
  };
  /// Makes the checkout `plan` names where it is not one already: attaches a
  /// checkout on disk, or clones `repo` into `~/dray`, git's lines going to
  /// `onCloning`. Run only at a start, so opening a PR or an issue changes
  /// nothing on disk.
  const makeCheckout = async (
    plan: PrCheckout,
    repo: string,
    onCloning: (line: string | null) => void,
  ): Promise<{ path: string } | { error: string }> => {
    if (plan.kind === "here") return { path: plan.path };
    const server = prServer(plan);
    // git's own progress lines, while a clone runs, for the pane to show.
    const listening =
      plan.kind === "clone"
        ? listen<CloneProgress>("clone_progress", ({ payload, server: from }) => {
            // git's "Cloning into '<staging path>'" names a folder the reader never sees.
            if (from === server && payload.slug === plan.slug && !payload.line.startsWith("Cloning into")) {
              onCloning(payload.line);
            }
          })
        : null;
    if (plan.kind === "clone") onCloning("");
    try {
      const list = await invoke<Project[]>(
        plan.kind === "clone" ? "clone_github_repo" : "add_project",
        plan.kind === "clone" ? { slug: plan.slug } : { path: plan.path },
        server,
      );
      handleAttachProject(server, list);
      // By full path, never by folder name: the list is every project on
      // that server, and two checkouts can share a name. An attach names its
      // path; a clone is the one entry that server did not list before,
      // else the one whose remote is the repo.
      const before = new Set(projects.filter((p) => serverOfPath(p.path) === server).map((p) => p.path));
      const made =
        plan.kind === "attach"
          ? list.find((p) => p.path === plan.path)
          : (list.find((p) => !before.has(p.path) && p.remote === repo) ?? list.find((p) => p.remote === repo));
      if (!made) return { error: "The checkout was made but is not in the project list." };
      void prMarks.refreshRepos([made.path]);
      return { path: made.path };
    } catch (e) {
      const said = e instanceof Error ? e.message : String(e);
      return {
        error:
          plan.kind === "clone"
            ? `Could not clone ${plan.slug} into ~/dray: ${said}`
            : `Could not attach ${plan.path}: ${said}`,
      };
    } finally {
      onCloning(null);
      void listening?.then((unlisten) => unlisten());
    }
  };
  /// Start Task from the page: a new worktree on the PR's own branch, the
  /// reader's own task or `bot`'s, whatever tasks the PR already has — the new
  /// one leads its list. The reader stays on the page.
  const startPrSession = async (
    row: InboxRow,
    prompt: string,
    picks: PrPicks,
    bot: Bot | null,
    onCloning: (line: string | null) => void,
    machine: string | null,
  ): Promise<{ started: SessionIndexItem } | { error: string }> => {
    // A plain task runs on the picked machine: its checkout, or a clone there.
    const picked = machine ? prMachines(row) : null;
    const slug = slugOf(row.key) ?? prRepoSlug(row.mark.url);
    const plan: PrCheckout =
      picked && machine && picked.clones.includes(machine) && slug
        ? { kind: "clone", slug, server: serverOfPath(machine) }
        : picked && machine && picked.projects.some((p) => p.path === machine)
          ? { kind: "here", path: machine }
          : prCheckoutPlan(row);
    const server = prServer(plan);
    const made = await makeCheckout(plan, row.repo, onCloning);
    if ("error" in made) return made;
    const projectPath = made.path;
    try {
      const args = {
        prompt,
        ...picks,
        cwd: projectPath,
        prHead: { branch: row.mark.headRefName, repo: row.repo },
        prNumber: row.mark.number,
        bot: bot?.id ?? null,
      };
      const words = [projectPath, row.mark.number, picks.harness, bot?.id, prompt].join("|");
      const started = await startOnce("pr", words, server, (sessionId) =>
        invoke<SessionIndexItem>("start_pr_session", { sessionId, ...args }, server),
      );
      // Ahead of `session_created`, so the pane names it the moment it answers.
      setOtherIndexSide((prev) => (prev.some((i) => i.sessionId === started.sessionId) ? prev : [...prev, started]));
      return { started };
    } catch (e) {
      const said = e instanceof Error ? e.message : String(e);
      // Asked before anything is made, so nothing is left to tidy up.
      if (isUnknownCommand(said)) return { error: String(new ServerTooOld(server)) };
      return { error: said };
    }
  };
  const refreshPulls = () => {
    if (pullsSearch) return void prSearch.refresh();
    setPullsReading(true);
    void prMarks.refreshRepos(pullsKeys).finally(() => setPullsReading(false));
  };
  // A draft counts: GitHub reports one as `OPEN` with `isDraft` set, and a
  // draft is still the point at which the work stops being about this turn.
  const openPrsHere = pullRequests.prs.filter((pr) => pr.state === "OPEN");
  const hasOpenPr = openPrsHere.length > 0;
  // The sidebar already knows whether this branch has a pull request, and the
  // panel's own read takes the better part of a second to agree — during which
  // `prs` is empty, the tab is not in the row, and a pane opened onto the PR tab
  // lands on Changes and jumps a beat later. So the mark stands in, but *only*
  // while that read is out: once it answers, the panel's own answer governs, so
  // this can never leave a tab drawn for a branch it found no PR on. The two
  // can disagree — the mark is looked up by the branch the index remembers and
  // the panel by the one git reports — and the window closes either way.
  const markHere = prMarks.prFor(selectedSession?.projectPath ?? "", prBranch);
  const hasPrTab =
    prTabVisible(pullRequests.prs, pullRequests.error) || (pullRequests.loading && !!markHere);

  // Where the pane lands with nothing picked. An open pull request wins over
  // anything the last turn did: changes describe one turn and are superseded by
  // the next, where a PR is the state of the work.
  const defaultTab: PanelTab = hasOpenPr && hasPrTab ? "pr" : "changes";

  // Read off the *pick*, not off `activeTab`, which is derived below from the
  // tab row this feeds. An unset pick does not count here, unlike the PR tab's:
  // the derived default is never the issue tab, so nothing is being read unless
  // the reader asked for it.
  const activeTabIsIssue = panelTab === "issue";

  // Straight off the index entry, which is where a link lives — so the tab is
  // there the moment a prompt tags one, with no read to wait on.
  const sessionIssues = selectedSession?.issues ?? [];
  const cardPick = selectedSessionId ? cardIssues[rowOf(selectedSessionId)] : undefined;
  const cardIssue = cardPick?.issue;
  // Closable only where it is no link: a linked issue leaves by unlinking.
  const looseCardIssue =
    cardIssue && !sessionIssues.some((i) => sameIssueRef(i, cardIssue)) ? cardIssue.identifier : null;
  const closeCardIssue = () => {
    if (!selectedSessionId) return;
    const row = rowOf(selectedSessionId);
    setCardIssues(({ [row]: _, ...rest }) => rest);
  };
  // A card's pick leads, so it is the row drawn open; its link stands in where
  // the session already has one, which keeps that row's unlink.
  const panelIssues = cardIssue
    ? [
        sessionIssues.find((i) => sameIssueRef(i, cardIssue)) ?? cardIssue,
        ...sessionIssues.filter((i) => !sameIssueRef(i, cardIssue)),
      ]
    : sessionIssues;
  const hasIssueTab = panelIssues.length > 0;

  const issueData = useSessionIssues(panelIssues, panelShown && activeTabIsIssue);

  // Read here rather than in the panel, for the PR tab's reason: the row has to
  // know whether the tab exists before that tab has ever been drawn.
  const { docs, activePath: activeDocPath, opened: docsOpened } = useDocs(selectedSessionId);
  // The counter brings the view forward; the active path is what ⌘W closes.
  // Which files are open past that is the view's own business, where a doc's
  // tab row has to exist in the panel before the panel is drawn.
  const { opened: filesOpened, active: activeFile, open: openFiles } = useOpenFiles(selectedSessionId);
  const hasDocsTab = docs.length > 0;
  // Read here for the PR tab's reason too: the row has to know the tab exists
  // before the panel draws it, and the card's "View plan" button opens it.
  const sessionPlan = usePlan(selectedSessionId);
  const hasPlanTab = sessionPlan !== null;

  // Read off the session's own log rather than tracked as it arrives, the
  // context ring's bargain: a reopened session shows the list it showed live.
  // Memoized because it walks every event and this renders on each delta.
  const sessionTodos = useMemo(
    () => currentTodos(selectedSession?.events ?? []),
    [selectedSession?.events],
  );
  const sessionAttachments = useMemo(
    () => sessionMedia(selectedSession?.events ?? []),
    [selectedSession?.events],
  );

  // The panel opens itself on a task list the reader has not been shown, and on
  // nothing else.
  //
  // Two rules make that safe, and both are borrowed. **Signal is transition,
  // not state** — `readyTransitions`' rule: the first reading of a session is
  // recorded silently, so arriving at a session that already has a list does
  // not drag the pane open over a transcript the reader came to read. And the
  // transition has to be a *different list* rather than any change at all, or
  // `todo_write` firing on every tick would yank the pane several times a turn
  // — see `startsNewList`. Held rather than derived, since only the previous
  // reading can say which this is; per session, since each has its own.
  const seenTodosRef = useRef(
    new Map<string, { todos: Todo[] | null; olderBefore: number | null }>(),
  );
  useEffect(() => {
    // Waiting on the transcript, not just the id: `sessionTodos` reads an empty
    // event list as `null` while one loads, so seeding before it lands would
    // record "no list" and then read the real one as news.
    if (!selectedSession) return;
    const { sessionId, olderBefore } = selectedSession;
    const seen = seenTodosRef.current;
    const previous = seen.get(sessionId);
    seen.set(sessionId, { todos: sessionTodos, olderBefore });
    // A page of older turns landing is history arriving, not a list being
    // written, so it re-seeds silently like the first reading does.
    if (previous === undefined || previous.olderBefore !== olderBefore) return;
    if (sessionTodos && startsNewList(previous.todos, sessionTodos)) showPanel("more");
  }, [selectedSession, sessionTodos]);

  const activeDoc = docs.find((doc) => doc.path === activeDocPath) ?? null;

  // Every session browses in its own browser, a bot's tasks included. A bot
  // chat is the exception only in name: an agent switch makes it several
  // sessions, and its pages live on the oldest, as the server routes them.
  const browserOf = (id: string) => botBrowser(bots, sessionIndexItems, id) ?? id;
  const browserSession = selectedSessionId ? browserOf(selectedSessionId) : null;
  const browserTabs = useBrowserTabs(browserSession);
  const blankTabs = useBlankTabs(browserSession ?? "");
  const pendingBrowserTab = blankTabs.active !== null;
  const hasBrowserTabs = browserTabs && browserTabs.length > 0;
  // A link's tab is answered for before the strip lists it, and the Browser
  // view with no lit tab hands itself back to Chat — so the flip waits for an
  // active tab to be there.
  const [browserWanted, setBrowserWanted] = useState<string | null>(null);
  useEffect(() => {
    if (!browserWanted) return;
    if (browserWanted !== selectedSessionId) return setBrowserWanted(null);
    if (!browserTabs?.some((tab) => tab.active)) return;
    setViewTabs((prev) => ({ ...prev, [browserWanted]: "browser" }));
    setBrowserWanted(null);
  }, [browserWanted, browserTabs, selectedSessionId]);
  // The main column's Browser view is the panel's browser expanded. Arriving
  // on it closes the pane, whatever tab the pane was on: the reader came for
  // the full width. ⌘E brings it back beside the page, and leaving gives back
  // a pane the arrival took — the sidebar's rule, under its own switch.
  const fullBrowserOpen = !pageOpen && viewTab === "browser";
  const lastViewTab = useRef(viewTab);
  // The pane's claims, one per pane key, since the pane is per session — see
  // [panelMove](./lib/sidebarAuto.ts) for why one claim was not enough.
  const panelHidForBrowser = useRef(new Set<string>());
  const lastPanelKey = useRef(panelKey);
  useEffect(() => {
    const was = lastViewTab.current;
    lastViewTab.current = viewTab;
    const keyMoved = lastPanelKey.current !== panelKey;
    lastPanelKey.current = panelKey;

    if (panelKey) {
      const move = panelMove({
        from: was,
        to: viewTab,
        keyMoved,
        enabled: autoHidePanel,
        open: panelOpen,
        claimed: panelHidForBrowser.current.has(panelKey),
      });
      if (move === "hide") panelHidForBrowser.current.add(panelKey);
      else if (move === "restore") panelHidForBrowser.current.delete(panelKey);
      if (move) setPanelOpen(move === "restore");
    }
  }, [viewTab, setPanelOpen, panelOpen, panelKey, autoHidePanel]);

  // A live background task counts even where no run is built for it yet, and a
  // task list counts on its own — the tab is a catch-all, so any one of its
  // sections having something is enough to draw it. In a bot chat only media
  // the chat itself hides counts: what plays there would put a row of tabs
  // over the task list for nothing.
  // A bot's runs live in its Tasks tab instead.
  const moreForTasks =
    sessionTodos !== null ||
    (selectedBot
      ? hiddenInBotChat(selectedSession?.events ?? [], sessionAttachments).length > 0
      : panelRuns.length > 0 || backgroundTasks.length > 0 || sessionAttachments.length > 0);

  const taskSources = useRef({ crew, sessionIndexItems });
  taskSources.current = { crew, sessionIndexItems };
  const taskTitles = useMemo(
    () => sessionIndexItems.map((i) => `${i.sessionId}${i.title}`).join("\n"),
    [sessionIndexItems],
  );
  // A task a bot started, named in the bot's chat. Takes an id prefix, as
  // `dray session send` does, so a message the bot sent finds its task. A new
  // function only when a session or a title changes: every row of a bot's chat
  // is redrawn when it does, and `crew` moves on every status change.
  const taskOf = useCallback(
    (id: string) => {
      const { crew, sessionIndexItems } = taskSources.current;
      const match = (sessionId: string) => sessionId === id || (id.length >= 8 && sessionId.startsWith(id));
      const item = crew.find((r) => match(r.item.sessionId))?.item ?? sessionIndexItems.find((i) => match(i.sessionId));
      return item && { sessionId: item.sessionId, title: item.title };
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [taskTitles],
  );

  const earlierLoaded = sessions.filter((s) => earlierIds.includes(s.sessionId));
  const earlierKey = earlierLoaded.map((s) => `${s.sessionId}:${s.olderBefore}:${s.events.length}`).join();
  // Loaded and held as on screen (`onScreenKey`), and read further back only
  // as the reader scrolls (`Chat`). Only the run of loaded ones just before the
  // selected session is passed: one still loading would leave a gap the chat
  // could not tell from the conversation.
  const earlier = useMemo(
    () => {
      const run: SessionSnapshot[] = [];
      for (const id of [...earlierIds].reverse()) {
        const held = earlierLoaded.find((s) => s.sessionId === id);
        if (!held) break;
        run.unshift(held);
      }
      return run;
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [earlierIds.join(), earlierKey],
  );

  // The bot chat whose row the titlebar draws, and the task lit in it.
  const strip = stripOf(taskTabs, selectedSessionId, selectedBot?.id ?? null, taskTabVia, chatOfBot);
  const stripOwner = strip && strip.owner !== selectedSessionId
    ? sessionIndexItems.find((i) => i.sessionId === strip.owner)
    : undefined;

  // What a bot row's Diff and Files picks choose from: the bot's tasks as the
  // Tasks tab lists them, read off the row's owner rather than the selection,
  // which is a task while a task tab is lit.
  const stripBot = strip ? bots.find((b) => b.id === strip.bot) : undefined;
  const botTasks = useMemo(
    () =>
      strip && stripBot
        ? crewRows(
            sessionIndexItems,
            strip.owner,
            { statusBySession, askingSessions },
            botChat(sessionIndexItems, stripBot)
              .map((i) => i.sessionId)
              .filter((id) => id !== strip.owner),
          )
            .map((r) => r.item)
            .sort((a, b) => Date.parse(b.modified) - Date.parse(a.modified))
        : [],
    [strip?.owner, stripBot, sessionIndexItems, statusBySession, askingSessions],
  );
  // A bot's browser is where its tasks' links open, so its new tab lists
  // their servers too; anyone else's lists its own alone.
  const indexItemOf = (id: string) => sessionIndexItems.find((i) => i.sessionId === id);
  const tasksIn = (browserFor: string) => (botBrowser(bots, sessionIndexItems, browserFor) ? botTasks : undefined);
  // The index lists one side of the sidebar, so a task settled under a pick
  // leaves it while its folder may still be there to show. Each target's
  // entry is kept as last seen, and the lit one is asked for again on every
  // index change, since settling can delete the worktree after it leaves.
  for (const t of Object.values(pickTabs).flat()) {
    const live = sessionIndexItems.find((i) => i.sessionId === t.target);
    if (live) pickSeen.current.set(t.target, live);
  }
  const [pickAsked, setPickAsked] = useState<SessionIndexItem | null>(null);
  const [pickTick, setPickTick] = useState(0);
  const litPickBusy =
    litPick?.kind === "changes" && statusBySession[litPick.target] === "in_progress" && !pageOpen;
  useEffect(() => {
    if (!litPickBusy) return;
    const t = setInterval(() => setPickTick((n) => n + 1), 15_000);
    return () => clearInterval(t);
  }, [litPickBusy]);
  const unlistedPick =
    litPick && litPick.target !== selectedBotId && !sessionIndexItems.some((i) => i.sessionId === litPick.target)
      ? litPick.target
      : null;
  useEffect(() => {
    if (!unlistedPick) return;
    let live = true;
    void invoke<SessionIndexItem | null>("session_index_item", { sessionId: unlistedPick })
      .catch(() => null)
      .then((item) => {
        if (!live || !item) return;
        pickSeen.current.set(unlistedPick, item);
        setPickAsked(item);
      });
    return () => {
      live = false;
    };
  }, [unlistedPick, sessionIndexItems]);
  // The bot's own folder is whichever chat session it has now.
  const pickItem = (target: string) =>
    sessionIndexItems.find((i) => i.sessionId === (target === strip?.bot ? strip.owner : target)) ??
    (pickAsked?.sessionId === target ? pickAsked : undefined) ??
    pickSeen.current.get(target);
  const pickTitle = (target: string) =>
    target === strip?.bot ? (stripBot?.name ?? "Bot") : (pickItem(target)?.title ?? "Task gone");
  const pickFace = (target: string) =>
    target === strip?.bot ? (
      <BotAvatar
        seed={stripBot?.id ?? target}
        avatar={stripBot?.avatar}
        {...faceOf({
          busy: !!strip && statusBySession[strip.owner] === "in_progress",
          asking: !!strip && askingSessions.has(strip.owner),
        })}
        className="block size-4 shrink-0"
      />
    ) : statusBySession[target] === "in_progress" ? (
      <Orb state="working" label="Working" size={16} />
    ) : (
      <BotAvatar seed={target} avatar={seededAvatar(target)} className="block size-4 shrink-0" />
    );
  /// Puts a pick on screen in its bot's row, stepping out of a lit task tab.
  const showPick = (bot: string, owner: string, id: string) => {
    setPickLit((prev) => ({ ...prev, [bot]: id }));
    setViewTabs((prev) => ({ ...prev, [owner]: "pick" }));
    if (selectedSessionId !== owner) void handleSelectSessionIndexItem(owner);
  };

  // What the attachment grid pages through, newest session first: a bot's
  // whole chat, since an agent switch splits it into several. `null` where
  // there is nothing to show and nothing older to load, so More draws no grid.
  const attachmentLogs = useMemo(() => {
    if (!selectedSession) return null;
    const logs = selectedBot ? [selectedSession, ...[...earlier].reverse()] : [selectedSession];
    // Every log, not the selected one alone: a bot chat's earlier session may
    // hold the only pictures, and its chat hides tool screenshots.
    const shows = (log: SessionSnapshot) => log.olderBefore != null || sessionMedia(log.events).length > 0;
    return sessionAttachments.length > 0 || logs.some(shows) ? logs : null;
  }, [selectedBot, selectedSession, sessionAttachments, earlier]);
  // Older history counts too: its pictures are reached only through the
  // grid's Load more, so the tab has to be there to press it.
  const libraryCount = (library.library?.docs.length ?? 0) + (library.library?.items.length ?? 0);
  const hasMoreTab =
    moreForTasks ||
    attachmentLogs !== null ||
    (!!selectedBot && (routines.routines.length > 0 || libraryCount > 0));

  const tabs = tabOrder({
    pr: hasPrTab,
    docs: hasDocsTab,
    issue: hasIssueTab,
    more: hasMoreTab,
    plan: hasPlanTab,
    tasks: !!selectedBot,
  });

  // One rule, read rather than written back: an explicit pick wins wherever it
  // still names a tab this session draws, and otherwise the derived default
  // stands in. Not written back, so switching to a session without a PR keeps
  // the reader's pick for when they switch to one that has it.
  const activeTab: PanelTab = panelTab && tabs.includes(panelTab) ? panelTab : selectedBot ? "tasks" : defaultTab;


  // Drops the Browser view's claim, `toggleSidebar`'s reason: a pane moved by
  // hand is the reader's.
  const togglePanel = () => {
    if (panelKey) panelHidForBrowser.current.delete(panelKey);
    setPanelOpen((prev) => !prev);
  };

  // Moves along the visible row, wrapping. Off `tabs` rather than `PANEL_TABS`,
  // so a session with no PR tab cycles through two and never lands on one that
  // isn't drawn.
  const stepTab = (delta: number) => {
    // A shut pane opens on its first tab, so the chord alone gets the reader
    // moving; ⌘E is what shuts it again.
    if (!panelShown) return pageOpen || !shownSession ? undefined : showPanel(tabs[0]);
    const from = tabs.indexOf(activeTab);
    // A bot's pane switches like the sidebar's project filter, which ticks on
    // the chord as on the tap and the swipe.
    if (selectedBot && tabs.length > 1) playSwipeTick();
    setPanelTab(tabs[(from + delta + tabs.length) % tabs.length]);
  };

  // Opens the tab without touching the selection, so a run the reader already
  // had expanded is still expanded when they come back to it.
  //
  // A subagent with a conversation of its own opens as a tab in the row
  // instead, the way a bot's task does; a background shell has nothing past
  // its call to show, so it keeps the panel. Only from the selected session's
  // own row: a pane or a lit task tab names a run this session does not hold.
  const openSubagent = (id: string) => {
    const run = subagents.find((r) => r.id === id);
    if (run && opensTab(run) && selectedSessionId && !stripOwner) {
      if (canOpenTab(run)) openSubagentTab(selectedSessionId, run);
      return;
    }
    setSelectedSubagentId(id);
    showPanel(selectedBot ? "tasks" : "more");
  };
  const openSubagentTab = (sessionId: string, run: { id: string; description: string | null; label: string | null }) => {
    const title = run.description ?? run.label ?? "Subagent";
    setSubagentTabs((prev) =>
      prev[sessionId]?.some((t) => t.id === run.id)
        ? prev
        : { ...prev, [sessionId]: [...(prev[sessionId] ?? []), { id: run.id, title }] },
    );
    setSubagentLit((prev) => ({ ...prev, [sessionId]: run.id }));
    setViewTabs((prev) => ({ ...prev, [sessionId]: "subagent" }));
  };
  const closeSubagentTab = (sessionId: string, id: string) =>
    setSubagentTabs((prev) => ({ ...prev, [sessionId]: (prev[sessionId] ?? []).filter((t) => t.id !== id) }));

  // An open session's own directory, since project- and local-scoped commands
  // differ per repo and a session can be running somewhere the picker isn't
  // pointed — a worktree, or a project switched away from since. The `@` picker
  // resolves against the same directory for the same reason, and off the same
  // expression so the two can't answer for different trees.
  const composerCwd = selectedSession?.cwd ?? projectPath;
  // What the `&` picker offers: the space's sessions in the repo this composer
  // is aimed at. The **space** is the same outer scope `visibleSessions` takes,
  // and for the same reason — a session another space is running must not be
  // nameable from here any more than it is drawable. The project filter is
  // deliberately not applied: that is a way of looking at the sidebar, where
  // this follows where the prompt is actually going, and the two come apart the
  // moment a session is open in a project the reader has filtered away.
  const composerProject = selectedSession?.projectPath ?? projectPath;
  const composerServer = composerProject ? serverOfPath(composerProject) : LOCAL;
  const { reachable: reachableSessions, refresh: refreshReachableSessions } = useReachableSessions(composerServer);
  const connectedServers = useServers();
  // In a bot's chat, `&` offers its own tasks, which run hidden and live in no
  // project the composer is on: every one still active, set-aside ones aside.
  const composerSessions = useMemo(
    () =>
      selectedBot
        ? crew.map((r) => r.item).filter((i) => !i.archived && !i.aside)
        : sessionIndexItems.filter(
        (i) =>
          sessionInSpace(projects, space, i.projectPath) &&
          (!composerProject || sameProject(i.projectPath, composerProject)) &&
          serverConnected(serverOfPath(i.projectPath)) &&
          canTagFrom(composerServer, i.sessionId, i.projectPath, reachableSessions),
      ),
    // `sameProject` follows `projects`, and `serverConnected` follows the list.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [selectedBot, crew, sessionIndexItems, projects, space, composerProject, composerServer, reachableSessions, connectedServers],
  );
  const { commands: slashCommands, loading: slashCommandsLoading } = useSlashCommands(
    composerCwd,
    harness,
  );
  // `true` wherever Dray has no answer: the list may not have landed, and pi
  // picks its own model when none is named. A warning drawn on a guess is worse
  // than none, so absence reads as capable.
  const modelTakesImages =
    models.find((m) => m.id === modelId)?.acceptsImages ?? true;

  // The panel's last writing turn may sit above the tail a transcript holds.
  // Read back for it only where the held turns record snapshots at all: a
  // session in a plain directory has nothing up there to find. Only while the
  // panel shows it, as `useChanges` reads only then.
  const olderWritesNeeded = useMemo(() => {
    const { ranges, newest } = writingTurns(selectedSession?.events ?? [], 2, true);
    return newest ? 2 - ranges.length : 0;
  }, [selectedSession?.events]);
  const olderWrites = useOlderWrites(
    selectedSessionId,
    selectedSession?.olderBefore,
    olderWritesNeeded,
    panelShown && activeTab === "changes",
  );
  const { baseline, head, previous } = useMemo(
    () => changeRange(selectedSession?.events ?? [], olderWrites),
    [selectedSession?.events, olderWrites],
  );

  // A pull request appears because something happened, and the thing that
  // happens is a turn — the agent running `gh pr create`, or the reader opening
  // one in a browser while a turn was in flight. Nothing else re-reads: the
  // panel's poll is gated on the PR tab being visible *and* active, and that tab
  // is hidden exactly while the answer is "no PR", so the one state that needed
  // rechecking was the only one that could never self-heal.
  //
  // The falling edge, not `!busy`, or an idle session re-asks on every unrelated
  // render — and the session id rides along because `busy` is the *selected*
  // session's: switching from a running session to an idle one drops it without
  // any turn having ended.
  const lastTurn = useRef({ sessionId: selectedSessionId, busy });
  const [turnsEnded, setTurnsEnded] = useState(0);
  useEffect(() => {
    const prev = lastTurn.current;
    lastTurn.current = { sessionId: selectedSessionId, busy };
    if (prev.sessionId !== selectedSessionId || !prev.busy || busy) return;
    pullRequests.reread();
    void prMarks.refresh();
    setTurnsEnded((n) => n + 1);
  }, [selectedSessionId, busy, pullRequests.reread, prMarks.refresh]);

  // The same reads, mid-turn, where Claude Code says what moved: an agent that
  // opens a PR and then spends minutes on CI no longer hides it until the turn
  // ends. Marks for any session, since a row's glyph is on screen whichever is
  // selected; the panel and the handoff row for the selected one alone.
  const indexRef = useRef(sessionIndexItems);
  indexRef.current = sessionIndexItems;
  useEffect(
    () =>
      repoChanged.subscribe(({ sessionId, pullRequest }) => {
        if (pullRequest) {
          const repo = indexRef.current.find((i) => i.sessionId === sessionId)?.projectPath;
          if (repo) prMarks.refreshRepo(repo);
          else prMarks.refreshAfterWrite();
        }
        if (sessionId !== selectedSessionId) return;
        refreshWorkStatus();
        if (pullRequest) pullRequests.reread();
      }),
    [selectedSessionId, prMarks.refreshRepo, prMarks.refreshAfterWrite, pullRequests.reread, refreshWorkStatus],
  );

  // A doc arriving on screen is re-read, because the watcher behind `DocsPanel`
  // only ever holds the *selected* session's files: anything written while the
  // reader was somewhere else was written unwatched. A turn ending needs no
  // rule of its own — the agent's write is exactly what the watcher sees.
  //
  // One value rather than three conditions: opening the tab, stepping to another
  // chip and switching session all put a different file in front of the reader,
  // and each wants the same read. A dirty draft is flagged rather than replaced,
  // so this cannot eat an edit, and a doc whose first read is still out is
  // skipped, which is what stops opening the tab reading the same file twice.
  const shownDoc =
    panelShown && activeTab === "docs" ? `${selectedSessionId}\n${activeDocPath}` : null;
  useEffect(() => {
    if (shownDoc) refreshActiveDoc(selectedSessionId);
  }, [shownDoc]);

  // From the sidebar's own per-repo read, not a fourth git call: once a pull
  // request exists the panel is where it is acted on, and a Create PR button
  // beside it would open a duplicate.
  //
  // An *open* one, and the check is explicit now that the marks carry merged
  // ones too: a branch whose PR has landed and is being worked on again wants
  // Create PR back. Nothing else usually offers it there — a merged branch is
  // level with its base, which `handoff` reads as nothing to open — but the two
  // answer different questions and folding them cost the button in the one case
  // it was wanted.
  const sessionHasPr = markHere?.state === "OPEN";

  // What tells the git-backed views to re-read — cache keys, not counts. The
  // tree, the commit logs and the file list move at a turn's end, since what an
  // agent commits or creates mid-turn can wait for it; a working-tree diff also
  // moves as each tool finishes, which is the only kind of event that writes.
  // Keyed on every event, a 20-tool turn cost ~200 `git` spawns per view.
  const turnRevision = String(turnsEnded);
  const lastTool = useMemo(
    () => lastToolResult(selectedSession?.events ?? []),
    [selectedSession?.events],
  );
  const writeRevision = `${lastTool}:${turnsEnded}`;

  // Both panel bodies are presentational, and their hooks live here for the
  // same reason: the tab row needs what they know before either tab is opened —
  // whether a PR tab exists at all, and which refresh the one shared button
  // should run.
  const changesData = useChanges(
    selectedSession?.cwd ?? "",
    baseline,
    head,
    writeRevision,
    panelShown && activeTab === "changes",
    busy,
  );
  // A turn that has written nothing yet shows the last turn that did, so
  // sending a question doesn't blank the diff it is asking about — nor does the
  // turn's end, whose first paint is a live preview that may predate the write.
  // A finished turn not read at all waits instead: standing the previous diff
  // in there would flash a turn the reader didn't ask about on a cold open.
  const currentEmpty = head
    ? changesData.changes?.files.length === 0
    : !changesData.changes?.files.length;
  // Frozen, so this reads once and is cached.
  const previousData = useChanges(
    selectedSession?.cwd ?? "",
    previous?.baseline ?? null,
    previous?.head ?? null,
    turnRevision,
    panelShown && activeTab === "changes" && currentEmpty,
    false,
  );
  // A failed read keeps its own range, so its error isn't hidden.
  const shownChanges =
    previousData.changes && !changesData.error && currentEmpty ? previousData : changesData;

  // One button, so the tab decides what it re-reads. Subagents has nothing to
  // fetch, so it gets none rather than a button that does nothing.
  const issueRefresh = { onRefresh: issueData.refresh, loading: issueData.loading };
  const docsRefresh = {
    onRefresh: () => refreshActiveDoc(selectedSessionId),
    loading: activeDoc?.body.status === "loading",
  };
  const panelRefresh =
    activeTab === "changes"
      ? { onRefresh: changesData.refresh, loading: changesData.loading }
      : activeTab === "pr"
        ? { onRefresh: pullRequests.refresh, loading: pullRequests.loading }
        : activeTab === "issue"
          ? issueRefresh
          : activeTab === "docs"
            ? docsRefresh
            : null;

  // The PR tab names its pull request, merged too: its glyph, or the
  // checks spinner while they run, and its number. Read off the sidebar's mark,
  // which its own poll keeps current, so this costs no `gh` call; the panel's
  // read polls only while its tab is open. Several live PRs keep the count.
  const prFace =
    markHere && !prBadgeCount(pullRequests.prs)
      ? {
          icon:
            markHere.state === "OPEN" && markHere.checksState === "RUNNING" ? (
              <CircleDashed
                className="size-3.5 shrink-0 animate-spin text-accent-command [animation-duration:3s]"
                strokeWidth={1.5}
                aria-label="Checks running"
              />
            ) : (
              <PrStateIcon pr={markHere} />
            ),
          label: `#${markHere.number}`,
        }
      : null;

  // Same order the sidebar draws, so the walk matches the list even when the
  // sidebar is collapsed and there is nothing on screen to follow — project
  // list included, since that is what orders the groups it steps through.
  const staleCount = useStaleCount(searchedSessions);
  const sidebarOrder = useMemo(
    () =>
      sortSessions(
        searchedSessions,
        projects,
        // The same reading the sidebar groups by, and withheld on the same list
        // — the walk has to step the runs the eye is looking at.
        archivedShown ? undefined : { statusBySession, asking: sidebarAsking, prFor: prMarks.prFor },
        archivedShown,
        archivedShown ? [] : spaceGroups,
      ),
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `staleCount` is the clock's part of the answer
    [searchedSessions, projects, archivedShown, statusBySession, sidebarAsking, prMarks.prFor, spaceGroups, staleCount],
  );
  // What ⌘⇧↑/↓ and the jump digits walk: the bots' chats first, as the sidebar
  // draws them above every project, then the sidebar's own order. Settled rows
  // alone with those up, since a bot opens by leaving them.
  const ordered = useMemo(
    () => [...(archivedShown ? [] : botList.flatMap((b) => (b.session ? [b.session] : []))), ...sidebarOrder],
    [archivedShown, botList, sidebarOrder],
  );

  // Wraps downward only. Falling off the bottom returns to the newest session,
  // which is where a walk through the whole list wants to end up; the top holds
  // instead, since arriving at the oldest session by pressing *up* past the
  // newest one reads as a mistake rather than as a wrap.
  //
  // Two chords walk it at two grains. ⌘⇧ steps every row; ⌘⌥ steps `units`,
  // where a group's run is one step — so from inside a group it lands on the
  // next group, or on the row past the last one, and enters a group on its
  // first pane.
  const stepTarget = (units: SessionIndexItem[][], delta: number, current: string | null) => {
    if (units.length === 0) return;
    const from = units.findIndex((u) => u.some((i) => i.sessionId === current));
    // No selection is the empty composer — either direction enters at the top.
    const next =
      from === -1
        ? 0
        : delta > 0
          ? (from + 1) % units.length
          : Math.max(from - 1, 0);
    return units[next][0].sessionId;
  };
  // The drafts view's rows, in the order it draws them.
  const draftRows = useMemo(
    () =>
      placeDrafts([], sidebarDrafts, projects).flatMap((run) =>
        run.kind === "drafts" ? run.drafts : [],
      ),
    [sidebarDrafts, projects],
  );
  const stepThrough = (units: SessionIndexItem[][], delta: number) => {
    const id = stepTarget(units, delta, selectedSessionId);
    if (id && id !== selectedSessionId) void handleSelectSessionIndexItem(id);
  };
  // Where ⌘⇧↑/↓ last landed. Neighbours are warmed only while the selection is
  // still there, so a click elsewhere lets them go and a mouse open warms none.
  const [steppedTo, setSteppedTo] = useState<string | null>(null);
  // Set while the step modifiers warmed rows and no arrow has followed yet.
  const armedRef = useRef(false);
  // The walk steps whichever view the sidebar shows.
  const stepRow = (delta: number) => {
    const rows = draftsShown
      ? draftRows.map((d) => ({ id: d.id, draft: true }))
      : ordered.map((i) => ({ id: i.sessionId, draft: false }));
    if (rows.length === 0) return;
    const from = rows.findIndex((r) => r.id === (openDraftId ?? selectedSessionId));
    const target =
      rows[from === -1 ? 0 : delta > 0 ? (from + 1) % rows.length : Math.max(from - 1, 0)];
    if (target.draft) return openDraft(target.id);
    armedRef.current = false;
    setSteppedTo(target.id);
    if (target.id !== selectedSessionId) void handleSelectSessionIndexItem(target.id);
  };
  // After a pause, so a held chord does not read every row it passes. Two
  // presses either way, wrap and top hold included.
  useEffect(() => {
    if (!steppedTo || steppedTo !== selectedSessionId) {
      setNeighbours([]);
      return;
    }
    const timer = setTimeout(() => {
      const at = ordered.findIndex((i) => i.sessionId === steppedTo);
      if (at === -1) return setNeighbours([]);
      setNeighbours(
        [1, 2, -1, -2]
          .map((d) => ordered[d > 0 ? (at + d) % ordered.length : Math.max(at + d, 0)].sessionId)
          .filter((id) => id !== steppedTo),
      );
    }, 150);
    return () => clearTimeout(timer);
    // `setNeighbours` is rebuilt every render; these are what move the set.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [steppedTo, selectedSessionId, ordered]);
  // Holding the step chords' modifiers is the reader about to walk, so the
  // rows one press away are warmed before the first arrow. Any other key under
  // them was not a walk and drops what was warmed; letting go with no arrow
  // pressed hands them back to the sweep. Skipped mid-walk, where the
  // two-either-way set above already covers it.
  const prevChord = useChord("session.prev");
  const nextChord = useChord("session.next");
  const stepKeysRef = useRef({ arm: () => {}, drop: () => {}, release: () => {} });
  stepKeysRef.current = {
    arm: () => {
      if (draftsShown || ordered.length === 0) return;
      if (steppedTo && steppedTo === selectedSessionId) return;
      const at = ordered.findIndex((i) => i.sessionId === selectedSessionId);
      armedRef.current = true;
      setNeighbours(
        at === -1
          ? [ordered[0].sessionId]
          : [ordered[(at + 1) % ordered.length], ordered[Math.max(at - 1, 0)]]
              .map((i) => i.sessionId)
              .filter((id) => id !== selectedSessionId),
      );
    },
    drop: () => {
      armedRef.current = false;
      setSteppedTo(null);
      dropNeighbours();
    },
    release: () => {
      if (!armedRef.current) return;
      armedRef.current = false;
      setNeighbours([]);
    },
  };
  useEffect(() => {
    const chords = [prevChord, nextChord].filter(
      (c): c is Chord => !!c && (c.meta || c.shift || c.alt),
    );
    if (chords.length === 0) return;
    const modifier = (e: KeyboardEvent) => ["Meta", "Control", "Shift", "Alt"].includes(e.key);
    const holds = (e: KeyboardEvent, c: Chord) =>
      (e.metaKey || e.ctrlKey) === c.meta && e.shiftKey === c.shift && e.altKey === c.alt;
    // `useHotkey`'s own match, so a step it fires is never read as another key.
    const steps = (e: KeyboardEvent, c: Chord) =>
      e.key.toLowerCase() === c.key.toLowerCase()
      || (c.alt && c.key.length === 1 && e.code === `Key${c.key.toUpperCase()}`)
      || (c.code !== undefined && e.code === c.code);
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.repeat || !chords.some((c) => holds(e, c))) return;
      if (modifier(e)) return stepKeysRef.current.arm();
      if (!chords.some((c) => steps(e, c))) stepKeysRef.current.drop();
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (modifier(e)) stepKeysRef.current.release();
    };
    document.addEventListener("keydown", onKeyDown);
    document.addEventListener("keyup", onKeyUp);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("keyup", onKeyUp);
    };
  }, [prevChord, nextChord]);
  // Holding the jump modifier numbers the first ten rows; a digit under it
  // selects one. On `window` in the capture phase, ahead of every `useHotkey`:
  // those accept ⌃ as ⌘, so ⌃1 would also flip to the Chat view, and ⌥1 would
  // type "¡" into the composer. Not `useDigitHotkey`, which has no hold.
  const jumpRef = useRef({ rows: (): string[] => [], go: (_id: string) => {} });
  jumpRef.current = {
    rows: () => (draftsShown ? [] : ordered.slice(0, 10).map((i) => i.sessionId)),
    go: (id) =>
      goToSession(() => {
        if (id !== selectedSessionId) void handleSelectSessionIndexItem(id);
      }),
  };
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const hide = () => {
      clearTimeout(timer);
      timer = undefined;
      showJumpBadges(null);
    };
    const modifier = (e: KeyboardEvent) => ["Meta", "Control", "Shift", "Alt"].includes(e.key);
    const onKeyDown = (e: KeyboardEvent) => {
      const mods = modsFor("session.jump");
      if (hotkeysSuspended() || !sameMods(heldMods(e), mods)) return hide();
      const slot = digitSlot(e.code);
      if (slot !== null) {
        if (registryHolder(mods, slot)) return hide();
        e.preventDefault();
        e.stopPropagation();
        // The numbers on screen, not today's order, or a row that moved while
        // the modifier was held opens a session other than the one it wears.
        const id = (jumpBadges() ?? jumpRef.current.rows())[slot];
        hide();
        if (id) jumpRef.current.go(id);
        return;
      }
      if (!modifier(e)) return hide();
      // Long enough that a quick chord never flashes the numbers.
      timer ??= setTimeout(() => showJumpBadges(jumpRef.current.rows()), 300);
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (modifier(e)) hide();
    };
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("keyup", onKeyUp, true);
    // A modifier released in another app sends no keyup here.
    window.addEventListener("blur", hide);
    return () => {
      hide();
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("keyup", onKeyUp, true);
      window.removeEventListener("blur", hide);
    };
  }, []);
  // Headings, not split groups: with no grid on screen the chord used to be
  // ⌘⇧ under another name, stepping one row at a time and never reaching the
  // next project the way its own label promised.
  const units = useMemo(
    () =>
      sessionUnits(
        searchedSessions,
        projects,
        archivedShown ? undefined : { statusBySession, asking: sidebarAsking, prFor: prMarks.prFor },
        archivedShown,
        archivedShown ? [] : spaceGroups,
      ),
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `staleCount` is the clock's part of the answer
    [searchedSessions, projects, archivedShown, statusBySession, sidebarAsking, prMarks.prFor, spaceGroups, staleCount],
  );
  const stepGroup = (delta: number) => stepThrough(units, delta);

  // A click on a markdown path in the transcript, which is the one route in.
  // Off the counter rather than off `docs.length`, since reopening a file that
  // is already open leaves the list unchanged and still has to bring the pane
  // forward.
  //
  // The pick moves as well as the pane, and has to, for the same reason
  // `usePullRequest`'s `onOpened` writes one: `activeTab` honours a standing
  // pick over the derived default.
  const lastOpened = useRef(docsOpened);
  useEffect(() => {
    if (docsOpened === lastOpened.current) return;
    lastOpened.current = docsOpened;
    showPanel("docs");
  }, [docsOpened, showPanel]);

  // The same signal for the other half of a file link: a path that is not
  // markdown opens in the Files view, which is a whole column rather than a
  // pane, so this flips the view instead of opening one. A counter for the
  // docs panel's reason — reopening a file already on screen leaves the list
  // unchanged, so only a count of *clicks* can say the reader asked.
  const lastFileOpened = useRef(filesOpened);
  useEffect(() => {
    if (filesOpened === lastFileOpened.current) return;
    lastFileOpened.current = filesOpened;
    if (!pageOpen) setViewTab("files");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [filesOpened]);

  // An issue tag clicked in a prompt takes the column to the issues page and
  // opens the pane on it. Installed once: nothing here is per-session, and the
  // reader's place in the conversation is kept the way every other trip to this
  // page keeps it — the session stays selected and is still there on the way
  // back.
  useEffect(() => {
    setIssueOpener((issue) => {
      // A pull request tagged from the `#` menu is no issue to open here.
      if (prRepoSlug(issue.url)) return openLink(issue.url);
      // A GitHub issue opened from the Linear list would sit beside a list
      // about something else: the page moves to the issue's own repo.
      const repo = issueRepo(issue);
      if (repo && readIssueTracker() !== "github") {
        setIssueRepo(repo);
        setIssueTracker("github");
      }
      const tracker = trackerOf(issue.identifier);
      if (isPluginTracker(tracker) && trackerPlugin(tracker)) setIssueTracker(tracker);
      setPickedIssue(issue);
      setPage("issues");
    });
    return () => setIssueOpener(null);
  }, []);

  // A link in the transcript opens as a new tab in the titlebar's row and
  // flips the main column to the Browser view, leaving the side panel alone.
  // A task lit in a bot's row is no exception: the row is the bot's, so the
  // page lands in the bot's browser and the bot's chat is lit to show it.
  // ⌘-click, or no session to hold one, goes to the system browser.
  useEffect(() => {
    setLinkOpener((url, { external, from }) => {
      if (!selectedSessionId || !browserSession) {
        void reachableUrl(null, url, from ?? LOCAL)
          .then((reached) => openUrl(reached))
          .catch(console.error);
        return;
      }
      // The session is named outright: the read lands after an await, and by
      // then the reader may be on another session whose pane must stay put.
      const sessionId = selectedSessionId;
      const row = rowOf(sessionId);
      const browser = row === sessionId ? browserSession : (botBrowser(bots, sessionIndexItems, row) ?? row);
      const gen = navGen.current;
      // Forwarded off the clicked session's machine, which a bot's task need
      // not share with the bot.
      void reachableUrl(sessionId, url, from ?? serverOfSession(sessionId)).then(
        (reached) => {
          if (external) return void openUrl(reached).catch(console.error);
          void openInBrowser(browser, reached, true)
            .then(() => {
              trackBrowserOpen(reached);
              if (row === sessionId) return setBrowserWanted(sessionId);
              if (gen !== navGen.current) return;
              setBrowserWanted(row);
              void handleSelectSessionIndexItem(row);
            })
            .catch(() => {
              // Answered by the system browser, so the pane has nothing to say.
              clearOpenError(browser);
              void openUrl(reached).catch(console.error);
            });
        },
        // A failed forward has no tab to report in, and the raw URL would
        // open this Mac's port instead, so the reason goes to the composer.
        (e: unknown) => {
          if (gen === navGen.current) setError(String(e));
        },
      );
    });
    return () => setLinkOpener(null);
  }, [selectedSessionId, browserSession, rowOf, bots, sessionIndexItems, handleSelectSessionIndexItem, navGen, setError]);

  // An element picked in the page lands in that session's draft, and the
  // composer is brought on screen to show it — off the full view and onto
  // Chat, since the composer is hidden there.
  useEffect(() => {
    setPickHandler((sessionId, element) => {
      if (!element) return;
      appendToDraft(sessionId, describePick(element));
      if (sessionId !== selectedSessionId) return;
      if (viewTab === "browser") setViewTab("chat");
      focusComposer();
    });
    return () => setPickHandler(null);
  }, [selectedSessionId, viewTab, setViewTab]);

  // Every way of arriving at a session, so none of them can forget to leave the
  // issues page. The two sidebar buttons closed it and the chords beside them
  // did not, which made ⌘N and ⌘⇧↑/↓ look inert: they moved the selection under
  // a column still full of issues, and the change only showed up on the way
  // back. The page itself is left as it was — its filters and its scroll come
  // back with it — so this is a navigation, not a dismissal. Settings cover the
  // whole window, so they close too.
  const goToSession = (go: () => void) => {
    setPage(null);
    closeSettings();
    setOpenDraftId(null);
    go();
  };

  /// The new-task composer, carrying a draft's text and picks.
  const openDraft = (id: string) => {
    const draft = getDraft(id);
    if (!draft) return;
    goToSession(() => {
      restoreDraftControls(draft);
      writeDraft(draftKey(id), draft.prompt);
      setOpenDraftId(id);
    });
  };

  /// Moves the whole window to another space. The screen catches up in the
  /// effect below, which answers for every way membership can change and not
  /// only for this one.
  ///
  /// Notices go here rather than there: a card raised before the switch names a
  /// session the reader has just put away, and clicking it would open that
  /// transcript. They are transient anyway, so dropping one costs a glance at
  /// something the sidebar still marks.
  ///
  /// Kept only where the session can be *shown* to belong here — `allowedInSpace`,
  /// the same reading `announce` makes, since a card and a banner say the same
  /// sentence. A settled session is in neither list the moment the reader is on
  /// the live one, so matching on the index alone kept exactly the cards nobody
  /// could account for.
  const changeSpace = (next: string | null) => {
    setStoredSpace(next);
    // Resetting the filter is leaving it, so its pick is recorded here too —
    // without this a space switch is the one way out of a filter that forgets
    // what was open in it. Nothing is restored: the effect below closes a
    // transcript that falls outside the space being entered.
    filterSelection.current[projectFilter ?? ""] = currentPick();
    filterGen.current++;
    setProjectFilter(null);

    for (const notice of getNotices()) {
      const path =
        sessionIndexItems.find((i) => i.sessionId === notice.sessionId)?.projectPath ??
        sessions.find((s) => s.sessionId === notice.sessionId)?.projectPath ??
        null;
      if (!allowedInSpace(projects, next, path)) {
        dismissNotice(notice.sessionId, notice.kind);
      }
    }
  };

  /// What was selected the last time each project filter was up, keyed by the
  /// filter's own value (`""` for All Projects).
  ///
  /// A filter is a place the reader works in, not a view of one list: a session
  /// picked while looking at everything is not the session they left open in a
  /// project, so coming back to a filter has to come back to its own pick.
  ///
  /// In memory only, where the filter itself is persisted — a remembered id
  /// from a previous run would open a transcript nobody asked for on the first
  /// switch after launch, so the entry is written on the way out of a filter
  /// and nowhere else.
  const filterSelection = useRef<Record<string, FilterPick>>({});
  /// What is open, as a filter remembers it. A bot by its id rather than its
  /// chat's: a bot with no chat yet has no session to name, and an agent
  /// switch moves its chat to a new one. A settled chat is no longer the bot's,
  /// so it is remembered as itself.
  const currentPick = (): FilterPick => {
    const settled = sessionIndexItems.find((i) => i.sessionId === selectedSessionId)?.archived;
    const bot = selectedSessionId
      ? !settled && selectedBotId
      : projectPath && botAt(bots, projectPath)?.id;
    if (bot) return { bot };
    return selectedSessionId ? { session: selectedSessionId } : null;
  };
  /// Bumped at every filter move, at call time, so a read across an await can
  /// tell the filter moved under it. Rendered state is a render behind.
  const filterGen = useRef(0);
  /// The session open a run of filter steps is holding back, and the selection
  /// generation it was set under.
  const filterNav = useRef<{ timer: ReturnType<typeof setTimeout>; nav: number } | null>(null);

  /// Drops a session from every filter's memory, so a filter cannot reopen a
  /// transcript the reader has just put away.
  ///
  /// Settling alone calls it. A deleted session is gone from the index, which
  /// is what `changeProjectFilter` judges a remembered id against — so delete
  /// needs nothing here, and calling it there would only lose the memory on a
  /// delete that *failed*.
  const forgetFilterSelection = (sessionId: string) => {
    for (const key of Object.keys(filterSelection.current)) {
      const pick = filterSelection.current[key];
      if (pick && "session" in pick && pick.session === sessionId) filterSelection.current[key] = null;
    }
  };

  /// Moves the sidebar's scope, and takes the selection and the composer with it.
  ///
  /// The composer follows because a new task started while looking at one
  /// project belongs to that project — All Projects names none, so it leaves
  /// the pick where it is rather than clearing it.
  ///
  /// A remembered session is only restored where the list still holds it under
  /// the new filter: it can have been settled, deleted, or moved out of the
  /// space since, and the empty composer is the right answer for all three.
  ///
  /// The list moves at once but the session waits for the clicks to stop:
  /// opening one per step is what lagged a quick run through the projects.
  /// Mid-run the selection still belongs to the filter the run left, so only
  /// the first step records it.
  const changeProjectFilter = (next: string | null) => {
    if (next === projectFilter) return;
    // A selection made since the last step ends the run, so it is kept.
    const run = filterNav.current;
    if (!run || run.nav !== navGen.current) {
      filterSelection.current[projectFilter ?? ""] = currentPick();
    }
    const gen = ++filterGen.current;
    setProjectFilter(next);
    if (next) selectLastUsed(next);

    clearTimeout(run?.timer);
    const nav = navGen.current;
    const timer = setTimeout(() => {
      filterNav.current = null;
      // Something else moved the filter or the selection meanwhile.
      if (gen !== filterGen.current || nav !== navGen.current) return;
      // Through the ref: this render's index and handlers are 150ms stale, and
      // a stale `handleNewSession` puts the previous project's branch back.
      openFilterSessionRef.current(next);
    }, 150);
    filterNav.current = { timer, nav };
  };

  const openFilterSession = (next: string | null) => {
    const pick = filterSelection.current[next ?? ""] ?? null;
    // A bot is no project and the sidebar draws it under every filter. Not
    // while the settled list is up, which has no bots and `openBot` would leave.
    const bot = pick && "bot" in pick && !archivedShown ? bots.find((b) => b.id === pick.bot) : undefined;
    if (bot) return openBot(bot);
    const remembered = pick && "session" in pick ? pick.session : null;
    // A task lit in a bot's row is restorable under any filter, like the bot.
    const restorable =
      remembered &&
      sessionIndexItems.some(
        (i) =>
          i.sessionId === remembered &&
          (!next || sameProject(i.projectPath, next) || inBotTree(bots, sessionIndexItems, remembered)),
      );
    goToSession(() => {
      if (restorable) void handleSelectSessionIndexItem(remembered);
      else handleNewSession();
    });
  };
  const openFilterSessionRef = useRef(openFilterSession);
  openFilterSessionRef.current = openFilterSession;

  /// Opens a session named by a notice or a banner, which can be in any project,
  /// and takes the filter to it — or the sidebar shows no row selected.
  ///
  /// Only once the select has landed: a rollback puts the old session back, and
  /// following that would undo a filter switch the reader just made. A detached
  /// project has no filter entry, so its session widens to All Projects. And
  /// only where no filter or space switch landed during the read — everything
  /// below is the click-time render's, and would undo that switch.
  const openFromNotice = async (sessionId: string) => {
    const previous = currentPick();
    const gen = filterGen.current;
    const selecting = handleSelectSessionIndexItem(sessionId);
    // Past this select's own move, so any later one is somebody else's.
    const nav = navGen.current;
    if (!(await selecting) || !projectFilter) return;
    if (gen !== filterGen.current) return;
    const path = (await indexItem(sessionId))?.projectPath;
    if (gen !== filterGen.current || nav !== navGen.current) return;
    // Outside the space, the space effect below closes it instead.
    if (!path || sameProject(path, projectFilter) || !sessionInSpace(projects, space, path)) return;
    const next = spaceProjects.some((p) => p.path === path) ? path : null;
    filterSelection.current[projectFilter] = previous;
    filterGen.current++;
    setProjectFilter(next);
    if (next) handleSelectProject(next);
  };

  /// A session's index entry from the loaded side, else from the backend: the
  /// sidebar holds one side of the settled split, and a notice can name a
  /// session on the other.
  const indexItem = async (id: string) =>
    sessionIndexItems.find((i) => i.sessionId === id) ??
    (await invoke<SessionIndexItem | null>("session_index_item", { sessionId: id }).catch(
      () => null,
    ));

  /// A notice or banner click. A hidden session draws its cards beside its parent,
  /// so it opens the parent — where the parent still exists.
  const openNotice = async (id: string) => {
    // Claimed by bumping before the lookups, so any move landing during them —
    // a click, a filter switch, a second notice — wins and this gives up.
    const nav = ++navGen.current;
    const gen = filterGen.current;
    const item = await indexItem(id);
    // A bot's sub-task whose parent is settled or deleted opens where it was adopted.
    const up = item?.hidden ? (item.adoptedBy ?? item.parentSessionId) : null;
    const parent = up ? await indexItem(up) : null;
    if (nav !== navGen.current || gen !== filterGen.current) return;
    await openFromNotice(parent?.sessionId ?? id);
  };

  // A ref, since the listener is registered once and the handler reads state.
  const openFromNoticeRef = useRef(openNotice);
  openFromNoticeRef.current = openNotice;
  // The reader clicked a desktop banner. Rust has already raised the window.
  useEffect(() => {
    const unlisten = listen<string>("notification_activated", (event) => {
      goToSession(() => void openFromNoticeRef.current(event.payload));
    });
    return () => void unlisten.then((f) => f());
    // `goToSession` only closes pages through stable setters.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  /// Declares a space, and reports it only where one is actually made.
  ///
  /// The check is duplicated outside the updater rather than read from inside
  /// it, and that is the point: React may call an updater twice, so a report in
  /// there would count one space as two. Judged against `spaces`, the union —
  /// re-declaring a name some project already carries as a tag is not a new
  /// space to the reader, whatever the declared half of the list says.
  const createSpace = (name: string) => {
    setDeclaredSpaces((prev) => (prev.includes(name) ? prev : [...prev, name]));
    if (!spaces.includes(name)) trackFeature("space_created");
  };

  /// Steps a space one place in the order the switcher walks.
  ///
  /// The **whole** list goes down, not the declared half of it: order is the
  /// declared list, and a space carried only by a project's tag has no place in
  /// it yet — so a name is declared here on the way past, which is the only way
  /// it can have somewhere to be moved to. Membership is untouched either way,
  /// since the tag on the project is what records that.
  const moveSpaceBy = (name: string, delta: number) =>
    setDeclaredSpaces(moveSpace(spaces, name, delta));

  /// Renames a space wherever it is written down: every project carrying the
  /// tag, the declared list, and the reader's own pick.
  ///
  /// The tags move first and in **one** call, and the local record follows only
  /// once that lands. A loop of writes with the record updated up front left
  /// half-renamed tags beside a list claiming the rename was done, which is a
  /// disagreement nothing on screen could explain.
  const renameSpace = async (from: string, to: string) => {
    if (!(await retagSpace(from, to))) return;
    setDeclaredSpaces((prev) => [...new Set(prev.map((s) => (s === from ? to : s)))]);
    // Groups are filed by the space's name, so they follow it — left tagged
    // with the old one they would vanish, and come back under a later space
    // that happened to take the name.
    setGroups((prev) => prev.map((g) => (g.space === from ? { ...g, space: to } : g)));
    void renameSpaceProfile(from, to);
    if (storedSpace === from) setStoredSpace(to);
  };

  /// Removes a space and files its projects under none. The projects and their
  /// sessions are untouched — a space is a way of looking at them, so losing one
  /// costs the view and never the work.
  const removeSpace = async (name: string) => {
    if (!(await retagSpace(name, null))) return;
    setDeclaredSpaces((prev) => prev.filter((s) => s !== name));
    // Its groups go where its projects go: under none, which is every project.
    setGroups((prev) => prev.map((g) => (g.space === name ? { ...g, space: null } : g)));
    void renameSpaceProfile(name, null);
    if (storedSpace === name) changeSpace(null);
  };

  /// Keeps what is *on screen* inside the active space — the composer's project
  /// and the open transcript, neither of which the sidebar's filtering reaches.
  ///
  /// An effect rather than three lines inside the switcher, because switching
  /// is not the only way a session leaves the space it was in: filing a project
  /// into another space or detaching it moves the same boundary, and a stale
  /// notification opening a session moves the reader across it. Written as
  /// "what is showing must be in the space" rather than as a list of the ways
  /// it stops being, each of which was its own bug.
  ///
  /// The project is judged first and independently: a space holding nothing is
  /// an ordinary state, and clearing the pick there is what stops the composer
  /// starting a task in a project the reader can no longer see.
  ///
  /// A session whose project neither the index nor the loaded snapshot can name
  /// is left alone. That is "we cannot tell", not "it is elsewhere", and
  /// closing a transcript on a guess is worse than drawing one a moment longer.
  ///
  /// **Layout, not effect**: an ordinary effect runs after the browser paints,
  /// so the switch drew one frame of the transcript being switched away from.
  /// A frame is nothing to a reader who chose to switch and everything to the
  /// room watching them share the screen, which is the whole reason spaces
  /// exist. The body is two array scans, which is what makes blocking paint on
  /// it affordable.
  useLayoutEffect(() => {
    // A bot's folder is in no space and every space: it is no project. So is
    // the No project pick.
    if (
      projectPath &&
      !botAt(bots, projectPath) &&
      !isProjectless(projectPath) &&
      !(isAttachPick(projectPath)
        ? checkoutsOf(spaceProjects, projectPath).length
        : spaceProjects.some((p) => p.path === projectPath))
    ) {
      handleSelectProject(spaceProjects[0]?.path ?? null);
    }

    if (!selectedSessionId) return;
    const openPath =
      selectedSession?.projectPath ??
      sessionIndexItems.find((i) => i.sessionId === selectedSessionId)?.projectPath;
    // A bot's chat and its tasks belong to every space: a bot hands work to any
    // project, and a task opened from its Tasks tab must not be closed again.
    // A settled task lit in its bot's row is in no loaded index, so the row
    // says what `inBotTree` cannot.
    if (
      openPath &&
      !strip?.lit &&
      !inBotTree(bots, sessionIndexItems, selectedSessionId) &&
      !sessionInSpace(projects, space, openPath)
    ) {
      goToSession(handleNewSession);
    }
    // The membership question and its two answers. `handleSelectProject` and
    // `handleNewSession` are rebuilt every render, so listing them would run
    // this on every one.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [space, projects, spaceProjects, projectPath, selectedSessionId, selectedSession, sessionIndexItems, bots, strip?.lit]);

  /// The sidebar's own "New space", which is a request for the field rather
  /// than for a space — naming it is Settings' job, so this only opens the tab.
  const openNewSpace = () => {
    setSettingsTab("spaces");
    setNamingSpace(true);
    setSettingsOpen(true);
  };

  /// Where a task for a GitHub or GitLab `issue` can run: its repo's checkouts, then a
  /// clone stand-in on each machine with none. Null for a Linear issue, which
  /// names no repository, so the reader picks a project.
  const issueMachines = (issue: IssueRef): PrMachines | null => {
    const remote = issueRemote(issue);
    if (!remote) return null;
    return repoMachines(
      remote,
      () => false,
      (real, clones) => projectForIssue(real, issue)?.path ?? clones[0]?.path ?? "",
    );
  };
  /// Starts a task for `issue` from the issues page without leaving it. It
  /// runs in `where` (a checkout or a clone stand-in), else the issue's own
  /// checkout, cloned into `~/dray` where there is none. The prompt is the
  /// issue's tag, link and body, with the reader's note last; the task is
  /// linked to the issue and lands in the sidebar on `session_created`.
  const startIssueTask = async (
    issue: IssueRef,
    note = "",
    picks?: IssuePicks,
    where?: string | null,
    onCloning: (line: string | null) => void = () => {},
  ) => {
    const machines = issueMachines(issue);
    const pick = machines
      ? where && machines.projects.some((p) => p.path === where)
        ? where
        : machines.initial
      : where;
    if (!pick) throw new Error("Pick a project for this issue first.");
    const slug = issueSlug(issue);
    const remote = issueRemote(issue);
    const made =
      machines?.clones.includes(pick) && slug && remote
        ? await makeCheckout({ kind: "clone", slug, server: serverOfPath(pick) }, remote, onCloning)
        : { path: pick };
    if ("error" in made) throw new Error(made.error);
    const body = await readIssueDetail(issue).then((d) => d.description, () => null);
    const { useWorktree: worktree, ...rest } = await usablePicks(serverOfPath(made.path), picks ?? lastTaskPicks());
    const words = [issue.tracker, issue.identifier, made.path, rest.harness, note].join("|");
    const args = {
      prompt: issuePrompt(issue, body, note),
      attachmentPaths: [],
      ...rest,
      cwd: made.path,
      branch: null,
      useWorktree: worktree,
      worktreeName: null,
      baseRef: null,
      isNewSession: true,
      issueIds: [issue.identifier],
      device: DEVICE,
      sentAt: localNow(),
    };
    await startOnce("issue", words, serverOfPath(made.path), (sessionId) => invoke("send_msg", { sessionId, ...args }));
  };
  /// Fix on a base's failed app (#2015): a task on This Mac in the repo's
  /// checkout, cloned into `~/dray` where there is none, told the app, its
  /// build and the error, and how to mend the base with `dray sandbox`. Opens it.
  const startBaseFix = async (fix: BaseFix) => {
    const remote = `github.com/${fix.repo}`.toLowerCase();
    const here = projects.find((p) => serverOfPath(p.path) === LOCAL && p.remote?.toLowerCase() === remote);
    const made = here ? { path: here.path } : await makeCheckout({ kind: "clone", slug: fix.repo, server: LOCAL }, remote, () => {});
    if ("error" in made) throw new Error(made.error);
    const { useWorktree: worktree, ...rest } = await usablePicks(LOCAL, lastTaskPicks());
    const sessionId = crypto.randomUUID();
    await invoke("send_msg", {
      sessionId,
      prompt: baseFixPrompt(fix),
      attachmentPaths: [],
      ...rest,
      cwd: made.path,
      branch: null,
      useWorktree: worktree,
      worktreeName: null,
      baseRef: null,
      isNewSession: true,
      device: DEVICE,
      sentAt: localNow(),
    });
    goToSession(() => void handleSelectSessionIndexItem(sessionId));
  };
  /// Sends `issue` to `bot`, which is told in a hidden prompt, with the
  /// reader's note, and starts it once free, as an issue card's hand-off does.
  const sendIssueToBot = async (issue: IssueRef, bot: Bot, note = "") => {
    const { tracker, id, identifier, title, url } = issue;
    const ref = { tracker, id, identifier, title, url };
    await invoke("send_issue_to_bot", { botId: bot.id, issue: ref, note: note.trim() || null }, serverOfBot(bot)).catch(
      (e) => {
        throw isUnknownCommand(e) ? new ServerTooOld(serverOfBot(bot)) : e;
      },
    );
  };
  const issueStarter: IssueStarter = {
    machinesFor: issueMachines,
    projects,
    onAttached: handleAttachProject,
    bots,
    start: startIssueTask,
    send: sendIssueToBot,
    // A bot's own chat can link the issue it was sent; its task is the work.
    tasksFor: (issue) =>
      tasksForIssue([...sessionIndexItems, ...otherIndexSide], issue).filter((i) => !botAt(bots, i.cwd)),
    botOf: botOfPrSession,
    onOpenTask: openPrSession,
    statusOf: (item) => {
      if (item.archived) return "Settled";
      if (askingSessions.has(item.sessionId)) return "Waiting on you";
      const status = statusBySession[item.sessionId] ?? item.status;
      return status === "in_progress" ? "Working" : status === "completed" ? "Done" : "Idle";
    },
    onShowTasks: (issue) => setPickedIssue(issue),
  };

  /// Writes a session's settled or pinned flag and takes the sidebar wherever
  /// that write left the row.
  ///
  /// One function because there are two ways to unsettle — the sidebar row's
  /// menu and the composer's own bar — and they have to land in the same place.
  /// The bar reached `setSessionFlags` directly at first, which wrote the flag
  /// and nothing else: the row left the settled list it was drawn from, the
  /// view stayed settled, and the session the reader had just taken back was
  /// nowhere on screen.
  const handleSetSessionFlags = async (
    sessionId: string,
    flags: { archived?: boolean; pinned?: boolean; aside?: boolean },
  ) => {
    // Everything below describes a move the index has made. A failed write —
    // or one naming a session that is no longer there — has moved nothing, so
    // it gets no celebration, no worktree offer, and no navigation: the row is
    // still where it was, and `setSessionFlags` has already put the reason on
    // screen.
    if (!(await setSessionFlags(sessionId, flags))) return;

    if (flags.archived === true) {
      forgetFilterSelection(sessionId);
      playCelebration();

      // Settling is the reader saying this work is done, which is the
      // one moment the worktree behind it is provably spare. Asked
      // after the flag write lands, so the question is about a task
      // that is already settled rather than a condition of settling it.
      // A bot's task is never asked about: its tree is the bot's working copy,
      // hidden from the reader, and the bot settles its own with
      // `--delete-worktree` anyway.
      const item = sessionIndexItems.find((i) => i.sessionId === sessionId);
      if (item?.worktreeName) {
        if (inBotTree(bots, sessionIndexItems, sessionId)) removeWorktree(sessionId, "asked", item.title);
        else void askAboutWorktree(sessionId, item.worktreeName, item.title, "notice");
      }
    }
    // Settling the open session leaves nothing to look at but the
    // unsettle bar, so it goes back to the empty composer instead.
    if (flags.archived === true && sessionId === selectedSessionId) {
      goToSession(handleNewSession);
    } else if (flags.archived === false) {
      // Unsettling is the reader saying they found what they came for, so the
      // query that found it has done its job — and left standing it would hide
      // the row they just acted on, since the list it lands in is filtered too.
      setSearch("");
      setSearchOpen(false);

      // The row has just left whichever list it was drawn from, so follow it to
      // the one it landed in and keep it selected — from the sidebar's menu the
      // reader pressed that row, and from the composer's bar they are reading
      // its transcript. Either way, losing it is losing the thing they acted on.
      //
      // Unconditional, and after the write. Unconditional because the guard it
      // replaces read `showArchived` from a closure captured before the await,
      // so a reader who opened the settled view while the write was in flight
      // was left in it with the row gone; setting a boolean to the value it
      // already holds costs nothing. After, because the flip is what triggers
      // the list refetch, and a refetch racing a write still in flight answers
      // from an index that has not moved yet.
      setShowArchived(false);
      goToSession(() => void handleSelectSessionIndexItem(sessionId));
    }
  };

  const toggleSidebar = () => {
    setCollapsed((prev) => !prev);
  };
  useHotkey("sidebar.toggle", toggleSidebar);
  // Takes the sidebar with it: the field lives there, and a chord that opened a
  // search nobody can see would be worse than no chord. `autoFocus` covers the
  // field this press mounts; the select covers the one already on screen, which
  // is also what makes ⌘F on a query a replace rather than an append.
  useHotkey("search", () => {
    setCollapsed(false);
    setSearchOpen(true);
    document.querySelector<HTMLInputElement>(`#${SEARCH_INPUT_ID}`)?.select();
  });
  useHotkey("session.new", () => goToSession(handleNewSession));
  // Steps the composer's project picker, and only while that picker is on
  // screen: it is drawn for a new task alone, and `enabled` unregisters rather
  // than no-opping, so a session's composer doesn't have ⌘⇧P eaten from it.
  // Wraps, since one key with a clamp dead-ends on the last project with no way
  // back. Nothing picked yet finds no index and lands on the first, which is
  // also the answer for a project detached out from under the pick.
  useHotkey(
    "project.next",
    () => {
      const groups = groupProjects(spaceProjects);
      const at = groups.findIndex((g) => g.checkouts.some((p) => p.path === projectPath));
      const next = groups[(at + 1) % groups.length];
      if (next) handleSelectProject(lastUsedCheckout(next.checkouts).path);
    },
    {
      // The chord steps exactly what the picker draws, which under a space is
      // that space's projects — a chord landing on one the menu never offered
      // is a session started somewhere the reader cannot see.
      enabled: !selectedSessionId && !pageOpen && groupProjects(spaceProjects).length > 1,
    },
  );
  // The machine picker's twin of the above: same gate, same wrap, stepping the
  // picked project's checkouts. Bound only with somewhere else to go, so ⌘⇧S
  // is not claimed on a project that lives on one machine.
  const nextServerCheckout = projectPath ? nextCheckout(checkoutsOf(spaceProjects, projectPath), projectPath) : null;
  useHotkey(
    "server.next",
    () => {
      if (nextServerCheckout) handleSelectProject(nextServerCheckout.path);
    },
    { enabled: !selectedSessionId && !pageOpen && nextServerCheckout !== null },
  );
  // Steps the sidebar's project filter, All Projects included, in the order the
  // filter itself draws. Wraps, for the same reason the picker's own tap does:
  // one key with a clamp dead-ends with no way back. Bound only where there is
  // more than one entry to step between.
  const stepProjectFilter = (delta: number) => {
    const entries: (string | null)[] = [null, ...groupProjects(spaceProjects).map((g) => g.checkouts[0].path)];
    const from = projectFilter ? entries.findIndex((e) => e && sameProject(e, projectFilter)) : 0;
    const at = from === -1 ? 0 : from;
    // The chords and the swipe both step through here, so both tick.
    if (entries.length > 1) playSwipeTick();
    changeProjectFilter(entries[(at + delta + entries.length) % entries.length]);
  };
  useHotkey("filter.prev", () => stepProjectFilter(-1), {
    enabled: spaceProjects.length > 0,
  });
  useHotkey("filter.next", () => stepProjectFilter(1), {
    enabled: spaceProjects.length > 0,
  });

  // ⌘⇧ rather than plain ⌘: the composer is focused most of the time, where
  // ⌘↑/↓ is the webview's own jump-to-start/end of the input.
  useHotkey("session.prev", () => goToSession(() => stepRow(-1)));
  useHotkey("session.next", () => goToSession(() => stepRow(1)));
  useHotkey("group.prev", () => goToSession(() => stepGroup(-1)));
  useHotkey("group.next", () => goToSession(() => stepGroup(1)));
  // ⌘⌥ digits, the bare ⌘ digits being the view tabs' below. Not ⌘⇧, which
  // macOS spends on screenshots for exactly these digits. Bound only while a
  // grid is *on screen*: with none ⌘⌥1 has nothing to point at and must not eat the key,
  // and under the Diff tab or the issues page ⌘W would close a pane the
  // reader cannot see.
  const gridShown = !!mainGroup && !pageOpen && viewTab === "chat";
  const paneIds = mainGroup ? paneOrder(mainGroup) : [];
  // Keyboard focus moves with the pane. A click moves it by itself, but a
  // chord left it on whatever the old pane held — a link, a subagent control
  // — and Enter there then acted through the *selected* session, since every
  // opener resolves ownership from the selection. The composer is where the
  // reader's next keystroke belongs anyway.
  const focusPane = (n: number) => {
    const id = paneIds[n - 1];
    if (!id) return;
    void handleSelectSessionIndexItem(id);
    focusComposer();
  };
  // Nine digits, so a tenth pane has no chord — it still takes a click.
  useDigitHotkey("pane.focus", (slot) => focusPane(slot + 1), { enabled: gridShown });
  // ⌘W closes the innermost thing the main column has open, which is what it
  // means in every editor and browser this app is read beside. The views are
  // mutually exclusive, so the chain is an ordering rather than an
  // arbitration.
  const closeBrowserTab = () => {
    if (!browserSession) return;
    // A blank tab has no browser behind it, so it is dropped rather than
    // closed — and it is what the reader is looking at while it is up.
    if (blankTabs.active !== null) return closeBlankTab(browserSession, blankTabs.active);
    const open = browserTabs?.find((tab) => tab.active);
    if (open && open.id !== recordedTab(browserSession)) void closeTab(browserSession, open.id);
  };
  // `viewTab` is per session and the issues page does not clear it, so a
  // reader who opened Issues from the Files view still has `activeFile`
  // naming a tab in a view nobody can see — and ⌘W there closed it silently.
  // Every other arm already carries the guard: `fullBrowserOpen` and
  // `gridShown` both hold `!pageOpen`, and `panelShown` is the pane the
  // page hides.
  const fileShown = !pageOpen && viewTab === "files" && !!activeFile;
  const litPickFile = (() => {
    if (pageOpen || litPick?.kind !== "files") return undefined;
    const { open, active } = openFilesFor(pickFilesKey(litPick));
    return open.find((f) => f.path === active);
  })();
  const rowTabOnScreen =
    !pageOpen &&
    !!selectedSessionId &&
    (viewTab === "files" ||
      viewTab === "changes" ||
      viewTab === "pick" ||
      viewTab === "subagent" ||
      viewTab === "terminal" ||
      fullBrowserOpen ||
      !!strip?.lit);
  // ⌘E for the right pane against ⌘B for the left.
  //
  // Bound to the bare toggle, deliberately: the titlebar's PR face picks its
  // tab on the way open, which is right for a button the reader aimed at and
  // wrong for a chord that draws nothing and so promises nothing. Off on the
  // issues page, whose own binding opens and shuts the
  // issue pane — only the list knows which row to put back.
  useHotkey("panel.toggle", togglePanel, { enabled: !pageOpen });
  // ⌘⌥E, the side beside ⌘E's visibility. Moves a hidden pane too: the pick
  // is a preference, and it lands wherever the pane next opens.
  useHotkey("panel.side", () => setPanelSide((s) => (s === "left" ? "right" : "left")));
  // ⌘⌥[ / ⌘⌥] — ⌥ because ⌘⇧[ ] steps the titlebar's tabs, every browser's
  // chord. The physical key rides along, since ⌥ moves the character `key`
  // reports — see `code`.
  useHotkey("panel.tab.prev", () => stepTab(-1));
  useHotkey("panel.tab.next", () => stepTab(1));
  // ⌘R re-reads whatever the panel is showing — the same one button in the tab
  // row, so the chord means "refresh this" and never "refresh a specific
  // thing". `panelRefresh` is null on Subagents, which has nothing to fetch,
  // and the pane being closed is a no-op: refreshing something invisible is
  // work with no way to see it land, and both panel hooks pause their reads
  // there anyway.
  //
  // Safe to take despite being the webview's reload, because `useHotkey` claims
  // every chord it matches — and the app has no Reload menu item, which on
  // macOS would swallow the key before the webview ever saw it.
  //
  // The browser reloads its page. A press inside the page never gets here —
  // Chromium has the key, and cef.rs reloads there.
  useHotkey("panel.refresh", () => {
    // "Re-read what I am looking at", the same rule the session case follows:
    // the pane wins where one is open, and the list has it otherwise.
    if (issuesOpen) {
      if (pickedIssue) return pickedIssueData.refresh();
      return issuesRefreshRef.current?.();
    }
    if (pullsOpen) return pickedRow ? refreshPickedPr() : refreshPulls();
    if (fullBrowserOpen && browserSession) {
      if (!pendingBrowserTab && browserTabs?.some((tab) => tab.active)) {
        void navigate(browserSession, "reload");
      }
      return;
    }
    if (panelShown) panelRefresh?.onRefresh();
  });
  // ⌘⇧← / ⌘⇧→ step the browser's strip, clamped like every other subtab row.
  // The pending tab sits at the end of it, which is where the strip draws it.
  const stepBrowserTab = (delta: number) => {
    if (!browserSession || !browserTabs) return;
    const from = pendingBrowserTab ? browserTabs.length : browserTabs.findIndex((tab) => tab.active);
    const next = browserTabs[from + delta];
    if (!next) return;
    if (pendingBrowserTab) setPendingTab(browserSession, false);
    if (!next.active) void activateTab(browserSession, next.id);
  };
  const browserStep = { enabled: fullBrowserOpen, skipInTextField: true };
  useHotkey("subtab.prev", () => stepBrowserTab(-1), browserStep);
  useHotkey("subtab.next", () => stepBrowserTab(1), browserStep);
  // ⌘T lives in `ViewTabs`: a new tab from anywhere the row is drawn.
  // ⌘S writes the doc on screen. Unregistered rather than a no-op off that tab:
  // `useHotkey` claims every chord it matches, and ⌘S is the browser's own save
  // — left bound everywhere it would eat the key from nothing at all.
  useHotkey("doc.save", () => saveActiveDoc(selectedSessionId), {
    enabled: panelShown && activeTab === "docs",
  });
  // And on a markdown file in Files, whose draft lives in the docs store under
  // its own key. Off the docs tab's chord, the two never claim ⌘S at once.
  const shownDocFile = fileShown ? activeFile : litPickFile?.path;
  const shownDocStore =
    shownDocFile && isMarkdownPath(shownDocFile)
      ? filesDocKey(fileShown ? selectedSessionId! : pickFilesKey(litPick!))
      : null;
  useHotkey(
    "doc.save",
    () => {
      if (!shownDocStore || !shownDocFile) return;
      const doc = docsFor(shownDocStore).docs.find((d) => d.path === shownDocFile);
      if (doc && isDirty(doc)) void saveDoc(shownDocStore, shownDocFile);
    },
    { enabled: !!shownDocStore && !(panelShown && activeTab === "docs") },
  );
  // The same ⌘S on any composer, wherever the docs tab is not the one taking it.
  // Off Chat the composer is hidden, so there is nothing on screen to save.
  useHotkey("composer.draft", () => void saveAsDraft(), {
    enabled: !pageOpen && viewTab === "chat" && !(panelShown && activeTab === "docs"),
  });
  // ⌘1–⌘9 live in `ViewTabs`, which is drawn only where there is a row to
  // switch, so the issues page and a new task need no guard of their own.
  // ⌘, — every macOS app's preferences chord, and the only way into settings
  // while the sidebar is collapsed and its gear gone with it. Safe to take for
  // `useHotkey`'s usual pair of reasons: it claims the chord, and the app's
  // custom menu carries no Settings item to swallow the key first.
  useHotkey("settings", () => setSettingsOpen(true));
  // No notice on landing: the whole window changing is the answer.
  useHotkey("theme.next", cycleTheme);
  useHotkey("mode.toggle", toggleMode);
  useHotkey("zoom.in", () => stepZoom(1));
  useHotkey("zoom.out", () => stepZoom(-1));
  useHotkey("zoom.reset", () => stepZoom(0));
  // Both only mean anything before a session exists — the agent *is* the child
  // process and the worktree is where it starts — so they are unregistered
  // rather than no-ops there. `useHotkey` claims every chord it matches, and
  // ⌘⇧T is reopen-closed-tab in a webview: left bound on a session that cannot
  // use it, it would eat the key and do nothing.
  const composingNewSession = !selectedSessionId && !pageOpen;
  // Steps the picker's own row in its own order, rather than toggling between
  // two — a toggle written when there were two silently never reached pi.
  const enabledAgents = useEnabledAgents();
  const pickerAgents = usePickerAgents(activeServer);
  const agentTurnRunning = (agent: Harness) =>
    turnRunningOn(agent, statusBySession, sessionIndexItems, (id) => serverOfSession(id) === LOCAL);
  useAutoUpdateAgents(enabledAgents, agentTurnRunning);
  // In a session too, where the pick moves it at the next send (#1414).
  useHotkey("harness.next", () => setHarness(nextHarness(harness, pickerAgents)), {
    enabled: !pageOpen && (!selectedSessionId || !busy),
  });
  // A new session never starts on an agent the reader switched off. Only the
  // composer moves: a session already on one keeps it.
  const agentsOff = useOff();
  useEffect(() => {
    // An added agent is judged on its own switch, never on whether this
    // server has answered yet: availability lands a beat after the composer.
    const off = isAcpHarness(harness) ? agentsOff.includes(harness) : !enabledAgents.includes(harness);
    if (composingNewSession && off) setHarness(enabledAgents[0]);
  }, [composingNewSession, enabledAgents, agentsOff, harness, setHarness]);
  useHotkey("worktree.toggle", () => setUseWorktree((v) => !v), {
    // A worktree has nothing to fork from until a project is picked, which is
    // the same condition the toggle itself is drawn under.
    enabled: composingNewSession && projectPath !== null && !cloudTask && !boatTask,
  });
  // No accelerator: Shift+Tab on its own, and the model gets it because the
  // model is the pick reached for most often. The CLI spends this chord on
  // permission mode, which in practice gets set once and left.
  //
  // Cycles rather than opening the picker, which is what makes it worth a
  // chord at all: a menu that then wants arrows and Enter is three keys to do
  // what the trigger does in one click. Sane only because the cycle is the
  // reader's own shortlist, so a wrong landing is one more press away from
  // right. Leaves each model's own remembered effort alone, same as picking it
  // from the menu.
  //
  // `cycledModels` is the picker's own list, and sharing it is what keeps the
  // chord honest: it must never land on a model the menu doesn't draw.
  useHotkey("model.next", () => {
    const cycle = cycledModels(models, harness, modelId);
    if (cycle.length < 2) return;
    const index = cycle.findIndex((m) => m.id === modelId);
    const next = cycle[(index + 1) % cycle.length];
    handleModelChange(next.id, null);
  }, { enabled: !lockedMidTurn(harness, "model", busy) });
  // ⌘⇧E for effort, beside ⌘E for the right pane — near enough to remember and
  // no collision, since `useHotkey` matches Shift exactly and neither listener
  // answers the other's chord. No `code`: that option is for a chord whose
  // character *changes* under Shift, and Shift+E is still an E — the matcher
  // lowercases both sides.
  useHotkey("effort.next", () => {
    const next = nextEffort(models.find((m) => m.id === modelId), effort);
    if (next) handleModelChange(modelId, next);
  }, { enabled: !lockedMidTurn(harness, "effort", busy) });
  // Shares ⌘⇧F with `issues.search`, which is the one documented pair in
  // `SHARED_CHORDS`: that binding is enabled only while the issues page is up
  // and this one only while it is not, so the chord belongs to whichever is on
  // screen. Gated on `offersFast` rather than on the harness, the same question
  // the switch in the picker asks — a chord that toggled a setting no control
  // shows, on a model that would ignore it, is a key that silently changes the
  // index and nothing else.
  useHotkey(
    "composer.fast",
    () => setFast(!fast),
    {
      enabled:
        !pageOpen &&
        !lockedMidTurn(harness, "fast", busy) &&
        offersFast(harness, models.find((m) => m.id === modelId)),
    },
  );
  // Opens, and does nothing where the page is already up — the same answer the
  // sidebar row gives, since that is the only other route in. Not a toggle:
  // nothing on that page opens the pane either (⌘E closes only there), and a
  // chord that closed it would have to pick somewhere to land, which is the
  // guess `goToSession` exists so nothing has to make.
  useHotkey("issues.open", () => setPage("issues"));
  // ⌃P is previous-line in every Mac text field.
  useHotkey("pulls.open", () => setPage("pulls"), { platformOnly: true });
  const fullscreen = useFullscreen();
  useGlass(fullscreen);
  // Only a windowed Mac has traffic lights over the strip to clear.
  const lights = IS_MAC && !fullscreen;
  // `AppShell`'s `lead` in px, so the tab row can ask whether the sidebar
  // reaches past it. 78px is `--traffic-lights-w`.
  const tabsLead = lights ? 78 + 36 : 48;

  // The session on screen, whether or not its transcript has landed. A session
  // just selected is not in memory for the round trip that reads it, and
  // `selectedSession` is null for exactly that window — so every arrangement
  // gated on it, the centred composer, the view tabs and the right pane, was
  // torn down at the click and rebuilt when the read answered. In the main
  // column that read as the switch, and the pane
  // and the column remounting under rows that had not moved, and only ever on
  // a row's first open (DRA-274). The index carries what the layout needs of
  // it meanwhile. The transcript still waits on the snapshot, and draws an
  // empty pane until it lands rather than a different screen.
  const shownSession =
    selectedSession ??
    sessionIndexItems.find((i) => i.sessionId === selectedSessionId) ??
    (knownRow?.sessionId === selectedSessionId ? knownRow : null);
  // The session whose row the titlebar draws: the bot's chat over its lit task.
  const rowSession = stripOwner ?? shownSession;
  // The lit group's panes beside the main view. A task's transcript in one
  // is on screen the way a grid pane's is.
  const rowSplits = useSplitPanes(pageOpen ? null : (rowSession?.sessionId ?? null));
  const rowGroups = useSplitGroups(pageOpen ? null : (rowSession?.sessionId ?? null));
  const litGroup = useLitGroup(pageOpen ? null : (rowSession?.sessionId ?? null));
  const mainGrow = useSplitWeight(rowSession?.sessionId ?? null, litGroup?.lead ?? null);
  const splitTasks = rowSplits.filter((k) => k.startsWith("task:")).map((k) => k.slice("task:".length));
  // A pane whose tab went — a page the agent closed, a task or pick shut —
  // goes with it.
  const rowPages = useBrowserTabs(rowSession ? browserOf(rowSession.sessionId) : null);
  useEffect(() => {
    if (!rowSession || rowGroups.length === 0) return;
    const tasksOpen = strip ? (taskTabs[strip.bot] ?? []) : null;
    const picksOpen = strip ? (pickTabs[strip.bot] ?? []) : null;
    pruneSplits(rowSession.sessionId, (key) => {
      if (key.startsWith("page:")) return !rowPages || rowPages.some((p) => `page:${p.id}` === key);
      if (key.startsWith("task:")) return !tasksOpen || tasksOpen.some((t) => `task:${t.sessionId}` === key);
      if (key.startsWith("pick:")) return !picksOpen || picksOpen.some((t) => `pick:${t.id}` === key);
      return true;
    });
  });
  const onScreenKey = [mainGroup ? memberKey : earlierIds.join("\n"), crewShown, ...splitTasks].filter(Boolean).join("\n");
  useEffect(() => {
    const ids = [...new Set(onScreenKey.split("\n").filter(Boolean))];
    setOnScreen(ids);
    ids.forEach((id) => void ensureLoaded(id));
    // Both are rebuilt every render; the key is what changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [onScreenKey]);
  // The way back from a hidden session, where its bot's row is not drawn.
  const crumb = strip ? undefined : hiddenParent;
  // Off the index, never the snapshot: `session_changed` writes only there.
  const selectedItem =sessionIndexItems.find((i) => i.sessionId === selectedSessionId);
  // The empty composer is a bot's first chat when it is aimed at the bot's folder.
  const newBot = !shownSession && projectPath ? botAt(bots, projectPath) : undefined;
  // A bot whose empty chat opens on a welcome (Dray Bot) draws as a chat
  // already under way: the welcome in the transcript, the composer below it.
  const welcomeBot = newBot && greetingOf(newBot).length > 0 ? newBot : undefined;
  // The New task page carries a row of its own: the page, then terminals at
  // a machine's home folder (#1988). One lit puts the composer away.
  const newTaskPage = !pageOpen && !shownSession && !welcomeBot;
  const holidayDays = useHolidayDays(newTaskPage);
  const newTaskTerminals = useTerminalTabs(NEW_TASK_ROW);
  const newTaskTermLit = newTaskPage && newTaskTerminals.lit !== null;
  // Its browser too: the pages the coming task will hold (`newTaskBrowser.ts`).
  const newTaskBrowser = useNewTaskBrowser();
  const newTaskPages = useBrowserTabs(newTaskBrowser.id);
  const newTaskPending = usePendingTab(newTaskBrowser.id);
  const newTaskBrowserLit = newTaskPage && newTaskBrowser.lit && !newTaskTermLit;
  // Either puts the composer away.
  const newTaskViewLit = newTaskTermLit || newTaskBrowserLit;
  // The last page closed takes the browser off screen, back to the page.
  useEffect(() => {
    if (newTaskBrowser.lit && !newTaskPending && newTaskPages?.length === 0) lightNewTaskBrowser(false);
  }, [newTaskBrowser.lit, newTaskPending, newTaskPages]);
  const closeTabOrPane = () => {
    // The New task page's terminal tabs live in its own row, which the
    // session row's close never sees.
    if (newTaskTermLit && newTaskTerminals.lit) return closeTerminal(NEW_TASK_ROW, newTaskTerminals.lit);
    if (newTaskBrowserLit) {
      if (newTaskPending) return setPendingTab(newTaskBrowser.id, false);
      const page = newTaskPages?.find((t) => t.active);
      if (page) void closeTab(newTaskBrowser.id, page.id);
      return;
    }
    if (!selectedSessionId) return;
    // The row's own close, so the chord lands where the cross would — and
    // reaches the Files and Diff tabs themselves once nothing is open in them.
    if (rowTabOnScreen && closeActiveTab()) return;
    if (fileShown && activeFile) return closeFile(selectedSessionId, activeFile);
    if (fullBrowserOpen) return closeBrowserTab();
    if (gridShown) closeSessionPane(selectedSessionId);
  };
  // Bound only where it has something to close: `useHotkey` claims every chord
  // it matches, and a ⌘W that eats the key and does nothing is worse than one
  // the app never had.
  const hasCloseTarget =
    newTaskViewLit ||
    rowTabOnScreen ||
    fileShown ||
    (fullBrowserOpen && (pendingBrowserTab || !!hasBrowserTabs)) ||
    gridShown;
  useHotkey("tab.close", closeTabOrPane, { enabled: hasCloseTarget });
  // Onboarding (#1421) introduces Dray Bot and ends in its chat.
  const drayBot = bots.find((b) => b.welcome) ?? bots[0];
  const onDrayBot =
    !!drayBot && ((welcomeBot?.id === drayBot.id && !selectedSessionId) || selectedBot?.id === drayBot.id);
  // Focused once the bot's chat is on screen, which opening it takes a render.
  const [focusBot, setFocusBot] = useState(false);
  useEffect(() => {
    if (!focusBot || !onDrayBot) return;
    setFocusBot(false);
    requestAnimationFrame(focusComposer);
  }, [focusBot, onDrayBot]);
  // Onboarding's last page asks for it; the ask waits until there is a Dray
  // Bot to open.
  const drayBotAsked = useDrayBotAsk();
  // What came with the ask, carried out once the bot's chat is on screen: the
  // agent through the composer's own setters, then the first task. `step`
  // moves one setter a render, since the model is filed under the harness on
  // screen and the send reads both.
  const [botAsk, setBotAsk] = useState<(DrayBotAsk & { step: number }) | null>(null);
  useEffect(() => {
    if (!drayBotAsked || !drayBot) return;
    setBotAsk({ ...takeDrayBotAsk(), step: 0 });
    setSettingsOpen(false);
    if (!onDrayBot) openBot(drayBot);
    setFocusBot(true);
  }, [drayBotAsked, drayBot, onDrayBot, openBot]);
  useEffect(() => {
    if (!botAsk || !onDrayBot) return;
    const { agent, prompt, step } = botAsk;
    if (agent && step === 0) {
      setBotAsk({ ...botAsk, step: 1 });
      if (harness !== agent.harness) setHarness(agent.harness);
      return;
    }
    if (agent && step === 1 && !isUnsetModel(agent.model)) {
      setBotAsk({ ...botAsk, step: 2 });
      if (modelId !== agent.model) handleModelChange(agent.model, null);
      return;
    }
    setBotAsk(null);
    if (prompt) void handleSendMsg(prompt);
  }, [botAsk, onDrayBot]);
  // In a bot's chat `@` lists the other bots instead of files: those on its
  // own server, the only ones `dray bot send` reaches from there.
  const composerBot = selectedBot ?? newBot;
  const composerBots = useMemo(() => {
    if (!composerBot) return undefined;
    const server = serverOfBot(composerBot);
    return bots.filter((b) => b.id !== composerBot.id && serverOfBot(b) === server);
  }, [bots, composerBot]);
  // Its agent is the reader's own where that one is installed, else the first
  // installed in the picker's order, Claude Code first.
  useEffect(() => {
    if (!welcomeBot || !agents) return;
    if (agents.find((a) => a.harness === harness)?.available) return;
    const installed = HARNESS_ORDER.find((h) => agents.find((a) => a.harness === h)?.available);
    if (installed) setHarness(installed);
    // Once per open bot and per availability answer, never on the reader's own pick.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [welcomeBot?.id, agents]);

  // What every transcript on screen reports back through: the main column, a
  // split pane and a crew card alike.
  /// Steps into a task tab: its chat on screen, the bot's row kept above it.
  const pickTaskTab = (bot: string, id: string, known?: SessionIndexItem) => {
    setTaskTabVia(bot);
    setViewTabs((prev) => ({ ...prev, [id]: "chat" }));
    void handleSelectSessionIndexItem(id, known);
  };

  /// A task clicked in a bot's chat or its Tasks tab opens as a tab in the
  /// bot's row (#881). ⌘-click, or a session that is no task of this bot,
  /// switches to it alone, the way it always did.
  const openTask = async (id: string, alone = false) => {
    const bot = selectedBot;
    // A settled task is in no crew, so it is asked for and its parents walked
    // up to the bot's folder — any of its chat's sessions, since a task
    // started before an agent switch names the old one. Its chat still names
    // it, so a settled task opens as a tab again. Bounded like `inBotTree`.
    const indexItem = (sid: string) =>
      sessionIndexItems.find((i) => i.sessionId === sid) ??
      invoke<SessionIndexItem | null>("session_index_item", { sessionId: sid }).catch(() => null);
    let task = crew.find((r) => r.item.sessionId === id)?.item;
    if (!task && bot && !alone) {
      const found = await indexItem(id);
      let at = found;
      for (let hops = 0; at?.parentSessionId && hops < 8; hops++) {
        // A deleted parent is bridged by the session that adopted the task.
        const parent = (await indexItem(at.parentSessionId)) ?? (at.adoptedBy ? await indexItem(at.adoptedBy) : null);
        if (parent && botAt(bots, parent.cwd)?.id === bot.id) {
          task = found ?? undefined;
          break;
        }
        at = parent;
      }
    }
    if (alone || !bot || !task) {
      setTaskTabVia(null);
      void handleSelectSessionIndexItem(id);
      return;
    }
    setTaskTabs((prev) => openTaskTab(prev, bot.id, { sessionId: id, title: task.title }));
    pickTaskTab(bot.id, id, task);
  };

  /// A subtask picked from the card above a task's composer. Inside a bot's
  /// task it opens as a tab in the bot's row beside its parent; elsewhere, or
  /// ⌘-clicked, alone.
  const openSubtask = (id: string, alone: boolean) => {
    const title = sessionIndexItems.find((i) => i.sessionId === id)?.title;
    if (!alone && strip && title !== undefined) {
      setTaskTabs((prev) => openTaskTab(prev, strip.bot, { sessionId: id, title }));
      pickTaskTab(strip.bot, id);
      return;
    }
    setTaskTabVia(null);
    void handleSelectSessionIndexItem(id);
  };


  /// Closes the picks on `target` — every kind, or only `kind` — and frees
  /// the file stores they and any other pick held for it.
  const dropPicksOn = (target: string, kind?: PickTab["kind"]) => {
    for (const t of Object.values(pickTabsRef.current).flat()) {
      if (t.target === target && (!kind || t.kind === kind)) forgetOpenFilesUnder(`pick:${t.id}:`);
      else forgetOpenFiles(pickFilesKey({ ...t, target }));
    }
    if (!kind) pickSeen.current.delete(target);
    setPickTabs((prev) => closePicksOn(prev, target, kind));
  };
  const pickTabsRef = useRef(pickTabs);
  pickTabsRef.current = pickTabs;
  const dropPicksOnRef = useRef(dropPicksOn);
  dropPicksOnRef.current = dropPicksOn;
  // Settling leaves a task's work to review but nothing to open, so its Files
  // picks close; deleting its worktree leaves no diff either. Its tab in the
  // bot's row closes too: done work is reopened from a card, not kept open.
  // Read off the index event, since the bot settles tasks itself as often as
  // the reader, and every settle, Merge's included, announces one.
  useEffect(() => {
    const un = listen<SessionIndexItem>("session_changed", ({ payload }) => {
      if (payload.archived) setTaskTabs((prev) => closeTaskTab(prev, payload.sessionId));
      if (payload.worktreeRemoved) dropPicksOnRef.current(payload.sessionId);
      else if (payload.archived) dropPicksOnRef.current(payload.sessionId, "files");
    });
    return () => void un.then((off) => off());
  }, []);

  const deleteTask = async (id: string) => {
    if (await deleteSession(id)) {
      setTaskTabs((prev) => closeTaskTab(prev, id));
      dropPicksOn(id);
    }
  };

  /// Merges a task's pull request, then settles the task where `task` is
  /// given — the Tasks tab's Merge, and a merge card's in a bot's chat.
  const mergeTask = async (
    projectPath: string,
    number: number,
    method: MergeMethod,
    task: { item: SessionIndexItem; busy: boolean } | null,
  ) => {
    // From the repo root: a task's worktree may already be gone.
    await invoke("merge_pr", { cwd: projectPath, number, method });
    noteMergeForStar();
    prMarks.markMerged(projectPath, number);
    prMarks.refreshAfterWrite();
    // Landed, so the task is done — unless it is still working,
    // which settling would kill mid-turn.
    if (!task || task.busy) return;
    const { item } = task;
    const removeTree = !!item.worktreeName && !item.worktreeRemoved;
    // Its machine is down, so the settle waits for it there and lands on reconnect.
    const server = serverOfPath(item.cwd);
    if (shownOffline(server)) {
      await holdSettle(server, item.sessionId, removeTree, botServerOf(sessionIndexItems, item.sessionId)).catch((e) =>
        console.error("[held settle]", e),
      );
      return;
    }
    if (!(await setSessionFlags(item.sessionId, { archived: true }))) return;
    if (removeTree) void askAboutWorktree(item.sessionId, item.worktreeName!, item.title, "merge");
  };

  /// A card row for a task this app reaches no machine for: merged by its repo
  /// through the bot's server, which settles it on the task's own machine.
  const mergeVia = async (via: { server: string; repo: string }, row: CrewRow, pr: PrMark, method: MergeMethod) => {
    await invoke("merge_pr", { cwd: slugKey(via.repo), number: pr.number, method, settle: row.item.sessionId }, via.server);
    noteMergeForStar();
    prMarks.refreshAfterWrite();
  };

  /// A task row's Merge: from its own checkout, or by its GitHub repo through
  /// This Mac while its machine is down, which the merge never needed.
  const mergeRow = async (row: CrewRow, pr: PrMark, method: MergeMethod) => {
    await taskMergeConfirm(serverOfPath(row.item.cwd), pr.url);
    const repo = shownOffline(serverOfPath(row.item.cwd)) ? prRepoSlug(pr.url) : undefined;
    return mergeTask(repo ? slugKey(repo) : row.item.projectPath, pr.number, method, row);
  };

  // Who each machine's `gh` is, read on every connect, so a machine that goes
  // down is still known by the account it used.
  useMergeAccess();
  const connectedKey = allServers.flatMap((s) => (s.status === "connected" ? [s.id] : [])).join("\n");
  useEffect(() => {
    readLogin(LOCAL);
    for (const id of connectedKey ? connectedKey.split("\n") : []) readLogin(id);
  }, [connectedKey]);
  /// Why Merge is not offered for a task on `server` whose PR is at `url`,
  /// merged through `via`: only a task whose machine is down merges as another
  /// machine's `gh` — This Mac's from a row, the chat's server's from a card.
  const taskMergeBlock = (server: ServerId, url: string | undefined, via: ServerId = LOCAL): string | null => {
    const slug = shownOffline(server) ? prRepoSlug(url) : undefined;
    if (!slug) return null;
    return mergeBlock(server, serverName(server), slug, via, via === LOCAL ? "this machine" : serverName(via));
  };
  /// The same rule asked afresh right before the merge, since the merging
  /// machine's `gh` may have signed in as someone else since it was drawn.
  const taskMergeConfirm = async (server: ServerId, url: string | undefined, via: ServerId = LOCAL) => {
    const slug = shownOffline(server) ? prRepoSlug(url) : undefined;
    if (slug) await confirmMerge(server, serverName(server), slug, via, via === LOCAL ? "this machine" : serverName(via));
  };

  const cardsReread = useRef(new Set<string>());
  const rereadQueued = useRef(false);
  const mergeCardHost: MergeCardHost = {
    prNumbered: prMarks.prNumbered,
    // Every card missing in one commit shares one read of the repos on screen:
    // a long chat of old cards must not spend the `gh` budget once per card.
    missing: (repo, number) => {
      const key = `${repo}#${number}`;
      if (cardsReread.current.has(key)) return;
      cardsReread.current.add(key);
      if (rereadQueued.current) return;
      rereadQueued.current = true;
      queueMicrotask(() => {
        rereadQueued.current = false;
        void prMarks.refresh();
      });
    },
    titleOf: (id) => sessionIndexItems.find((i) => i.sessionId === id)?.title,
    tasksOf: (id) => tasksBySession[id] ?? [],
    mergeBlock: (card) => {
      const task = sessionIndexItems.find((i) => i.sessionId === card.taskId);
      // The card merges through its repo key, qualified with the chat's server.
      const via = serverOfPath(card.projectPath);
      return taskMergeBlock(task ? serverOfPath(task.cwd) : serverOfSession(card.taskId), card.url, via);
    },
    merge: async (card, method, settle) => {
      const task = sessionIndexItems.find((i) => i.sessionId === card.taskId);
      await taskMergeConfirm(
        task ? serverOfPath(task.cwd) : serverOfSession(card.taskId),
        card.url,
        serverOfPath(card.projectPath),
      );
      const item = settle
        ? (sessionIndexItems.find((i) => i.sessionId === card.taskId) ??
          (await invoke<SessionIndexItem | null>("session_index_item", { sessionId: card.taskId }).catch(() => null)))
        : null;
      const busy = (statusBySession[card.taskId] ?? item?.status) === "in_progress";
      // A task moved off the card's branch holds work this merge did not land.
      const landed = item && !item.archived && sessionBranch(item) === card.branch;
      return mergeTask(card.projectPath, card.number, method, landed ? { item, busy } : null);
    },
    open: (id, alone) => paneChat.onOpenSession(id, alone),
    fixConflicts: async (card) => {
      // The loaded list is one side of the sidebar; the settled side may be up.
      const task =
        sessionIndexItems.find((i) => i.sessionId === card.taskId) ??
        (await invoke<SessionIndexItem | null>("session_index_item", { sessionId: card.taskId }));
      if (!task) throw new Error("This task is gone.");
      await askToFixConflicts(task, card.number);
    },
  };

  // Who a secret card or line names: a bot's chat is the bot, a task itself,
  // and a task on another machine has the server mark beside its name.
  const secretParties: SecretParties = {
    botOf: (sessionId) => {
      const bot = botOf(bots, sessionIndexItems, sessionId);
      return bot ? { id: bot.id, title: bot.name, avatar: bot.avatar ?? seededAvatar(bot.id) } : null;
    },
    open: (party, alone) => {
      const bot = bots.find((b) => b.id === party.id);
      if (bot) openBot(bot);
      else paneChat.onOpenSession(party.id, alone);
    },
  };

  const paneChat: PaneChat = {
    onOpenSubagent: openSubagent,
    onOpenSession: (id, alone) =>
      selectedBot ? void openTask(id, alone) : void handleSelectSessionIndexItem(id),
    onOpenSubagentPanel: () => showPanel(selectedBot ? "tasks" : "more"),
    onOpenPlan: () => showPanel("plan"),
    onRespondPermission: handleRespondPermission,
    onAnswerQuestions: handleAnswerQuestions,
    onSendNow: handleInterrupt,
  };

  /// A lit Diff or Files pick: the view on the picked session, its side
  /// column led by the picker. Keyed on tab and target, so a repick or another
  /// pick of the same kind opens fresh rather than on the last one's place.
  const pickBody = (tab: (typeof litPick) & object, bot: string, watchScope?: FilesScope, shown = true) => {
    const options: PickOption[] = [
      ...(tab.kind === "files" ? [bot] : []),
      ...botTasks.map((t) => t.sessionId),
    ].map((sessionId) => ({ sessionId, title: pickTitle(sessionId), face: pickFace(sessionId) }));
    const picker = (
      <PickTarget
        options={options}
        value={tab.target}
        current={{ sessionId: tab.target, title: pickTitle(tab.target), face: pickFace(tab.target) }}
        onPick={(target) => setPickTabs((prev) => repickTab(prev, bot, tab.id, target))}
      />
    );
    const item = pickItem(tab.target);
    // A deleted worktree leaves `cwd` on the project root, whose tree is not
    // this task's work.
    if (!item || item.worktreeRemoved) {
      return (
        <div className="flex min-h-0 flex-1">
          <div className="flex w-72 shrink-0 flex-col border-r border-border">{picker}</div>
          <div className="flex min-h-0 flex-1 items-center justify-center px-6 text-ui text-muted-foreground">
            {item ? "This task's worktree was deleted." : "This task is gone."} Pick another.
          </div>
        </div>
      );
    }
    // The task's turns are what move its tree; its transcript is not loaded
    // here, so its index entry's activity stamp and status stand in, and a
    // tick moves the working tree's reads mid-turn, at `useChanges`'s own gap.
    const status = statusBySession[tab.target] ?? item.status;
    const revision = `${item.modified}:${status}`;
    const writeRevision = `${revision}:${pickTick}`;
    const key = `${tab.id}:${tab.target}`;
    return tab.kind === "changes" ? (
      <ChangesView
        key={key}
        cwd={item.cwd}
        active={!pageOpen && shown}
        revision={revision}
        writeRevision={writeRevision}
        busy={status === "in_progress"}
        picker={picker}
      />
    ) : (
      <FilesView
        key={key}
        sessionId={pickFilesKey(tab)}
        cwd={item.cwd}
        active={!pageOpen && shown}
        revision={revision}
        picker={picker}
        watchScope={watchScope}
      />
    );
  };

  // What a split pane draws, by the key its tab had in the row; `shown` while
  // its group is lit.
  const splitBody = (key: string, shown: boolean) => {
    if (!rowSession) return null;
    if (key.startsWith("page:")) {
      return (
        <BrowserPane
          sessionId={browserOf(rowSession.sessionId)}
          tasks={tasksIn(rowSession.sessionId)}
          own={indexItemOf(browserOf(rowSession.sessionId))}
          tab={Number(key.slice("page:".length))}
          active={!pageOpen && shown}
          onClose={() => removeSplit(rowSession.sessionId, key)}
        />
      );
    }
    if (key === "changes") {
      return (
        <ChangesView
          cwd={rowSession.cwd}
          active={!pageOpen && shown}
          revision={turnRevision}
          writeRevision={writeRevision}
          busy={busy}
        />
      );
    }
    if (key.startsWith("file:")) {
      return <SplitFile sessionId={rowSession.sessionId} path={key.slice("file:".length)} />;
    }
    if (key.startsWith("task:")) {
      // Read here; the composer sends to the main view's session.
      return <Chat {...paneState(key.slice("task:".length))} {...paneChat} active={false} />;
    }
    const pick = strip && pickTabs[strip.bot]?.find((t) => `pick:${t.id}` === key);
    // Its own watcher, since the lit pick in the main view holds `"pick"`.
    return pick && strip ? pickBody(pick, strip.bot, key as `pick:${string}`, shown) : null;
  };

  // Written against this render and held steady for the sidebar, whose rows
  // skip every redraw that says nothing new to them.
  const sidebarHandlers = useHandlers({
    onOpenBot: openBot,
    // The new-task composer first: the dialog shares its picker, which on
    // an open chat would change that chat's model instead.
    onNewBot: () => {
      goToSession(handleNewSession);
      setBotServer(LOCAL);
      setBotToEdit(null);
      setNewBotOpen(true);
    },
    // Left where it is: Edit changes only the name and face, never the
    // picker the composer shares with New bot.
    onEditBot: (bot: Bot) => {
      setBotToEdit(bot);
      setNewBotOpen(true);
    },
    onDeleteBot: (bot: Bot) => setBotToDelete(bot),
    onSearchChange: (query: string) => setSearch(query),
    onSearchOpenChange: (open: boolean) => setSearchOpen(open),
    onSpaceChange: changeSpace,
    onProjectFilterChange: changeProjectFilter,
    onStepProjectFilter: stepProjectFilter,
    onSelect: (sessionId: string) => goToSession(() => void handleSelectSessionIndexItem(sessionId)),
    onDropSession: dropSession,
    onNewSession: () => goToSession(handleNewSession),
    onNewSessionInProject: (path: string) =>
      goToSession(() => {
        selectLastUsed(path);
        handleNewSession();
      }),
    onOpenIssues: () => setPage("issues"),
    onOpenPulls: () => setPage("pulls"),
    onOpenDraft: openDraft,
    onDeleteDraft: (id: string) => {
      writeDraft(draftKey(id), "");
      clearAttachments(draftKey(id));
      removeDraft(id);
    },
    onDetach: detachSession,
    onAttach: attachSession,
    onSetFlags: handleSetSessionFlags,
    onFork: forkSession,
    onDelete: deleteTask,
    onMarkUnread: markSessionUnread,
    onToggleArchived: () => {
      if (draftsShown) setOpenDraftId(null);
      setDraftsShown(false);
      setShowArchived((v) => draftsShown || !v);
    },
    onToggleDrafts: () => {
      if (draftsShown) setOpenDraftId(null);
      else setShowArchived(false);
      setDraftsShown(!draftsShown);
    },
    onInstallUpdate: () => void installUpdate(),
    onOpenSettings: () => setSettingsOpen(true),
  });

  // Pages with no tabs for the strip: the sheet reaches up behind the header.
  const tallSheet = pageOpen || (!shownSession && !newTaskPage);

  /// What a highlight's action target does here; the vocabulary is written
  /// down in CHANGELOG.md's own header. Null draws no button.
  const highlightAction = (target: string): (() => void) | null => {
    if (target === "new-task") return () => goToSession(handleNewSession);
    if (target === "new-bot")
      return () => {
        goToSession(handleNewSession);
        setBotServer(LOCAL);
        setBotToEdit(null);
        setNewBotOpen(true);
      };
    if (target.startsWith("https://")) return () => void openUrl(target).catch(console.error);
    const tab = /^settings\/(.+)$/.exec(target)?.[1];
    if (tab && isSettingsTab(tab))
      return () => {
        setSettingsTab(tab);
        setSettingsOpen(true);
      };
    return null;
  };

  return (
    <TooltipProvider>
    <SecretPartiesContext value={secretParties}>
    <MergeCardHostContext value={mergeCardHost}>
    <IssueStartContext value={issueStarter}>
    <DiffWorkerPool pair={codeThemePair}>
    {/* Hidden, not unmounted, while settings take the window: transcripts,
        scroll pins and drafts wait here. `display: none` is also what takes
        the browser's native view down, its pane measuring zero. */}
    <div className={cn("h-full w-full", settingsOpen && settingsReady && "hidden")}>
    <AppShell
      sidebarOpen={!collapsed}
      tall={tallSheet}
      // What sits before the tab row: the header's padding, the 28px sidebar
      // toggle and one gap. `ViewTabs` lines its row up from it, and a page's
      // lit tab starts where a task view's first one does.
      lead={`${tabsLead}px`}
      // The issues page fills the column, so the centred empty-composer state
      // is wrong there even with no session selected.
      centered={newTaskPage && !newTaskViewLit}
      panelLeft={panelSide === "left"}
      panelOpen={issuesOpen ? !!pickedIssue : pullsOpen ? !!pickedRow : !!shownSession && panelShown}
      backdrop={holidayDays && <HolidayBackdrop />}
      foot={holidayDays && <HolidayFoot />}
      overlay={singleDrop && <DropZone region={singleDrop.region} label={singleDrop.label} />}
      beside={<SplitPanes sessionId={pageOpen ? null : (rowSession?.sessionId ?? null)} body={splitBody} />}
      mainCard={
        litGroup && {
          key: litGroup.lead,
          grow: mainGrow,
          order: cardOrder(litGroup.keys.indexOf(litGroup.lead)),
          minWidth: litGroup.lead === "chat" || litGroup.lead.startsWith("task:") ? CHAT_MIN : undefined,
        }
      }
      // Chat's alone, and not a `TabBody` — the other views answer questions
      // about a repository rather than about a conversation, and a split is
      // already several conversations side by side, where a crew beside one
      // pane of it would be a third arrangement of the same column.
      crewStacked={!crewBeside}
      crew={
        crewDrawn || subtaskRows.length > 0 ? (
          <>
            {crewDrawn && (
              <Crew
                stacked={!crewBeside}
                rows={crewAsks}
                paneState={paneState}
                onOpen={(id) => void handleSelectSessionIndexItem(id)}
                chat={paneChat}
              />
            )}
            {!crewBeside && <Subtasks rows={subtaskRows} onOpen={openSubtask} />}
          </>
        ) : undefined
      }
      sidebar={
        <Sidebar
          {...sidebarHandlers}
          items={searchedSessions}
          bots={botList}
          newBotId={pageOpen ? undefined : newBot?.id}
          search={search}
          searchOpen={searchOpen}
          projects={spaceProjects}
          space={space}
          spaces={spaces}
          projectFilter={projectFilter}
          statusBySession={statusBySession}
          unreadWorking={unreadWorking}
          askingSessions={sidebarAsking}
          subtasks={subtasks}
          prFor={prMarks.prFor}
          // Cleared while the page is up. The column is showing issues, so a
          // lit row would name a session that is nowhere on screen — and the
          // selection itself is kept, which is what makes coming back free.
          // A task lit in a bot's row keeps the bot's row marked: the task
          // has none, and the bot's chat is one tab away.
          selectedSessionId={pageOpen ? null : strip?.owner ?? selectedSessionId}
          collapsed={collapsed}
          groups={spaceGroups}
          splitLearned={splitLearned}
          issuesOpen={issuesOpen}
          pullsOpen={pullsOpen}
          drafts={sidebarDrafts}
          openDraftId={pageOpen ? null : openDraftId}
          archivedShown={archivedShown}
          archivedRequested={archivedRequested}
          draftsShown={draftsShown}
          updateStatus={updateStatus}
          updateBlocked={anyRunning}
          updateManual={updateManual}
        />
      }
      header={
        <header
          // `overflow-hidden` is the containment: whatever runs out of room in
          // here must clip at the column's edge, never spill over the pane
          // beside it. Every child below decides how it gives up width; this
          // decides that it has to.
          //
          // It spans the window, sidebar and panes below it, so it is the row
          // that clears the traffic lights — fullscreen and Linux have none. A step darker
          // than the window, so the active tab can stand out of it the way a
          // browser's does.
          className={cn(
            // No fill of its own: it floats over the frame, whose strip above
            // the sheet is what gives this row its colour.
            "relative flex h-(--titlebar-h) shrink-0 items-center gap-2 overflow-hidden px-3",
            lights && "pl-(--traffic-lights-w)",
          )}
          // `deep`, not bare: bare drags only on direct hits, so every label
          // inside this row was a dead strip in a titlebar that looks uniform.
          // Buttons still block on their own — Tauri stops walking up at any
          // clickable element that carries no attribute of its own.
          data-tauri-drag-region="deep"
        >
          {/* Always here, open or shut: the sidebar sits under this row now,
              so the toggle no longer has a strip of its own to live in. */}
          <SidebarToggle
            onToggle={toggleSidebar}
            // With no traffic lights it sits over the rail: 12px padding puts
            // its centre at 26px, the rail's icons at 28. A nudge, not
            // padding, so `--tabs-lead` still holds.
            // Above the tab row, whose first 10px reach under it with the sidebar
            // shut (`data-after-toggle`): its clicks stay its own.
            className={cn("relative z-1", !lights && sidebarDrawn === SIDEBAR_RAIL && "translate-x-0.5")}
          />

          {/* Over the sidebar's right end, out of the flow so the tabs do not
              move. It belongs to the sidebar, so it goes when the sidebar does —
              and on a hidden session, whose way back to its parent runs
              through this same strip. ⌘, still opens settings there. The rail's
              end sits under the traffic lights, so it draws its own gear. */}
          {sidebarDrawn > SIDEBAR_RAIL && !(!pageOpen && shownSession && crumb) && (
          <div
            className="absolute top-1/2 flex shrink-0 -translate-y-1/2 items-center gap-1"
            style={{ right: `calc(100% - ${sidebarDrawn}px + 0.5rem)` }}
          >
            {/* Only once a space exists — before that the switcher has nothing
                to switch, and New space lives in Settings. */}
            {spaces.length > 0 && (
              <SpaceSwitcher
                spaces={spaces}
                value={space}
                // Only while the dialog is actually up: it is cleared on close,
                // so a cancelled naming puts the switcher back on All Spaces.
                naming={settingsOpen && namingSpace}
                onChange={changeSpace}
                onNew={openNewSpace}
              />
            )}
            <SettingsButton onOpen={() => setSettingsOpen(true)} />
          </div>
          )}

          {/* With a session up, the session is the strip's first tab and the
              header has nothing left to say; it stays for the pages that are
              not a session — the issues page, a new task. */}
          {/* A hidden session has no sidebar row, so this is the way back to
              the session that started it. */}
          {!pageOpen && shownSession && crumb && (
            <button
              type="button"
              onClick={() =>
                goToSession(() => void handleSelectSessionIndexItem(crumb.sessionId))
              }
              className="max-w-40 shrink-0 cursor-pointer truncate text-ui text-muted-foreground transition-colors hover:text-foreground"
            >
              {crumb.title} /
            </button>
          )}
          {newTaskPage && (
            <NewTaskTabs alignX={sidebarDrawn < tabsLead ? 0 : sidebarDrawn} afterToggle={sidebarDrawn < tabsLead} />
          )}
          {!pageOpen && shownSession && rowSession && (
            <ViewTabs
              // With a task tab lit, still the bot's row: its chat, pages and
              // files, the task tabs after them.
              sessionId={rowSession.sessionId}
              browserId={browserOf(rowSession.sessionId)}
              // The group's name over a grid, for the reason the header gave:
              // each pane already names its own session. The project is left
              // off where the sidebar is already filtered down to it.
              title={
                mainGroup
                  ? groupName(mainGroup)
                  : projectFilter
                    ? rowSession.title
                    : withProject(rowSession, botAt(bots, rowSession.projectPath)?.name ?? projectTitle(rowSession.projectPath))
              }
              // The lit task's, over a bot's row: a bot's task can run on
              // another machine than the bot.
              machine={mainGroup ? undefined : serverOfPath(shownSession.projectPath)}
              // A bot chat's header is the bot's name, renamed with the bot.
              rename={
                mainGroup || botAt(bots, rowSession.cwd)
                  ? undefined
                  : {
                      title: rowSession.title,
                      save: (title) =>
                        void invoke("rename_session", { sessionId: rowSession.sessionId, title }).catch(
                          (e) => console.error("rename failed", e),
                        ),
                    }
              }
              tab={stripOwner ? viewTabs[stripOwner.sessionId] ?? "chat" : viewTab}
              onChange={
                stripOwner
                  ? (tab) => {
                      setViewTabs((prev) => ({ ...prev, [stripOwner.sessionId]: tab }));
                      void handleSelectSessionIndexItem(stripOwner.sessionId);
                    }
                  : setViewTab
              }
              working={stripOwner ? statusBySession[stripOwner.sessionId] === "in_progress" : busy}
              branch={prBranch}
              cwd={shownSession.cwd}
              tasks={
                strip
                  ? {
                      items: (taskTabs[strip.bot] ?? []).map((t) => {
                        const item = sessionIndexItems.find((i) => i.sessionId === t.sessionId);
                        return {
                          sessionId: t.sessionId,
                          title: item?.title ?? t.title,
                          working: statusBySession[t.sessionId] === "in_progress",
                          machine: item ? serverOfPath(item.projectPath) : serverOfSession(t.sessionId),
                        };
                      }),
                      lit: strip.lit,
                      onPick: (id) => pickTaskTab(strip.bot, id),
                      onClose: (id) => setTaskTabs((prev) => closeTaskTab(prev, id)),
                      onReopen: (id) =>
                        setTaskTabs((prev) =>
                          openTaskTab(prev, strip.bot, {
                            sessionId: id,
                            title: sessionIndexItems.find((i) => i.sessionId === id)?.title ?? "Task",
                          }),
                        ),
                    }
                  : undefined
              }
              picks={
                strip
                  ? {
                      items: (pickTabs[strip.bot] ?? []).map((t) => ({
                        ...t,
                        title: pickTitle(t.target),
                        filesKey: pickFilesKey(t),
                      })),
                      lit: pickLit[strip.bot] ?? null,
                      canDiff: botTasks.length > 0,
                      onPick: (id) => showPick(strip.bot, strip.owner, id),
                      onAdd: (kind) => {
                        const target = newPickTarget(kind, strip.bot, botTasks);
                        if (!target) return null;
                        const id = crypto.randomUUID();
                        setPickTabs((prev) => addPickTab(prev, strip.bot, { id, kind, target }));
                        showPick(strip.bot, strip.owner, id);
                        return id;
                      },
                      onClose: (id) => {
                        forgetOpenFilesUnder(`pick:${id}:`);
                        setPickTabs((prev) => closePickTab(prev, strip.bot, id));
                      },
                      onReopen: (kind, target) => {
                        const id = crypto.randomUUID();
                        setPickTabs((prev) => addPickTab(prev, strip.bot, { id, kind, target }));
                        return id;
                      },
                    }
                  : undefined
              }
              subagents={
                stripOwner
                  ? undefined
                  : {
                      items: (subagentTabs[rowSession.sessionId] ?? []).map((t) => {
                        const run = subagents.find((r) => r.id === t.id);
                        return { id: t.id, label: t.title, working: !!run && !run.done };
                      }),
                      lit: subagentLit[rowSession.sessionId] ?? null,
                      onPick: (id) => {
                        setSubagentLit((prev) => ({ ...prev, [rowSession.sessionId]: id }));
                        setViewTab("subagent");
                      },
                      onClose: (id) => closeSubagentTab(rowSession.sessionId, id),
                      onReopen: (id) => {
                        const run = subagents.find((r) => r.id === id);
                        if (!run) return;
                        openSubagentTab(rowSession.sessionId, run);
                        // Back in the row, the reader left where they are.
                        setViewTabs((prev) => ({ ...prev, [rowSession.sessionId]: viewTab }));
                      },
                    }
              }
              // Not past a parent's breadcrumb, whose width the lead leaves out.
              // Nor where the sidebar ends short of the lead, as the rail does
              // beside a windowed Mac's traffic lights: the row cannot reach
              // the sheet's edge, so it sits after the toggle as with the
              // sidebar shut, and the sheet keeps its round corner.
              alignX={crumb || sidebarDrawn < tabsLead ? 0 : sidebarDrawn}
              afterToggle={!crumb && sidebarDrawn < tabsLead}
            />
          )}
          {/* Keeps the far end at the far end on pages with no tab row. */}
          {(pageOpen || !shownSession) && <div className="min-w-0 flex-1" />}


          {issuesOpen
            ? // Only once something is open to close. Nothing on this page can
              // *open* the pane — a row does that — so a toggle drawn at rest
              // would be a control with one dead state.
              pickedIssue && (
                <PanelToggle onToggle={() => setPickedIssue(null)} />
              )
            : pullsOpen
              ? pickedRow && <PanelToggle onToggle={() => setPickedPr(null)} />
            : shownSession && (
                <>
                  <PanelActions
                    // In the Files view alone: the file on screen, or the
                    // session's directory where no file is open.
                    cwd={
                      viewTab === "files"
                        ? shownSession.cwd
                        : litPick?.kind === "files"
                          ? (pickItem(litPick.target)?.cwd ?? null)
                          : null
                    }
                    file={
                      fileShown
                        ? openFiles.find((f) => f.path === activeFile)
                        : litPickFile}
                    docStore={shownDocStore ?? undefined}
                  />
                  {/* A pull request, open or merged, stands in for the toggle and opens
                      the pane on itself; the pane's own tabs are inside it. */}
                  {prFace ? (
                    <ItemTab
                      icon={prFace.icon}
                      label={prFace.label}
                      active={panelShown}
                      onPick={() => {
                        if (!panelShown) setPanelTab("pr");
                        togglePanel();
                      }}
                      fixed
                      hint={
                        <>
                          Toggle panel
                          <ShortcutKeys ids={["panel.toggle"]} />
                        </>
                      }
                    />
                  ) : (
                    <PanelToggle onToggle={togglePanel} />
                  )}
                </>
              )}
          <WindowControls padded />
        </header>
      }
      panel={
        // The pane describes whatever the main column is showing. On the issues
        // page that is an issue and never a session — which is the whole reason
        // the session's pane is hidden there: left up, it went on describing
        // changes and a pull request belonging to work the reader had left.
        issuesOpen ? (
          <RightPanel
            side={panelSide}
            open={!!pickedIssue}
            // A word rather than a tab row: there is one thing in this pane
            // and nothing to switch to. "Details" and not "Issue", which would
            // name the tab this replaced and say the same thing as the pane's
            // own contents.
            heading="Details"
            tab="issue"
            onTabChange={() => {}}
            refresh={{
              onRefresh: pickedIssueData.refresh,
              loading: pickedIssueData.loading,
            }}
            // In the strip rather than on the issue's own row, beside Refresh:
            // it acts on the issue the pane is showing, which is the pane's
            // whole subject — the same slot Open takes for a session.
          >
            <TabBody active>
              <MountOnce when>
              {pickedIssue && <IssueTasks issue={pickedIssue} />}
              <IssuePanel
                // No session, so no link to remove — the row draws its open-in-
                // tracker button and nothing else.
                sessionId={null}
                issues={pickedIssueRefs}
                onUnlink={() => {}}
                details={pickedIssueData.details}
                loading={pickedIssueData.loading}
                unavailable={pickedIssueData.unavailable}
              />
              {pickedIssue && (
                <IssueComposer key={pickedIssue.identifier} issue={pickedIssue} />
              )}
              </MountOnce>
            </TabBody>
          </RightPanel>
        ) : pullsOpen ? (
          <RightPanel
            side={panelSide}
            open={!!pickedRow}
            heading="Details"
            tab="pr"
            onTabChange={() => {}}
            refresh={{ onRefresh: refreshPickedPr, loading: pickedPrData.loading || pickedPrDetail.loading }}
          >
            {pickedRow && (
              // `MountOnce` is the Suspense boundary the lazy pane loads behind;
              // without one its first open suspends the whole window.
              <TabBody active>
                <MountOnce when>
                  <PullDetail
                    // One mount per PR, so picked comments never carry across.
                    key={pickedRow.mark.url}
                    row={pickedRow}
                    data={pickedPrData}
                    detail={pickedPrDetail}
                    sessions={sessionsForRow(pickedRow)}
                    bots={botsForRow(pickedRow)}
                    botOf={botOfPrSession}
                    server={prServer(prCheckoutPlan(pickedRow))}
                    checkout={prCheckoutPlan(pickedRow)}
                    onOpenSession={openPrSession}
                    machines={prMachines(pickedRow)}
                    onStart={(prompt, picks, bot, onCloning, machine) =>
                      startPrSession(pickedRow, prompt, picks, bot, onCloning, machine)
                    }
                  />
                </MountOnce>
              </TabBody>
            )}
          </RightPanel>
        ) : // Mounted whenever a session is, open or not — closing or switching
        // tabs only hides, so reopening shows what was already there instead of
        // refetching and re-highlighting it. `active` is what stops the hidden
        // changes tab from snapshotting the working tree in the background.
        shownSession ? (
          <RightPanel
            side={panelSide}
            open={panelShown}
            tab={activeTab}
            onTabChange={setPanelTab}
            tabs={tabs}
            switcher={!!selectedBot}
            counts={selectedBot ? { tasks: crew.filter((r) => !r.item.aside).length } : undefined}
            widthKey={shownSession.sessionId}
            // Not in a bot's pane, whose strip would hold Refresh alone and
            // read as an empty header: its views draw their own.
            refresh={selectedBot ? null : panelRefresh}
            cwd={shownSession.cwd}
          >
            <TabBody active={activeTab === "changes"}>
              <MountOnce when={panelShown && activeTab === "changes"}>
              <ChangesPanel
                cwd={shownSession.cwd}
                baseline={baseline}
                onOpenRepo={() => setViewTab("changes")}
                {...shownChanges}
              />
              </MountOnce>
            </TabBody>
            <TabBody active={activeTab === "tasks"}>
              <TasksPanel
                rows={crew}
                prOf={taskPr}
                onOpen={(id, alone) => void openTask(id, alone)}
                onSetFlags={handleSetSessionFlags}
                onFork={forkSession}
                onDelete={deleteTask}
                onDetach={detachSession}
                onFixConflicts={(row, pr) => askToFixConflicts(row.item, pr.number)}
                onMerge={mergeRow}
                mergeBlock={(row, pr) => taskMergeBlock(serverOfPath(row.item.cwd), pr.url)}
                now={stalled.now}
              >
                {selectedBot && (
                  <BotRuns
                    sessionId={shownSession.sessionId}
                    also={[...earlierIds].reverse()}
                    runs={subagents}
                    selectedId={selectedSubagentId}
                    resultByCallId={resultByCallId}
                    live={busy || backgroundTasks.length > 0}
                    liveTaskIds={liveTaskIds}
                    onSelect={setSelectedSubagentId}
                    onOpen={(run) => openSubagentTab(shownSession.sessionId, run)}
                    onStopTask={handleStopTask}
                  />
                )}
              </TasksPanel>
            </TabBody>
            <TabBody active={activeTab === "more"}>
              <MorePanel
                shown={panelShown && activeTab === "more"}
                todos={sessionTodos}
                live={busy}
                attachments={attachmentLogs}
                subagents={{
                  runs: selectedBot ? [] : panelRuns,
                  selectedId: selectedSubagentId,
                  resultByCallId,
                  live: busy || backgroundTasks.length > 0,
                  onSelect: setSelectedSubagentId,
                  onOpen: stripOwner ? undefined : (run) => openSubagentTab(shownSession.sessionId, run),
                  onStopTask: handleStopTask,
                }}
                library={
                  selectedBot && library.library
                    ? {
                        library: library.library,
                        sessionId: shownSession.sessionId,
                        error: library.error,
                        onPin: library.setPinned,
                        onRemove: library.remove,
                      }
                    : undefined
                }
                routines={
                  selectedBot
                    ? {
                        routines: routines.routines,
                        now: stalled.now,
                        onPause: routines.setPaused,
                        onDelete: routines.remove,
                        onSave: routines.save,
                        error: routines.error,
                        onClearError: routines.clearError,
                      }
                    : undefined
                }
              />
            </TabBody>
            <TabBody active={hasPrTab && activeTab === "pr"}>
              <MountOnce when={panelShown && hasPrTab && activeTab === "pr"}>
              <PrPanel
                branch={prBranch}
                cwd={shownSession.cwd}
                {...pullRequests}
                // Pinned at the press: with no pick the default follows an
                // *open* PR, so a merge would flip the pane to Changes under
                // the reader waiting to see it land.
                act={(number, action) => {
                  setPanelTab("pr");
                  return pullRequests.act(number, action);
                }}
              />
              </MountOnce>
            </TabBody>
            <TabBody active={hasDocsTab && activeTab === "docs"}>
              {/* On having docs rather than on being shown: its watcher is
                  what flags a doc changed on disk, open tab or not. */}
              <MountOnce when={hasDocsTab}>
              <DocsPanel
                sessionId={selectedSessionId}
                active={panelShown && activeTab === "docs" && viewTab === "chat"}
                refreshButton={selectedBot ? docsRefresh : undefined}
              />
              </MountOnce>
            </TabBody>
            <TabBody active={hasPlanTab && activeTab === "plan"}>
              <PlanPanel sessionId={selectedSessionId} />
            </TabBody>
            <TabBody active={hasIssueTab && activeTab === "issue"}>
              <MountOnce when={panelShown && hasIssueTab && activeTab === "issue"}>
              <IssuePanel
                // Keyed by the click, so the picked row opens even where the
                // reader had collapsed it.
                key={cardPick?.click}
                sessionId={selectedSessionId}
                issues={panelIssues}
                onUnlink={unlinkIssue}
                closable={looseCardIssue}
                onClose={closeCardIssue}
                refreshButton={selectedBot ? issueRefresh : undefined}
                {...issueData}
              />
              </MountOnce>
            </TabBody>
          </RightPanel>
        ) : null
      }
      footer={
        // Only under the transcript it writes into. The other views are not
        // conversations, and a composer under them would send into a session
        // the reader can't see. Safe to unmount: the draft and the attachment
        // tray are module-level stores precisely because the composer already
        // unmounts crossing the empty state.
        // `shownSession`, like the rest of the layout: gated on the snapshot,
        // the composer came up under Files or Diff for as long as a transcript
        // took to load.
        pageOpen || newTaskViewLit || (shownSession && viewTab !== "chat") ? null : (
        <ChatInput
          onSend={(message, attachments) => void sendFromComposer(message, attachments)}
          commands={slashCommands}
          commandsLoading={slashCommandsLoading}
          harness={harness}
          cwd={composerCwd}
          onStop={handleInterrupt}
          onCancelQueued={handleCancelQueued}
          onCancelRecording={recorder.escape}
          dictating={recorder.state !== "idle"}
          beam={
            HAS_DICTATION && (
              <AgentBeam active={recorder.state === "recording"} level={recorder.level} />
            )
          }
          dictation={
            HAS_DICTATION && <DictateControl
              state={recorder.state}
              startedAt={recorder.startedAt}
              discardArmed={recorder.discardArmed}
              savedAudio={recorder.savedAudio}
              onStart={() => void recorder.start()}
              onStop={() => void recorder.stop()}
              onCancel={() => void recorder.cancel()}
              onRetry={() => void recorder.retry()}
              canAgain={recorder.kept.has(composerKey)}
              onAgain={() => void recorder.again(composerKey)}
              // Reveals rather than opens: the reader asking for the file wants
              // to keep it, play it, or send it on, and Finder is the one place
              // all three are reachable. Same reasoning `pickFileOpener` gives.
              onReveal={() =>
                recorder.savedAudio && void revealItemInDir(recorder.savedAudio)
              }
            />
          }
          queuedCount={queuedMessages.length}
          busy={busy}
          sessionId={composerKey}
          isNewTask={!shownSession && !welcomeBot}
          onWordmark={holidayDays && <HolidayWordmark />}
          target={composerTarget}
          issuesConnected={issuesConnected}
          issueTrackers={integrations.connected}
          sessions={composerSessions}
          bots={composerBots}
          onSessionPickerOpen={refreshReachableSessions}
          modelTakesImages={modelTakesImages}
          error={error}
          onDismissError={() => setError(null)}
          archived={selectedSession?.archived ?? false}
          onUnarchive={() =>
            selectedSessionId &&
            void handleSetSessionFlags(selectedSessionId, { archived: false })
          }
          onRemoveWorktree={
            selectedSessionId && selectedSession?.worktreeName
              ? () =>
                  void askAboutWorktree(
                    selectedSessionId,
                    selectedSession.worktreeName as string,
                    selectedSession.title,
                    "dialog",
                  )
              : undefined
          }
          // None in a bot's chat: its folder holds notes, not work to hand off.
          handoff={
            noRepoWork ? null : (
              <HandoffRow
                actions={handoffActions(workStatus, sessionHasPr, !!selectedSessionId, handoffConfig)}
                // Straight out as a prompt, exactly as if it had been typed. A
                // turn already running queues it, like any other send.
                onSend={(prompt) => void handleSendMsg(prompt)}
                disabled={!selectedSessionId || !!sendHeld}
              />
            )
          }
          // On a new task, or a live one picked onto another agent (#1414): a
          // session's own agent already ran, so only a picked one can be missing.
          notice={
            sleepingBoat ? null : offlineServer ? (
              <ServerOfflineNotice server={offlineServer} />
            ) : (!selectedSessionId || (selectedSession && harness !== selectedSession.harness)) &&
              missingAgent &&
              !cloudTask &&
              !boatTask ? (
              <AgentMissingNotice agent={missingAgent} />
            ) : loggedOutAgent && authTurn && selectedSession && !acpSignIn ? (
              <LoginExpiredNotice
                agent={loggedOutAgent}
                server={activeServer}
                cwd={selectedSession.cwd}
                onHandled={() => setLoginHandled(authTurn)}
              />
            ) : null
          }
          pending={
            cloudFailure && cloudFailure.sessionId === selectedSessionId ? (
              <CloudFailedNotice
                message={cloudFailure.message}
                onRetry={retryCloud}
                onDismiss={() => setCloudFailure(null)}
              />
            ) : placing && !selectedSessionId ? (
              <CloudNotice step={placing} provider={boatSandbox ? providerLabel(providerOf(boatSandbox)) : null} />
            ) : cloudUnbuilt ? (
              <CloudSetupNotice
                project={cloudUnbuilt.split("/")[1]}
                onStartAnyway={() => {
                  setBareCloudOk(cloudUnbuilt);
                  retryCloud();
                }}
                onSetUp={() => {
                  openCloudProject(cloudUnbuilt, unbuiltOrg?.id);
                  setSettingsTab("cloud");
                  setSettingsOpen(true);
                }}
              />
            ) : sleepingBoat ? (
              <BoatNotice server={sleepingBoat} />
            ) : acpSignIn ? (
              // Not a blocking notice: the sign-in runs in a terminal Dray can't
              // watch, so the next send is how the reader finds out it took.
              <AcpSignInNotice
                agent={acpSignIn}
                server={activeServer}
                row={selectedSessionId ?? NEW_TASK_ROW}
                home={!selectedSessionId}
                onHandled={() => {
                  if (authTurn) setLoginHandled(authTurn);
                  setAcpHandled(acpKey);
                }}
              />
            ) : selectedSession && harness !== selectedSession.harness ? (
              // A bot chat or task picked onto another agent: the send switches it.
              <div className="mb-2 flex min-h-7 items-center gap-2 px-1">
                <AgentIcon harness={harness} brand className="size-3.5 shrink-0" />
                <p className="min-w-0 flex-1 truncate text-ui font-medium text-foreground">
                  Your next message goes to {labelOfAgent(harness)}
                </p>
              </div>
            ) : selectedItem?.continueAt && (
              <AutoContinueNotice
                at={selectedItem.continueAt}
                off={selectedItem.continueOff}
                onToggle={(on) =>
                  void invoke("set_auto_continue", { sessionId: selectedItem.sessionId, on }).catch(
                    setError,
                  )
                }
              />
            )
          }
          held={sendHeld}
          machineLine={attachingTo && <AttachLine pick={attachingTo} name={attachName} />}
          machineBlocked={attachBlocked}
          draftHint={
            openDraftId ? (
              <span className={cn("transition-colors duration-300", draftNudge && "text-foreground")}>
                Changes auto-saved
              </span>
            ) : (
              // "⌘S" on a Mac, "Ctrl+S" elsewhere, where the word runs into the key.
              draftChord && `${formatChords([draftChord])[0].join(IS_MAC ? "" : "+")} to save as draft`
            )
          }
          agentUpdate={
            !selectedSessionId && (
              <AgentUpdateLine
                harness={harness}
                waiting={overwritesInPlace(harness) && agentTurnRunning(harness)}
              />
            )
          }
          toolbar={
            <ComposerToolbar
              server={activeServer}
              harness={harness}
              onHarnessChange={setHarness}
              models={models}
              modelId={modelId}
              effort={effort}
              fast={fast}
              onFastChange={setFast}
              fastNote={fastNote}
              onModelChange={handleModelChange}
              onRefreshModels={refreshModels}
              onReloadModels={reloadModels}
              onSeedProvider={seedFxModels}
              loadingModels={loadingModels}
              permissionMode={permissionMode}
              onPermissionModeChange={setPermissionMode}
              projects={spaceProjects}
              projectPath={projectPath}
              onSelectProject={handleSelectProject}
              onAttachProject={handleAttachProject}
              branches={branches}
              branch={branch}
              onSelectBranch={handleSelectBranch}
              pendingBranch={pendingBranch}
              onConfirmBranchSwitch={confirmBranchSwitch}
              onCancelBranchSwitch={cancelBranchSwitch}
              useWorktree={useWorktree}
              onToggleWorktree={() => setUseWorktree((v) => !v)}
              worktreeBranch={worktreeBranch}
              onSelectWorktreeBranch={(branch) => setWorktreeBranch(branch)}
              onOpenWorktreeBranches={refreshBranches}
              onAttach={() => void pickAttachments(composerKey)}
              contextUsage={contextUsage}
              tasks={selectedBot ? { counts: taskCount, onOpen: () => showPanel("tasks") } : undefined}
              isNewSession={!selectedSessionId}
              agentSwitch={!!selectedBot}
              bot={newBot}
              busy={busy}
            />
          }
        />
        )
      }
    >
      {/* Hidden rather than unmounted, like everything else in this column:
          the list, its filters and its scroll survive a trip into a session and
          back, which is the trip this page exists to make. */}
      <TabBody active={issuesOpen}>
        <MountOnce when={issuesOpen}>
        <IssuesView
          active={issuesOpen}
          picked={pickedIssue}
          onPick={setPickedIssue}
          refreshRef={issuesRefreshRef}
          integrations={integrations}
          onAddTracker={() => {
            setSettingsTab("integrations");
            setSettingsOpen(true);
          }}
        />
        </MountOnce>
      </TabBody>

      <TabBody active={pullsOpen}>
        <MountOnce when={pullsOpen}>
          <PullsView
            rows={pullRows}
            loaded={pullsLoaded}
            answered={pullsAnswered}
            hasRepos={pullsSearch || pullsKeys.length > 0}
            missing={pullsMissing}
            errors={pullsErrors}
            offline={pullsSearch ? [] : pullsOffline}
            active={pullsOpen}
            people={pullsPeople}
            onPeople={(people) => {
              setPullsPeople(people);
              setPickedPr(null);
            }}
            scope={pullsScope}
            onScope={(scope) => {
              setPullsScope(scope);
              setPickedPr(null);
            }}
            owners={pullsOwners}
            owner={pullsOwner}
            onOwner={(owner) => {
              setPullsOwner(owner);
              setPickedPr(null);
            }}
            sessionsFor={sessionsForRow}
            botOf={botOfPrSession}
            onOpenSession={openPrSession}
            picked={pickedRow}
            onPick={setPickedPr}
            loading={pullsSearch ? prSearch.loading : pullsReading}
            onRefresh={refreshPulls}
          />
        </MountOnce>
      </TabBody>

      {/* Hidden rather than unmounted, the same bargain the right panel's tabs
          make: the transcript keeps its scroll position and its highlighted
          diffs, and the repo view keeps its selection and its reads. */}
      {newTaskTermLit && (
        <TabBody active>
          <MountOnce when>
            <TerminalView row={NEW_TASK_ROW} active onEmpty={() => unlightTerminal(NEW_TASK_ROW)} />
          </MountOnce>
        </TabBody>
      )}
      {newTaskPage && (
        <TabBody active={newTaskBrowserLit}>
          <MountOnce when={newTaskBrowserLit}>
            <BrowserPane key={newTaskBrowser.id} sessionId={newTaskBrowser.id} active={newTaskBrowserLit} />
          </MountOnce>
        </TabBody>
      )}
      <TabBody active={!pageOpen && !newTaskViewLit && viewTab === "chat"}>
      {mainGroup ? (
        <SplitView
          columns={paneColumns}
          focusedId={selectedSessionId}
          paneState={paneState}
          groups={spaceGroups}
          onFocus={(id) => void handleSelectSessionIndexItem(id)}
          onClose={closeSessionPane}
          onDrop={dropSession}
          active={!pageOpen && viewTab === "chat"}
          chat={paneChat}
        />
      ) : (
      // The single view is one drop target: a row let go here opens beside
      // the selected session, on whichever side it was let go.
      <div
        className="relative flex min-h-0 flex-1 flex-col"
        {...{ [DROP_ATTR]: selectedSessionId ?? undefined }}
      >
      <div className="min-h-0 flex-1">
        {/* A transcript its server has not answered for yet; the reconnect
            loads it. One already loaded keeps drawing what it has. */}
        {offlineServer && !selectedSession ? (
          <TranscriptSkeleton still={offlineServer.status !== "connecting"} sessionId={selectedSessionId} />
        ) : welcomeBot && !selectedSessionId ? (
          <BotWelcome messages={greetingOf(welcomeBot)} />
        ) : (
          <Chat
            {...paneState(selectedSessionId ?? "")}
            {...paneChat}
            bot={!!selectedBot}
            earlier={earlier}
            earlierLoading={earlier.length < earlierIds.length}
            taskOf={taskOf}
            onOpenBot={openBot}
            botFooter={
              <StalledTasks
                stalls={stalls}
                questions={questions}
                onReply={(reply) => {
                  if (!selectedSessionId) return;
                  setReply(selectedSessionId, reply);
                  focusComposer();
                }}
                onDismissQuestion={(q) => void dismissQuestion(q).catch((e) => console.error("[dismiss question]", e))}
                now={stalled.now}
                onOpen={(id, alone) => void openTask(id, alone)}
                onMerge={(row, pr, method, stall) =>
                  stall.via ? mergeVia(stall.via, row, pr, method) : mergeRow(row, pr, method)
                }
                mergeBlock={(row, pr, stall) => (stall.via ? null : taskMergeBlock(serverOfPath(row.item.cwd), pr.url))}
              />
            }
            unread={!!selectedSessionId && openedUnread === selectedSessionId}
            // Its own chords only while the chat tab is on screen.
            active={!pageOpen && viewTab === "chat"}
          />
        )}
      </div>
      {singleDrop && <DropZone region={singleDrop.region} label={singleDrop.label} />}
      </div>
      )}
      </TabBody>

      {selectedSession && (
        // Keyed by session so the selection, the sub-tab and the commit box
        // reset with it. Cheap to remount: the reads behind it are cached by
        // tree id at module level and survive the unmount.
        <TabBody active={!pageOpen && viewTab === "changes"}>
          <MountOnce when={!pageOpen && viewTab === "changes"}>
          <ChangesView
            key={selectedSession.sessionId}
            cwd={selectedSession.cwd}
            active={!pageOpen && viewTab === "changes"}
            revision={turnRevision}
            writeRevision={writeRevision}
            busy={busy}
          />
          </MountOnce>
        </TabBody>
      )}

      {selectedSession && (
        <TabBody active={!pageOpen && viewTab === "browser"}>
          <MountOnce when={fullBrowserOpen}>
          <BrowserPane
            sessionId={browserSession ?? selectedSession.sessionId}
            tasks={tasksIn(selectedSession.sessionId)}
            own={indexItemOf(browserSession ?? selectedSession.sessionId)}
            active={fullBrowserOpen}
          />
          </MountOnce>
        </TabBody>
      )}

      {selectedSession && (
        // Keyed by session so the expanded tree resets with it. The tab strip
        // does not: its store is per session and outlives the remount, so what
        // comes back is that session's own files.
        <TabBody active={!pageOpen && viewTab === "files"}>
          <MountOnce when={!pageOpen && viewTab === "files"}>
          <FilesView
            key={selectedSession.sessionId}
            sessionId={selectedSession.sessionId}
            cwd={selectedSession.cwd}
            active={!pageOpen && viewTab === "files"}
            revision={turnRevision}
          />
          </MountOnce>
        </TabBody>
      )}
      {rowSession && (
        // The row's terminals, on the machine each runs on (#1988).
        <TabBody active={!pageOpen && viewTab === "terminal"}>
          <MountOnce when={!pageOpen && viewTab === "terminal"}>
            <TerminalView
              row={rowSession.sessionId}
              active={!pageOpen && viewTab === "terminal"}
              onEmpty={() => setViewTab("chat")}
            />
          </MountOnce>
        </TabBody>
      )}
      {litSubagent && selectedSession && (
        <TabBody active={!pageOpen && viewTab === "subagent"}>
          {(() => {
            const run = subagents.find((r) => r.id === litSubagent.id);
            return run ? (
              <SubagentView
                key={run.id}
                run={run}
                sessionId={selectedSession.sessionId}
                cwd={selectedSession.cwd}
                resultByCallId={resultByCallId}
              />
            ) : null;
          })()}
        </TabBody>
      )}
      {litPick && selectedBotId && (
        <TabBody active={!pageOpen}>
          <MountOnce when>{pickBody(litPick, selectedBotId)}</MountOnce>
        </TabBody>
      )}
    </AppShell>
    </div>
    <BreakOverlay />
    {/* Outside `AppShell` on purpose: it is fixed to the window rather than
        placed in the layout, and the shell has no slot that isn't a pane. */}
    <BoatWarnings busy={boatBusy} />
    <NoticeStack
      onSelect={(id) => goToSession(() => void openNotice(id))}
      onOpenDrafts={() => {
        // The drafts list lives in the sidebar, as the search field does.
        setCollapsed(false);
        setShowArchived(false);
        setDraftsShown(true);
      }}
      // The session and the pane both, since the card is about something the
      // transcript does not show. The pick is written the same way
      // `usePullRequest`'s `onOpened` writes it — `activeTab` honours a
      // standing pick over the derived default.
      onOpenPr={(id) =>
        goToSession(() => {
          void openFromNotice(id);
          showPanel("pr", id);
        })
      }
      onDeleteWorktree={(id, title) => removeWorktree(id, "asked", title)}
    />
    {whatsNew?.kind === "card" && (
      <WhatsNewCard
        release={whatsNew.release}
        onDismiss={() => closeWhatsNew(false)}
        onView={() => closeWhatsNew(true)}
      />
    )}
    {whatsNew?.kind === "highlights" && (
      <WhatsNewPage
        highlights={whatsNew.highlights}
        actionFor={highlightAction}
        onClose={() => closeWhatsNew(false)}
      />
    )}
    {/* Same corner as What's New, so it waits for that card to go. */}
    {starPrompt && !whatsNew && <StarCard />}
    <DragGhost />
    <QuitDialog />
    <LinkDialog />
    {/* Mounted here rather than in the sidebar, which unmounts whole when it
        collapses and would take ⌘, with it. Not before idle, see
        `settingsWarm`. */}
    <MountOnce when={settingsOpen || settingsWarm}>
    <SettingsPage
      open={settingsOpen}
      onClose={closeSettings}
      initialTab={settingsTab}
      // Every project, not the active space's: this is where a project is filed
      // into one, and a list narrowed by the space would hide exactly the rows
      // somebody opens it to move.
      projects={projects}
      spaces={spaces}
      startNamingSpace={namingSpace}
      onSetProjectSpace={setProjectSpace}
      onSetProjectRunsOn={setProjectRunsOn}
      onRemoveProject={handleRemoveProject}
      onCreateSpace={createSpace}
      onRenameSpace={renameSpace}
      onRemoveSpace={removeSpace}
      onMoveSpace={moveSpaceBy}
      onMoveProject={moveProject}
      autoHidePanel={autoHidePanel}
      onAutoHidePanelChange={setAutoHidePanel}
      panelSide={panelSide}
      onPanelSideChange={setPanelSide}
      integrations={integrations}
      updateStatus={updateStatus}
      updateManual={updateManual}
      updateBlocked={anyRunning}
      onCheckUpdates={checkForUpdates}
      onInstallUpdate={installUpdate}
      updateChannel={updateChannel}
      onUpdateChannelChange={setUpdateChannel}
      // Where the Accounts tab runs its probes and opens its terminal: the
      // selected session's directory, the picked project otherwise. Empty is
      // ordinary — a new task has no session yet. This Mac's alone: the tab
      // signs agents in through a terminal here, which a remote server's
      // agents cannot use.
      cwd={composerCwd && serverOfPath(composerCwd) === LOCAL ? composerCwd : ""}
      onOpenChat={(chat) => goToSession(() => void handleSelectSessionIndexItem(chat.sessionId, chat))}
      onFixBaseApp={startBaseFix}
    />
    <SettingsReady onReady={setSettingsReady} />
    </MountOnce>
    <WorktreeDialog
      prompt={worktreeGap ? null : (worktreePrompts[0] ?? null)}
      onConfirm={(sessionId) => removeWorktree(sessionId)}
      onClose={closeWorktreePrompt}
    />
    {serverUpdateDialog}
    <NewBotDialog
      open={newBotOpen}
      // Kept through the close, so the title does not flip to New bot as it fades.
      editing={botToEdit}
      onOpenChange={(open) => {
        setNewBotOpen(open);
        if (!open) setBotServer(null);
      }}
      server={botServer ?? LOCAL}
      onServerChange={setBotServer}
      harness={botToEdit ? editChat?.harness : harness}
      // A new bot opens on Auto whatever the composer holds: a Plan thread
      // open behind the dialog says nothing about how the bot should run.
      defaultPermissionMode={botToEdit ? (editChat?.permissionMode ?? "auto") : "auto"}
      picker={
        <ModelSelector
          server={activeServer}
          harness={harness}
          onHarnessChange={setHarness}
          models={models}
          modelId={modelId}
          effort={effort}
          fast={fast}
          fastNote={fastNote}
          onFastChange={setFast}
          isNewSession
          busy={false}
          onChange={handleModelChange}
          onRefreshModels={refreshModels}
          onReloadModels={reloadModels}
          onSeedProvider={seedFxModels}
          loadingModels={loadingModels}
        />
      }
      pick={{
        harness,
        model: modelId,
        effort,
        fast,
      }}
      onStarted={(chat) => goToSession(() => void handleSelectSessionIndexItem(chat.sessionId, chat))}
      onMoved={setBotMoved}
    />
    <AlertDialog open={!!botToDelete} onOpenChange={(open) => !open && setBotToDelete(null)}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>Delete {botToDelete?.name}?</AlertDialogTitle>
          <AlertDialogDescription>
            Its instructions and memory go with it, and its chat is settled.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <AlertDialogAction
            destructive
            onClick={() => {
              const bot = botToDelete;
              if (!bot) return;
              void (async () => {
                // `delete_bot` settles the bot's open chat itself: with the
                // settled list up, the open one is not held here to settle.
                const server = serverOfBot(bot);
                await invoke("delete_bot", { id: bot.id }, server).catch((e) => setError(String(e)));
                // The Cloud machine stays: every cloud bot shares it, and it
                // goes only with the plan.
                await refreshBots(server);
                setBotDeleted(bot.id);
              })();
            }}
          >
            Delete
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
    </DiffWorkerPool>
    </IssueStartContext>
    </MergeCardHostContext>
    </SecretPartiesContext>
    </TooltipProvider>
  );
}

export default App;
