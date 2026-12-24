import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { ReplyStrip } from "@/components/chat/Replies";
import { clearReply, useReply } from "@/lib/replyTarget";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { CornerDownLeft, Paperclip, X } from "lucide-react";
import SendButton from "@/components/composer/SendButton";

import AttachmentTray from "@/components/composer/AttachmentTray";
import BotMentionMenu from "@/components/composer/BotMentionMenu";
import FileMentionMenu from "@/components/composer/FileMentionMenu";
import IssueMentionMenu from "@/components/composer/IssueMentionMenu";
import RichInput from "@/components/composer/RichInput";
import SessionMentionMenu from "@/components/composer/SessionMentionMenu";
import SlashCommandMenu from "@/components/composer/SlashCommandMenu";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import {
  addAttachmentPaths,
  readAttachments,
  clearAttachments,
  pasteAttachments,
  pickAttachments,
  removeAttachment,
  useAttachments,
} from "@/hooks/useAttachments";
import { useDraft } from "@/hooks/useDraft";
import { noteTyping } from "@/lib/typing";
import { useFileSearch } from "@/hooks/useFileSearch";
import { useHotkey } from "@/hooks/useHotkey";
import { chordFor } from "@/hooks/useShortcuts";
import { useBotMentionRepo } from "@/hooks/useBotMentionRepo";
import { useGithubRepo, useIssueSearch } from "@/hooks/useIssueSearch";
import { usePrMentions } from "@/hooks/usePrMarks";
import { useRecentCommands } from "@/hooks/useRecentCommands";
import { highlightSegments } from "@/lib/highlight";
import { applyIssue, bareIssueTag, cutRange, insertIssue, issueSpan, rememberIssueTitle } from "@/lib/issue";
import { slugKey } from "@/lib/pr";
import { chordFromKey, sameChord } from "@/lib/shortcuts";
import { filterPrs, prEmptyNote, prIdentifier } from "@/lib/prMention";
import { usePromptSuggestion } from "@/lib/promptSuggestions";
import { placeSegments } from "@/lib/richText";
import { LOCAL, serverOfPath } from "@/lib/transport";
import { forget, keepUploading, MAX_UPLOAD_BYTES, UPLOAD_DWELL_MS } from "@/lib/uploads";
import {
  canSwitchTracker,
  effectiveTracker,
  readIssueTracker,
  readMentionKind,
  setMentionKind,
  subscribeIssueTracker,
  type Connected,
} from "@/lib/issueTracker";
import { registerComposer, typeIntoComposer } from "@/lib/composerFocus";
import { continueList } from "@/lib/list";
import { selectionRange } from "@/lib/richDom";
import { applyMention, mentionSpan } from "@/lib/mention";
import { applyBot, applySession, filterSessions, sessionSpan } from "@/lib/sessionTag";
import {
  applyCommand,
  filterCommands,
  groupCommands,
  inlineCommands,
  inlineNames,
  parseSlashCommand,
  slashSpan,
  usedInline,
} from "@/lib/slash";
import { cn } from "@/lib/utils";
import { prewarmDictating, prewarmTyped } from "@/lib/prewarm";
import type {
  Attachment,
  Bot,
  FileMatch,
  Harness,
  QueuedMessage,
  SessionIndexItem,
  SlashCommand,
} from "@/types/events";

type ChatInputProps = {
  /// `attachments` is what the tray held. Only paths cross the bridge — the
  /// backend re-reads each one, so a pinned screenshot is never uploaded twice —
  /// but a prompt that ends up *queued* is drawn from these, rather than having
  /// its paths described a second time.
  onSend: (message: string, attachments: Attachment[]) => void;
  /// What the `/` picker offers. Empty until the backend's probe lands, and
  /// empty forever where the harness publishes none — fx, and Codex with no
  /// skills installed. A command typed by hand still works either way, since
  /// the CLI parses the text rather than the picker.
  commands?: SlashCommand[];
  /// Whether that probe is still out. The picker draws "this agent publishes no
  /// slash commands" on an empty list, which is only true once it has answered.
  commandsLoading?: boolean;
  /// The agent the prompt goes to, which decides whether a `/` past the start
  /// of the message opens the picker at all ([inlineCommands]).
  harness?: Harness;
  /// Where the `@` picker searches for files. The session's own directory, so a
  /// worktree session mentions paths inside its tree — the CLI resolves `@path`
  /// against the directory it was spawned in, and those are the same one.
  cwd?: string | null;
  /// An issue tracker is connected, so `#` opens a picker. Drawn in the
  /// placeholder and nowhere else — the picker itself simply finds nothing
  /// without one.
  issuesConnected?: boolean;
  /// *Which* trackers are connected, which is a different question: it decides
  /// whether the picker's header offers a switch, and which tracker the pick
  /// resolves to where the stored one has nothing behind it. Only `App`'s own
  /// read can answer it.
  issueTrackers?: Connected;
  /// What the `&` picker offers, already narrowed by `App` to this project's
  /// sessions an agent here could reach.
  sessions?: SessionIndexItem[];
  /// The other bots, set only in a bot's chat: there `@` lists these in place
  /// of files, since the bot's folder holds its notes and nobody mentions them.
  bots?: Bot[];
  /// The `&` picker opened, so what a remote machine reaches is worth asking
  /// again. Rows it adds arrive into the open list.
  onSessionPickerOpen?: () => void;
  /// Interrupts the running turn. Reachable while `busy` and the box is empty —
  /// with something typed the same button sends, since a prompt written during a
  /// turn is queued onto it rather than refused.
  onStop?: () => void;
  /// Takes back the newest prompt still waiting on the CLI, resolving to it so
  /// its text can go back in the box. `null` when the flush got there first.
  onCancelQueued?: () => Promise<QueuedMessage | null>;
  /// Esc on a recording in flight — the first arms its discard, the second
  /// throws it away — answering whether there was one.
  ///
  /// A prop rather than a hook here because the recorder lives in `App`, beside
  /// the settings page a first press has to open. Escape is bound in this
  /// component because that is where the one document-level handler lives.
  onCancelRecording?: () => boolean;
  /// How many prompts are waiting. Only decides whether Esc is bound — the rows
  /// themselves are drawn by the transcript, above this component.
  queuedCount?: number;
  /// Rendered outside the card — below it normally, above it on a new task. A
  /// node rather than the controls' own props, so this component keeps owning
  /// layout and measurement and nothing else.
  toolbar?: ReactNode;
  /// The dictate button and, while recording, the level and its two buttons.
  ///
  /// A node like `toolbar`, and for the same reason: the recorder lives in
  /// `App`, beside the settings page a first press has to open. It sits
  /// immediately left of Send, since both act on the message being written.
  dictation?: ReactNode;
  /// Laid over the card, for the dictation beam on its bottom edge — on a new
  /// task too, where the box has no edge of its own, since the beam is the
  /// only sign the microphone hears anything. Mounted for the card's whole
  /// life, so it fades out on stop.
  beam?: ReactNode;
  /// A recording or a transcription is under way, which **hides Send**.
  ///
  /// Dictation takes the row over while it runs: recording already offers a
  /// stop and a discard, and a third button that sends whatever is in the box
  /// is one the reader has to think about. Sent as a flag rather than read off
  /// `dictation`, which is an opaque node this component cannot inspect.
  dictating?: boolean;
  /// Drawn above the toolbar, and blocks sending while present.
  ///
  /// Separate from `error`: that reports something that was attempted and
  /// failed, this reports that nothing can be attempted yet. Only the second
  /// kind has a cure to offer, which is why it is a node and not a string.
  notice?: ReactNode;
  /// Drawn where `notice` is, but never blocks sending: something already
  /// arranged that a send would cancel, like an auto-continue.
  pending?: ReactNode;
  /// Drawn under the new-task composer, below the send hint. Informational
  /// only, unlike `notice`: it never blocks sending.
  agentUpdate?: ReactNode;
  /// Beside the new-task composer's send hint: how to save the text as a
  /// draft, or that the draft on screen saves itself.
  draftHint?: ReactNode;
  /// Where the picked machine stands with a project it lacks, under the
  /// new-task composer in place of the send hint.
  machineLine?: ReactNode;
  /// That machine can't get the project, so nothing sends until it can.
  machineBlocked?: boolean;
  /// Why sending is held, or `null`. Blocks like `notice` but is no failure:
  /// the agent's CLI is updating, and a session should start on the new one.
  held?: string | null;
  /// Whether the picked model can be handed an image at all.
  ///
  /// `true` where nothing says otherwise, which covers the model list not
  /// having landed and pi picking a model for itself — Dray has no answer in
  /// either case, and a warning drawn on a guess is worse than none.
  modelTakesImages?: boolean;
  /// The "hand it back" actions, clipped to a sliver above the card and opening
  /// on hover. A node for the toolbar's reason, and placed here rather than by
  /// the shell so it sits inside the same `max-w-3xl` column and against the
  /// card's own top edge — it clips itself to that edge, so nothing can come
  /// between them. Absent on a new task: there is no session to send into.
  handoff?: ReactNode;
  busy?: boolean;
  /// Which session's draft is in the box, and what the composer refocuses on
  /// when the user switches. `null` is the new task's own draft, not the
  /// absence of one.
  sessionId?: string | null;
  /// No session yet, so the composer stands alone mid-window. Nothing sits
  /// behind it to separate it from: the card drops its fill, border, and
  /// padding, the toolbar moves above — reading order runs settings first, then
  /// the box they apply to — and the send button gives way to a keyboard hint.
  isNewTask?: boolean;
  /// Laid over the new-task page's wordmark, in its 120 × 40 box.
  onWordmark?: ReactNode;
  /// The title of the session this box sends into, named in the placeholder.
  /// Only while a split view is up: one composer under several transcripts is
  /// one box that can send into the wrong session, so the box says where
  /// before anything is typed — and in the placeholder rather than a row of
  /// its own, which grew the card. Single view leaves it unset; the header
  /// above already names the session.
  target?: string | null;
  /// A backend failure, shown above the composer. Lives here rather than in the
  /// shell so it inherits the form's `max-w-3xl` column and lines up with the
  /// input; the transcript is the wrong home for it, since most of these fail
  /// before any session exists to have a transcript.
  error?: string | null;
  onDismissError?: () => void;
  /// A settled session takes no new turns, so the composer is replaced by the one
  /// control that can change that. Handled here rather than in the shell so the
  /// bar inherits the form's column and sits exactly where the card would.
  archived?: boolean;
  onUnarchive?: () => void;
  /// Only set while the session still has a worktree on disk, which is what
  /// retires the button: the removal clears `worktreeName`, so the control
  /// goes away because the thing it acted on did.
  onRemoveWorktree?: () => void;
};

const MAX_ROWS = 10;
// The empty state has no transcript above it to crowd, so the box can take a lot
// more of the window before it starts scrolling. Capped rather than unbounded
// because this composer is centered: past the window's height it would overflow
// off both ends at once, putting the wordmark past the top edge with nothing to
// scroll it back.
const NEW_TASK_MAX_ROWS = 20;

// The file is the source, so editing the logo needs no change here — but an
// <img> paints the file's own fill and this has to take the page's text color.
// So it is a mask over a `currentColor` background: the SVG supplies the shape,
// the CSS supplies the ink. Prefixed as well as not, for the older WebKit a
// Linux build runs on.
const WORDMARK_MASK = {
  maskImage: "url(/assets/dray-logo.svg)",
  WebkitMaskImage: "url(/assets/dray-logo.svg)",
  maskSize: "contain",
  WebkitMaskSize: "contain",
  maskRepeat: "no-repeat",
  WebkitMaskRepeat: "no-repeat",
  // `contain` + `left` is what makes the box tolerant of a redrawn logo: the
  // mark fits inside it at whatever aspect ratio the file has, rather than
  // being stretched to a ratio hardcoded here.
  maskPosition: "left",
  WebkitMaskPosition: "left",
} as const;

// One array for "none passed", so the memos keyed on `commands` hold.
const NO_COMMANDS: SlashCommand[] = [];

/// What the `/` picker says instead of nothing. Names no agent: it is drawn for
/// fx, which publishes none at all, and for a Codex session with no skills
/// installed, and the reader's question — is this list empty or is the app
/// broken — has the same answer both times.
const NO_COMMANDS_NOTE = "This agent publishes no slash commands";

/// What the `&` picker says instead of nothing. Says *other* out loud, since
/// the reader is sitting in one: "no tasks" would read as the sidebar being
/// empty, which it plainly is not.
const NO_SESSIONS_NOTE = "No other tasks in this project";

const NO_BOTS_NOTE = "No other bots";

export default function ChatInput({
  onSend,
  commands = NO_COMMANDS,
  commandsLoading = false,
  harness,
  cwd = null,
  issuesConnected = false,
  issueTrackers = { linear: false, github: false },
  sessions = [],
  bots,
  onSessionPickerOpen,
  onStop,
  onCancelQueued,
  onCancelRecording,
  queuedCount = 0,
  toolbar,
  dictation,
  beam,
  dictating = false,
  notice,
  pending,
  agentUpdate,
  draftHint,
  held = null,
  machineLine,
  machineBlocked = false,
  modelTakesImages = true,
  handoff,
  busy = false,
  sessionId = null,
  isNewTask = false,
  onWordmark,
  target = null,
  error = null,
  onDismissError,
  archived = false,
  onUnarchive,
  onRemoveWorktree,
}: ChatInputProps) {
  const [message, setMessage] = useDraft(sessionId);
  // What a Reply button put here, sent with the next message.
  const reply = useReply(isNewTask ? null : sessionId);
  const suggestion = usePromptSuggestion(isNewTask ? null : sessionId);
  // Drawn in the placeholder's place while the box is empty, so typing anything
  // replaces it. A split view's target line wins: it says where a send lands.
  const ghost = message === "" && !target ? suggestion : null;
  const editorRef = useRef<HTMLDivElement | null>(null);
  const controlsRef = useRef<HTMLDivElement | null>(null);
  // Past one line the text takes the card's whole width and the controls drop
  // under it; one line keeps them beside it, so the resting height is unchanged.
  const [stacked, setStacked] = useState(false);
  const stackedRef = useRef(stacked);
  stackedRef.current = stacked;
  // The draft the last swap was made for. A swap reflows the very text it
  // measured, so in WebKit the same text can measure the other way once moved;
  // swapping back for it traded the two layouts every commit until React gave
  // up (#185) and unmounted the whole app, leaving the glass window empty.
  const swappedFor = useRef<string | null>(null);
  useLayoutEffect(() => {
    const box = editorRef.current;
    const controlsBox = controlsRef.current;
    if (!box || !controlsBox) return;
    const check = () => {
      if (!message) {
        swappedFor.current = null;
        return setStacked(false);
      }
      const range = document.createRange();
      range.selectNodeContents(box);
      const rect = range.getBoundingClientRect();
      const line = range.getClientRects()[0]?.height ?? rect.height;
      const oneLine = !message.includes("\n") && rect.height < line * 1.5;
      // Two thresholds, or the swap oscillates: text that wraps beside the
      // controls fits on one line without them. Back only once it would fit
      // beside them again — their width, the gap and the box's own padding.
      const room = box.clientWidth - controlsBox.offsetWidth - 16;
      const was = stackedRef.current;
      const next = was ? !(oneLine && rect.width <= room) : !oneLine;
      if (next === was || swappedFor.current === message) return;
      swappedFor.current = message;
      stackedRef.current = next;
      setStacked(next);
    };
    // Layout, not an ordinary effect: measured before paint, so a keystroke
    // crossing the line boundary moves the controls in the same frame. The
    // first try measured a frame late and every wrap flickered.
    check();
    const observer = new ResizeObserver(check);
    observer.observe(box);
    return () => observer.disconnect();
  }, [message, sessionId]);
  // Read by the session-switch effect below, which must stay keyed on the
  // session alone: the draft it wants is the one that arrived *with* that
  // switch, and depending on `message` would rerun it on every keystroke and
  // drag the caret back to the end mid-sentence.
  const messageRef = useRef(message);
  messageRef.current = message;

  // Where the caret is, tracked so the picker can tell a command being typed
  // from a slash that has already been left behind.
  const [caret, setCaret] = useState(0);
  // Escape shuts the picker without clearing what was typed. Cleared again as
  // soon as the caret leaves the command, so the next `/` reopens it.
  const [dismissed, setDismissed] = useState(false);
  const [activeIndex, setActiveIndex] = useState(0);

  const [recent, recordCommand] = useRecentCommands();

  const attachments = useAttachments(sessionId);
  const server = serverOfPath(cwd ?? "");
  // Dictating into a new task warms its agent the way typing does.
  useEffect(() => prewarmDictating(isNewTask && dictating), [isNewTask, dictating]);
  // A remote session cannot read a path on this Mac, so whatever is pinned
  // goes over at once, however it arrived — drop, paste, picker, a draft
  // reopened or a cancelled prompt handed back. Before a session exists the
  // files follow the reader from project to project, so they wait until the
  // reader has settled on one.
  const arrived = useRef({ server, at: performance.now() });
  useEffect(() => {
    if (arrived.current.server !== server) arrived.current = { server, at: performance.now() };
    if (server === LOCAL) return;
    const wait = isNewTask || !sessionId ? arrived.current.at + UPLOAD_DWELL_MS - performance.now() : 0;
    return keepUploading(server, () => readAttachments(sessionId), wait);
    // `attachments` only to start what was just pinned; the list is read live.
  }, [server, sessionId, isNewTask, attachments]);
  // Set while the OS is dragging files over the window. Tauri intercepts the
  // native drop before the webview sees it, so there are no HTML drag events to
  // read here — `onDragDropEvent` is the only source, and it reports paths
  // rather than `File` handles, which is exactly what the backend wants anyway.
  const [dragging, setDragging] = useState(false);

  // Two modes, and the difference is deliberate. With nothing typed this is
  // browsing, so the list is grouped — what you just used, then what shipped
  // with the harness, then what was installed. Once there is a query it is
  // searching, and headers would hide matches behind section chrome, so the
  // ranked list is drawn flat.
  const slash = slashSpan(message, caret);
  const query = slash?.query ?? null;
  // What comes before is what decides, not the offset: the send trims, so a
  // `/` after only blank lines still reaches the agent as a leading command.
  const midText = slash !== null && message.slice(0, slash.start).trim() !== "";
  const inlineSet = useMemo(() => inlineNames(commands, harness), [commands, harness]);
  const offered = useMemo(
    () => (midText ? inlineCommands(commands, harness) : commands),
    [midText, commands, harness],
  );
  const groups = useMemo(() => {
    if (query === null) return [];
    if (query === "") return groupCommands(offered, recent);

    const matches = filterCommands(offered, query, midText);
    return matches.length ? [{ label: null, items: matches }] : [];
  }, [offered, query, recent, midText]);

  // The two pickers are mutually exclusive without needing to be arbitrated:
  // the caret sits in exactly one token, and a token opening with `/` is not
  // one opening with `@`. Kept as two independent reads so
  // neither has to know the other exists.
  const mention = mentionSpan(message, caret);
  // No index at all in a bot's chat, which would only watch its notes.
  const files = useFileSearch(bots ? null : cwd, bots ? null : (mention?.query ?? null));
  const botQuery = mention?.query.toLowerCase() ?? "";
  const botMatches = mention && bots ? bots.filter((b) => b.name.toLowerCase().includes(botQuery)) : [];
  // `@` in a bot's chat with no other bot, said for the reason `noSessions` is.
  const noBots = mention !== null && bots?.length === 0;

  // The third of the same shape, and mutually exclusive with the other two for
  // the same reason: the caret sits in exactly one token, and a token opening
  // with `#` is neither one opening with `@` nor one opening with `/`.
  const issue = issueSpan(message, caret);
  // The pick is read here rather than passed down: it is a module store every
  // issue surface subscribes to, so the chips in this menu's own header move
  // the page's too without a prop between them. What *is* passed down is which
  // trackers are connected, which only `App`'s own read can answer.
  const trackerPick = useSyncExternalStore(subscribeIssueTracker, readIssueTracker);
  const tracker = effectiveTracker(trackerPick, issueTrackers);
  const mentionKind = useSyncExternalStore(subscribeIssueTracker, readMentionKind);
  const prsMode = issue !== null && mentionKind === "prs";
  // Not while dismissed: the listed key keeps its repo on a 30s poll.
  const listingPrs = prsMode && !dismissed;
  // A bot's folder has no remote, so its menu reads a repo the reader picks.
  const botRepo = useBotMentionRepo(bots ? cwd : null, issue !== null);
  const {
    issues,
    loading: issueRowsLoading,
    emptyNote: issueRowsNote,
  } = useIssueSearch(prsMode ? null : (issue?.query ?? null), tracker, cwd, botRepo);
  // Pull requests come off the PR marks cache the pull requests page reads, so
  // the menu adds no read of its own.
  const ownRepo = useGithubRepo(cwd, listingPrs && !botRepo);
  const prRepo = botRepo ? botRepo.repo : ownRepo;
  const prMarks = usePrMentions(prRepo ? slugKey(prRepo) : null, listingPrs);
  const prRows = useMemo(
    () =>
      listingPrs
        ? filterPrs(prMarks.prs, issue?.query ?? "").flatMap((pr) => {
            const identifier = prIdentifier(pr);
            return identifier ? [{ pr, identifier }] : [];
          })
        : [],
    [listingPrs, prMarks.prs, issue?.query],
  );
  const prsLoading = listingPrs && (prRepo === undefined || prMarks.loading);
  const issuesLoading = listingPrs ? prsLoading : issueRowsLoading;
  const noRepoNote = "No attached project is on GitHub.";
  const issuesNote = listingPrs
    ? prsLoading || prRows.length > 0
      ? undefined
      : botRepo?.repo === null
        ? noRepoNote
        : prEmptyNote(prRepo ?? null, issue?.query ?? "", prMarks.error)
    : botRepo?.repo === null && tracker === "github" && issueRowsNote
      ? noRepoNote
      : issueRowsNote;
  // The issue tags already in the prompt, so the list can mark them and a pick
  // can take one back out. Read through the chip pass, which is what knows where
  // a remembered title ends. The token being typed is skipped: `#DRA-53` typed in
  // full is already a tag to the parser, and it is the query, not a pick.
  // Lowercased, since a hand-typed `#dra-53` names the same issue as the row.
  const taggedIssues = useMemo(() => {
    if (!issue) return [];
    return placeSegments(highlightSegments(message), null).flatMap(({ segment, start }) =>
      segment.kind === "issue" && start !== issue.start
        ? [
            {
              identifier: (segment.inner ?? segment.text).slice(1).toLowerCase(),
              start,
              end: start + segment.text.length,
            },
          ]
        : [],
    );
  }, [message, issue?.start]);

  // The fourth, and exclusive with the other three for the same reason again:
  // the caret sits in one token, and a token opening with `&` is none of them.
  // Reads memory the app already holds, so unlike the `#` picker there is no
  // waiting state to draw.
  // Not memoized, unlike the command list beside it: this is one pass over the
  // sidebar's own array, where that one groups and ranks.
  const session = sessionSpan(message, caret);
  const sessionMatches = session ? filterSessions(sessions, sessionId, session.query) : [];
  // Whether `&` is worth naming in the placeholder. The same question the
  // picker answers, asked of the unfiltered list — one session in a project is
  // every project's first state, and a tag pointing at nothing but itself is a
  // feature the reader would go looking for and not find.
  const canMentionSession = filterSessions(sessions, sessionId, "").length > 0;
  // A project with nothing else in it, as against a query matching none of what
  // is there. The `/` picker's distinction exactly: a query that finds nothing
  // closes quietly, because the reader can see the list it failed against,
  // where a list that is empty *for good* has to say so or the key reads as
  // Dray being broken. The placeholder already withholds `&` here, so this is
  // for somebody who reached for it anyway.
  const noSessions = session !== null && !canMentionSession;
  const sessionPickerOpen = session !== null;
  useEffect(() => {
    if (sessionPickerOpen) onSessionPickerOpen?.();
  }, [sessionPickerOpen, onSessionPickerOpen]);

  // Flattened in render order, so arrowing through the list and drawing it
  // can't disagree about which row an index names.
  const commandMatches = useMemo(() => groups.flatMap((group) => group.items), [groups]);

  // Only the count is shared between the two pickers — the lists themselves stay
  // separate all the way to the pick, so nothing has to be narrowed back out of
  // a union that `mention` already decided.
  const rowCount = mention
    ? bots
      ? botMatches.length
      : files.length
    : issue
      ? listingPrs
        ? prRows.length
        : issues.length
      : session
        ? sessionMatches.length
        : commandMatches.length;
  // A harness that publishes none at all, as against a query matching none of
  // the ones it does — `/xyzzy` in a Claude session still shuts the picker
  // quietly, since there the reader can see what the list holds. Silence is
  // only wrong where the list is empty for good: three of the four harnesses
  // fill it, so a `/` that does nothing reads as Dray being broken rather than
  // as fx having no commands. Waits on the probe, and on there being a
  // directory to probe in — with no project attached the honest answer is
  // "nobody has been asked" rather than "there are none".
  const noCommands =
    query !== null && !midText && cwd !== null && !commandsLoading && commands.length === 0;
  // The `#` picker's own version of that, and it has to be counted here for the
  // same reason: a tracker with nothing to list answers no rows, no loading and
  // a sentence — so a menu opened on rows alone never opened at all, taking its
  // tracker-switch header with it. Which is the one control that gets the
  // reader to the tracker that *does* have issues.
  const noIssues = issue !== null && issuesNote !== undefined;
  // Rows, or one of the two cases a picker is worth drawing empty: the `#`
  // picker waiting on Linear, where placeholder rows say the list is coming
  // rather than absent, and the `/` picker on a harness with none, where one
  // sentence says the list is never coming. The `@` picker reads an index and
  // has neither state.
  const menuOpen =
    !dismissed &&
    (rowCount > 0 || issuesLoading || noCommands || noSessions || noBots || noIssues) &&
    (query !== null || mention !== null || issue !== null || session !== null);
  // Clamped rather than trusted: both lists arrive asynchronously, so a list
  // that shrinks under an already-moved selection would otherwise index past
  // its end — and an undefined row only shows up as a crash on the keystroke
  // that picks it.
  const active = Math.min(activeIndex, Math.max(rowCount - 1, 0));

  // Keyed on the query text rather than on the span, which is a fresh object
  // every keystroke and would reset the selection on a bare cursor move.
  const mentionQuery = mention?.query ?? null;
  const issueQuery = issue?.query ?? null;
  const sessionQuery = session?.query ?? null;
  useEffect(() => {
    setActiveIndex(0);
    if (query === null && mentionQuery === null && issueQuery === null && sessionQuery === null) {
      setDismissed(false);
    }
  }, [query, mentionQuery, issueQuery, sessionQuery, mentionKind]);
  // A message can hold several commands, so an Escape on one must not shut the
  // picker for the next one the caret moves into.
  const slashStart = slash?.start ?? null;
  useEffect(() => setDismissed(false), [slashStart]);

  const pickCommand = (command: SlashCommand) => {
    if (!slash) return;

    const next = applyCommand(message, slash, command.name);
    setMessage(next.text);
    setCaret(next.caret);
    editorRef.current?.focus();
  };

  const pickFile = (file: FileMatch) => {
    if (!mention) return;

    const next = applyMention(message, mention, file.path);
    setMessage(next.text);
    setCaret(next.caret);
    editorRef.current?.focus();
  };

  const pickBot = (bot: Bot) => {
    if (!mention) return;

    const next = applyBot(message, mention, bot.name, bot.id);
    setMessage(next.text);
    setCaret(next.caret);
    editorRef.current?.focus();
  };

  /// Picks a row, or takes its tag back out where the prompt already has one.
  /// `keepOpen` is ⌘-click or ⌘⏎: the tag goes in and the `#query` token stays,
  /// so the list stays up for the next pick. A plain pick consumes the token
  /// either way, the way it always has. A pull request is one more tag of the
  /// same shape, `#owner/repo#12 Title`, which the send resolves like an issue.
  const pickIssue = (picked: { identifier: string; title: string }, keepOpen = false) => {
    if (!issue) return;

    const placed = taggedIssues.filter((tag) => tag.identifier === picked.identifier.toLowerCase());
    let next = { text: message, caret };

    if (placed.length > 0) {
      // Back to front, so each cut leaves the earlier offsets where they were.
      for (const tag of placed.reverse()) next = cutRange(next.text, next.caret, tag.start, tag.end);
      const token = keepOpen ? null : issueSpan(next.text, next.caret);
      if (token) next = cutRange(next.text, next.caret, token.start, token.end);
    } else {
      // Nothing closes a title in the text, so the chip cannot find its end on
      // its own — this is the one place that knows where the title stops,
      // because it is the place that wrote it.
      rememberIssueTitle(picked.identifier, picked.title);
      next = keepOpen
        ? insertIssue(message, issue, caret, picked.identifier, picked.title)
        : applyIssue(message, issue, picked.identifier, picked.title);
    }

    setMessage(next.text);
    setCaret(next.caret);
    editorRef.current?.focus();
  };

  const pickPr = (row: (typeof prRows)[number], keepOpen = false) =>
    pickIssue({ identifier: row.identifier, title: row.pr.listing?.title ?? "" }, keepOpen);

  const pickSession = (picked: SessionIndexItem) => {
    if (!session) return;

    const next = applySession(message, session, picked.title, picked.sessionId);
    setMessage(next.text);
    setCaret(next.caret);
    editorRef.current?.focus();
  };

  /// The keyboard's way into whichever list is drawn. A click calls the same
  /// functions directly, so the two routes cannot diverge.
  const pickRow = (index: number, keepOpen = false) => {
    if (mention) {
      if (bots) {
        const bot = botMatches[index];
        if (bot) pickBot(bot);
        return;
      }
      const file = files[index];
      if (file) pickFile(file);
      return;
    }

    if (issue) {
      if (listingPrs) {
        const row = prRows[index];
        if (row) pickPr(row, keepOpen);
        return;
      }
      const picked = issues[index];
      if (picked) pickIssue(picked, keepOpen);
      return;
    }

    if (session) {
      const picked = sessionMatches[index];
      if (picked) pickSession(picked);
      return;
    }

    const command = commandMatches[index];
    if (command) pickCommand(command);
  };

  // Layout, so a question card mounting in the same commit focuses itself after
  // this and keeps the keys: the agent is blocked on it.
  useLayoutEffect(() => {
    editorRef.current?.focus();
    // The draft that just came back is text this composer has never had a caret
    // in, so the picker state left over from the session being switched away
    // from describes nothing here. Landing at the end is also where typing
    // resumes: a draft is an unfinished sentence.
    setCaret(messageRef.current.length);
    setDismissed(false);
  }, [sessionId]);

  // ⌥ as well as ⌘, so the chord can't collide with the webview's own ⌘O.
  useHotkey("attach", () => void pickAttachments(sessionId));

  // What Esc does, wherever focus is. Held in a ref so the listener below can
  // register once and still read current state. Returns whether it consumed the
  // key, which is what decides if the webview ever sees it.
  //
  // Appended rather than assigned: whatever is half-typed here is the user's
  // too, and replacing it would trade one loss for another. Focus follows the
  // text back, since taking a prompt back is the start of editing it.
  const escapeRef = useRef<() => boolean>(() => false);
  escapeRef.current = () => {
    // First, because it is the only state here holding a device open.
    if (onCancelRecording?.()) return true;

    // Shuts the picker without clearing what was typed.
    if (menuOpen) {
      setDismissed(true);
      return true;
    }

    // Takes back the newest prompt still waiting on the CLI.
    if (onCancelQueued && queuedCount > 0) {
      const before = message;
      // The attachments come back with it, pinned by `onCancelQueued` itself —
      // synchronously, so an Enter straight after this cannot send the sentence
      // without them.
      void onCancelQueued().then((cancelled) => {
        if (!cancelled) return;
        const restored = before ? `${before}\n${cancelled.text}` : cancelled.text;
        setMessage(restored);
        // Taking a prompt back is the start of editing it, so the caret lands
        // where the writing resumes rather than where it sat before the send.
        setCaret(restored.length);
        editorRef.current?.focus();
      });
      return true;
    }

    return false;
  };

  // Bound on the document, not on the editor: on the editor it only fired
  // while the box held focus, and every other press fell through unanswered.
  // Swallowed only when it did something; `main.tsx` swallows the rest so
  // Escape never leaves fullscreen.
  //
  // Bubble phase and skipped once handled, because Radix's layers listen in
  // capture and preventDefault when they dismiss — so an open dialog, menu or
  // lightbox spends the key before this sees it.
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      if (e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
      if (escapeRef.current()) e.preventDefault();
    };

    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, []);

  useEffect(() => {
    document.addEventListener("keydown", typeIntoComposer);
    return () => document.removeEventListener("keydown", typeIntoComposer);
  }, []);

  // The drop target is the whole window, not the card: a file aimed at the
  // composer while the transcript fills the screen would otherwise have to be
  // dropped on a 60px strip. The card is where the affordance is drawn, because
  // that is where the file is about to land.
  useEffect(() => {
    if (archived) return;

    let unlisten: (() => void) | null = null;
    let live = true;

    // `getCurrentWebview()` **throws** outside Tauri rather than rejecting, and
    // synchronously — so in a plain browser this took the whole effect down and
    // React unmounted the tree, leaving a blank page. Same trap `focus.ts`
    // already carries a `try` for. Costs the drop target under `pnpm dev` and
    // on the demo page, which is the one thing a browser could never do anyway.
    let webview;
    try {
      webview = getCurrentWebview();
    } catch {
      return;
    }

    void webview
      .onDragDropEvent((event) => {
        // `enter` and `over` are one state here — the drag is over the window
        // and hasn't been dropped. Treating `enter` as anything else flashes
        // the overlay off for the frame between it and the first `over`.
        if (event.payload.type === "enter" || event.payload.type === "over") {
          setDragging(true);
        } else if (event.payload.type === "drop") {
          setDragging(false);
          void addAttachmentPaths(sessionId, event.payload.paths);
        } else {
          setDragging(false);
        }
      })
      .then((off) => {
        // The listener is registered asynchronously, so an unmount can land
        // first — drop it straight away rather than leaking a handler that
        // writes into a session this composer has already left.
        if (live) unlisten = off;
        else off();
      });

    return () => {
      live = false;
      unlisten?.();
    };
  }, [sessionId, archived]);

  // `busy` no longer gates this: a prompt typed into a running turn is queued
  // rather than refused, and the CLI folds it into that turn on its own.
  //
  // A notice does gate it. Backend refuses the same send anyway, so this is not
  // the guard — it is what stops the reader finding that out by writing a
  // prompt and pressing a button that was never going to work.
  const canSend = !notice && !held && !machineBlocked && (message.trim().length > 0 || attachments.length > 0);

  /// Dictation and Send, drawn in exactly one of two places.
  ///
  /// Built once and placed by `singleLine` rather than written out twice: two
  /// copies of a submit button is two things to keep in step, and the one that
  /// is wrong is the one nobody is looking at.
  const controls = (
    <div ref={controlsRef} className="ml-auto flex shrink-0 items-center gap-1">
      {dictation}

      {/* One button, two jobs, and what is typed decides which. Stopping is what
          an empty composer during a turn is for; with text in it the prompt is
          queued onto the running turn instead, so Send has to stay reachable —
          refusing it is the behaviour this replaced. `type="button"` on Stop so
          pressing it can't also submit.

          Enter-to-send lives in `onKeyDown`, not in this button being the form's
          submitter, so the empty state can drop it for the hint below without
          losing the keyboard path. Neither `busy` nor a queue is reachable
          there — nothing runs before a session exists. */}
      {!isNewTask &&
        !dictating &&
        (() => {
          const stopping = busy && !canSend;

          return (
            <SendButton
              stopping={stopping}
              disabled={stopping ? !onStop : !canSend}
              onClick={stopping ? onStop : undefined}
              title={stopping ? "Stop" : held ? held : busy ? "Send — queued onto this turn" : "Send"}
            />
          );
        })()}
    </div>
  );

  const submit = () => {
    // Enter has its own path into here, so the disabled button is not the
    // guard — without this, the one route that never touches the button still
    // sends.
    if (notice || held || machineBlocked) return;

    const trimmed = message.trim();
    // An attachment on its own is a real prompt — dropping a screenshot and
    // pressing Enter is asking about the screenshot.
    if (!trimmed && !attachments.length) return;
    // A file the server would refuse can only fail the send; its tile says so.
    if (server !== LOCAL && attachments.some((a) => a.size > MAX_UPLOAD_BYTES)) return;

    // Recorded on send rather than on pick: choosing a command from the list
    // and then deleting it is not using it. Taken from the text, so a command
    // typed by hand counts the same as one picked.
    const command = parseSlashCommand(trimmed);
    if (command) recordCommand(command.name);
    for (const name of usedInline(trimmed, inlineSet)) recordCommand(name);

    onSend(trimmed, attachments);
    setMessage("");
    // The box is empty, so the caret has nowhere else to be — and left where it
    // was it would name a position past the end of whatever is typed next.
    setCaret(0);
    clearAttachments(sessionId);
  };

  // Returns before the form, so there is no disabled editor to focus and no
  // submit path to reach at all — a disabled input still reads as "type here,
  // but not now", and this session isn't waiting on anything.
  //
  // After the hooks above, which must stay unconditional: settling the open
  // session swaps this in under a mounted composer.
  //
  // The live composer is a card plus a 34px toolbar row beneath it. Only the card
  // has a settled counterpart, so that row's height is held below as empty space:
  // `pb-4` + 34px. Without it the bar sits 34px lower than every other session's
  // composer and the transcript shifts down with it.
  if (archived) {
    return (
      <div className="px-4 pb-[3.125rem]">
        {/* `px-3 py-3` is the live card's own padding, so the button's right edge
            lands where the submit button's does. The label carries the editor's
            extra `px-1` itself — inside the card those two sit on different
            edges, and matching only one of them is what reads as a shift. */}
        <div className="mx-auto flex max-w-3xl items-center justify-between gap-3 rounded-2xl border border-hairline bg-card px-3 py-3">
          <span className="px-1 text-prompt text-muted-foreground">
            Unsettle this task to send a follow-up.
          </span>

          {/* Unsettle keeps the right edge it has always had. Cleanup is the
              rarer of the two and reads as an aside to it, so it takes the
              ghost variant and sits inboard — the same "chrome doesn't lift"
              rule the toolbar's buttons follow. */}
          <span className="flex shrink-0 items-center gap-1">
            {onRemoveWorktree && (
              <Button variant="ghost" size="sm" onClick={onRemoveWorktree}>
                Delete worktree
              </Button>
            )}

            <Button variant="secondary" size="sm" onClick={onUnarchive}>
              Unsettle
            </Button>
          </span>
        </div>
      </div>
    );
  }

  return (
    <div className="px-4 pb-4">
      <form
        className="mx-auto max-w-3xl"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        {/* Decoration, so it is hidden from assistive tech. Sits on the form
            edge like the toolbar and the text below it. Height-sized so the
            mark scales with the layout rather than with a viewBox nobody
            reading this file should have to hold in their head. */}
        {isNewTask && (
          <div aria-hidden data-wordmark="" className="relative mb-4 h-10 w-full max-w-30">
            <div style={WORDMARK_MASK} className="size-full bg-current text-foreground/10" />
            {onWordmark}
          </div>
        )}

        {notice ?? pending}

        {/* Above the toolbar in both states, so the failure reads before the
            controls rather than after them. `whitespace-pre-wrap` because these
            are raw messages from git and the CLI, which carry their own line
            breaks — flattening them runs the offending filenames together.

            Dismiss sits at the right, out of the text's way entirely. It was on
            the left, which put it between the reader and the first word of
            every message and needed a `text-indent` on the first line to make
            room. A flex row with the button after the text costs neither. */}
        {error && (
          <div className="mb-2 flex items-start gap-2 px-1 text-ui text-destructive">
            <span className="min-w-0 flex-1 break-words whitespace-pre-wrap">{error}</span>
            {onDismissError && (
              <button
                type="button"
                onClick={onDismissError}
                aria-label="Dismiss error"
                className="mt-px shrink-0 rounded p-0.5 opacity-70 transition-opacity hover:opacity-100"
              >
                <X className="size-3.5" strokeWidth={2} />
              </button>
            )}
          </div>
        )}

        {/* Pulled left by the toolbar's own `px-1` plus the ghost button's 6px
            icon inset, so the `+` glyph — not the button box — lands on the
            same edge as the text below it. */}
        {isNewTask && <div className="-ml-2.5 pb-1.5">{toolbar}</div>}

        {/* Directly above the card and with no gap: the row runs on past its own
            reserve and behind the card, which is the opaque thing that hides it.
            Anything between the two would show the buttons through the gap and
            leave them floating rather than tucked. */}
        {!isNewTask && handoff}

        {/* The picker anchors to this wrapper rather than to the card, and it has
            to: an element carrying `backdrop-filter` is a backdrop root for
            everything inside it, so the list's own blur — nested in the card —
            sampled the card's empty interior instead of the transcript behind
            it, and did nothing at all. That is the same trap one layer out from
            the one that sends every menu through a portal. The wrapper's box is
            the card's, so `top-full`/`bottom-full` land where they always did.

            The ring lives on the card so the whole composer reads as one control.
            --input bakes in its own alpha, which makes Tailwind's /40-style opacity
            modifiers silently no-op, so both states set an explicit color.

            `bg-composer`, not `bg-card`, and that is a vibrancy fix rather than
            a colour change: the two tokens carry the same value, and they part
            on glass. `--card` becomes a 5.5% white veil, right for a surface
            sitting *in* the page; this one floats at the window's edge over a
            transcript that scrolls under it, so it takes `--veil-float` and the
            blur that makes it readable — the same pair every menu and dialog
            takes. It was the one raised surface that could never be glass, back
            when it hid the handoff row by being opaque; [HandoffRow] clips
            itself now, which is what freed it. */}
        <div className="relative">
          {/* Two separate consequences of the empty state, passed separately
              because they are separate things that happen to coincide. The
              toolbar sits above the input there and the window is empty below
              it, so the list opens downward — upward it would cover the controls
              it sits next to. And the card behind it has no fill or border, so
              the list drops its own to match. */}
          {menuOpen &&
            (mention ? (
              bots ? (
                <BotMentionMenu
                  bots={botMatches}
                  emptyNote={noBots ? NO_BOTS_NOTE : undefined}
                  activeIndex={active}
                  onPick={pickBot}
                  onHover={setActiveIndex}
                  bare={isNewTask}
                />
              ) : (
              <FileMentionMenu
                files={files}
                activeIndex={active}
                onPick={pickFile}
                onHover={setActiveIndex}
                bare={isNewTask}
              />
              )
            ) : issue ? (
              <IssueMentionMenu
                kind={mentionKind}
                issues={issues}
                prs={prRows}
                activeIndex={active}
                onPick={pickIssue}
                onPickPr={pickPr}
                repoPick={
                  botRepo && {
                    repo: botRepo.repo ?? null,
                    repos: botRepo.repos,
                    onPick: botRepo.pick,
                  }
                }
                tagged={new Set(taggedIssues.map((tag) => tag.identifier))}
                onHover={setActiveIndex}
                bare={isNewTask}
                loading={issuesLoading}
                emptyNote={issuesNote}
                tracker={tracker}
                canSwitch={canSwitchTracker(issueTrackers)}
                connected={issueTrackers}
              />
            ) : session ? (
              <SessionMentionMenu
                sessions={sessionMatches}
                emptyNote={noSessions ? NO_SESSIONS_NOTE : undefined}
                activeIndex={active}
                onPick={pickSession}
                onHover={setActiveIndex}
                bare={isNewTask}
                faces={!!bots}
              />
            ) : (
              <SlashCommandMenu
                groups={groups}
                activeIndex={active}
                onPick={pickCommand}
                onHover={setActiveIndex}
                bare={isNewTask}
                emptyNote={noCommands ? NO_COMMANDS_NOTE : undefined}
              />
            ))}

          <div
            className={cn(
              "relative rounded-2xl transition-colors",
              // `--edge-surface` and `--shadow-surface` are one pair, and exactly
              // one of them is drawn per mode. Light gets the shadow and a
              // transparent edge — under a shadow tuned this crisp, a border is a
              // second line saying the same thing. Dark gets the edge and no
              // shadow: a shadow under a dark card falls on something already
              // darker than itself, and the card is glass there, so being lighter
              // than the page does not draw the box on its own.
              !isNewTask &&
                "border border-edge-surface bg-composer shadow-[var(--shadow-composer,var(--shadow-surface))] backdrop-blur-xl",
            )}
          >
            {beam}

            {/* Covers the card rather than replacing anything, so the text and
                the tray stay legible underneath and the box doesn't resize the
                moment a file crosses the window. Inert to pointer events — the
                drop is the OS's, and Tauri delivers it whatever is on top. */}
            {dragging && (
              <div className="pointer-events-none absolute inset-0 z-10 flex items-center justify-center gap-2 rounded-2xl border-2 border-muted-foreground/25 bg-background/70 text-ui text-muted-foreground">
                <Paperclip className="size-3.5" strokeWidth={2} />
                Drop to attach
              </div>
            )}

            {/* What this message answers, above everything it will carry. */}
            {reply && (
              <div className="px-2 pt-2">
                <ReplyStrip
                  reply={reply}
                  onCancel={() => {
                    clearReply(sessionId);
                    editorRef.current?.focus();
                  }}
                />
              </div>
            )}

            {/* Inside the card and above the text, so an attachment reads as part
                of the message being composed rather than as a separate control.
                Padded on the same edges as the editor below it. */}
            {attachments.length > 0 && (
              <div className={cn("pt-3", isNewTask ? "px-0" : "px-3")}>
                <AttachmentTray
                  attachments={attachments}
                  server={server}
                  onRemove={(path) => {
                    removeAttachment(sessionId, path);
                    forget([path]);
                  }}
                  modelTakesImages={modelTakesImages}
                  onViewerClosed={() => editorRef.current?.focus()}
                />
              </div>
            )}

            {/* Controls ride the text's row at one line and wrap under it past
                that — see `stacked`. */}
            <div
              className={cn(
                "flex items-end gap-1 py-3",
                stacked && "flex-wrap",
                isNewTask ? "px-0" : "px-3",
              )}
            >
              <div className={cn("relative min-w-0 flex-1", stacked && "basis-full")}>
                <RichInput
                  // **One editor per session, because the undo stack lives in
                  // the editor.** Kept across a session switch, ⌘Z in the
                  // session moved to would restore the text of the one left, and
                  // the input event would write it into *this* session's draft.
                  // A remount is what ends a stack; the cost is focus, which a
                  // switch was not keeping anyway.
                  key={sessionId ?? "new"}
                  // Registered as well as held, so dictation can hand focus
                  // back from `App`, which has no route to this element.
                  innerRef={(el) => {
                    editorRef.current = el;
                    registerComposer(el);
                  }}
                  value={message}
                  inlineCommands={inlineSet}
                  caret={caret}
                  onChange={(next, at) => {
                    setMessage(next);
                    setCaret(at);
                    noteTyping(sessionId);
                    if (isNewTask) prewarmTyped();
                  }}
                  onCaretChange={setCaret}
                  onPasteFiles={() => pasteAttachments(sessionId)}
                  maxRows={isNewTask ? NEW_TASK_MAX_ROWS : MAX_ROWS}
                  // The two that are always there lead, and the two that come
                  // and go trail — so the line grows and shrinks at its end
                  // rather than reshuffling. `&` and `#` are named only where
                  // they would do something: a reader offered a tag they cannot
                  // use learns the app is missing a feature rather than that
                  // they haven't set one up.
                  //
                  // `&tasks`, not `&sessions`. Task is the word this app says
                  // out loud — the sidebar's own button is New task — where
                  // session is what the index, the CLI and this file call the
                  // same thing.
                  placeholder={
                    ghost ??
                    (!isNewTask && target
                      ? target
                      : [
                          isNewTask ? "Describe a task." : "Follow-up.",
                          bots ? "@bots." : "@files.",
                          "/skills.",
                          canMentionSession && "&tasks.",
                          issuesConnected && (issueTrackers.github ? "#issues and PRs." : "#issues."),
                        ]
                          .filter(Boolean)
                          .join(" "))
                  }
                  onKeyDown={(e) => {
                    // Enter is the composer's on its own and with Shift, and
                    // nobody else's: a modified one belongs to whatever document
                    // binding claims it — `queue.send` is CmdEnter by default and
                    // the reader may rebind it onto any modifier. Those listeners
                    // run *after* this one, so anything done here happens as well
                    // as the chord: picking a row, sending the draft, or growing a
                    // list marker behind a flush.
                    const plainEnter = !e.metaKey && !e.ctrlKey && !e.altKey;

                    // Whichever picker is open owns these keys, and only while it
                    // is — Enter completes the highlighted row instead of sending,
                    // which is the one place the composer's usual rule gives way.
                    //
                    // Gated on there being *rows*, not on the menu being drawn:
                    // a picker showing placeholders has nothing to highlight, so
                    // `% rowCount` is a division by zero and Enter would be
                    // swallowed by a pick that can only land on nothing.
                    //
                    // `mention.kind` (⇧Tab) flips the `#` menu between issues and
                    // pull requests, with or without rows: an empty list is where
                    // it is wanted. Stopped, since ⇧Tab is also `model.next` on
                    // the document.
                    const flip = menuOpen && issue ? chordFor("mention.kind") : null;
                    const pressed = flip && chordFromKey(e);
                    if (flip && pressed && sameChord(flip, pressed)) {
                      e.preventDefault();
                      e.stopPropagation();
                      setMentionKind(listingPrs ? "issues" : "prs");
                      return;
                    }
                    if (menuOpen && rowCount > 0 && !e.nativeEvent.isComposing) {
                      if (e.key === "ArrowDown") {
                        e.preventDefault();
                        setActiveIndex((active + 1) % rowCount);
                        return;
                      }
                      if (e.key === "ArrowUp") {
                        e.preventDefault();
                        setActiveIndex((active - 1 + rowCount) % rowCount);
                        return;
                      }
                      if ((e.key === "Enter" && plainEnter) || e.key === "Tab") {
                        e.preventDefault();
                        pickRow(active);
                        return;
                      }
                      // ⌘⏎ picks and keeps the `#` list open. Stopped here, or
                      // `queue.send`'s document binding on the same chord would
                      // fire as well.
                      if (issue && e.key === "Enter" && (e.metaKey || e.ctrlKey) && !e.altKey) {
                        e.preventDefault();
                        e.stopPropagation();
                        pickRow(active, true);
                        return;
                      }
                    }

                    // Tab or → takes the ghost in as the draft. Bare keys only:
                    // ⇧Tab is `model.next`.
                    const bare = !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey;
                    if (ghost && bare && (e.key === "Tab" || e.key === "ArrowRight") && !e.nativeEvent.isComposing) {
                      e.preventDefault();
                      setMessage(ghost);
                      setCaret(ghost.length);
                      noteTyping(sessionId);
                      return;
                    }

                    // Esc is not read here — it is the document listener's, so it
                    // works with the composer unfocused too.

                    // Shift+Enter is the only way to get a newline; plain Enter sends.
                    if (e.key === "Enter" && plainEnter && !e.nativeEvent.isComposing) {
                      if (!e.shiftKey) {
                        e.preventDefault();
                        if (bareIssueTag(issue, menuOpen, rowCount)) return;
                        submit();
                        return;
                      }

                      // Always handled, never left to the browser, and put in
                      // as a *string* rather than as an edit. A contenteditable's
                      // own Enter inserts a block or a break of its choosing, and
                      // `execCommand` is no better: `insertLineBreak` under
                      // `pre-wrap` adds a second newline so the opened line has
                      // something to draw, which is a character nobody typed and
                      // leaves the caret a line above the text. One character, at
                      // one index, and `RichInput` draws what that says.
                      e.preventDefault();

                      // A newline inside a list carries the marker with it. Only
                      // with the selection collapsed: over a range the newline
                      // replaces the selection, which this cannot.
                      const next = window.getSelection()?.isCollapsed
                        ? continueList(message, caret)
                        : null;

                      if (next) {
                        setMessage(next.text);
                        setCaret(next.caret);
                        return;
                      }

                      // **Both ends, since a newline typed over a selection
                      // replaces it.** `caret` is the selection's start alone, so
                      // slicing on it would leave the selected text sitting after
                      // the break the reader meant to put in its place — and
                      // send it. The editor is the only thing that can answer
                      // where the selection ends.
                      const box = editorRef.current;
                      const at = (box && selectionRange(box)) ?? { start: caret, end: caret };

                      setMessage(`${message.slice(0, at.start)}\n${message.slice(at.end)}`);
                      setCaret(at.start + 1);
                    }
                  }}
                  // The ghost draws over the box below rather than as its own
                  // placeholder, which as a pseudo-element can hold no keycap.
                  className={cn("py-1 text-prompt", isNewTask ? "px-0" : "px-1", ghost && "before:content-none")}
                />
                {ghost && (
                  <div
                    aria-hidden
                    className={cn(
                      "pointer-events-none absolute inset-x-0 top-0 flex items-center gap-2 py-1 text-prompt",
                      isNewTask ? "px-0" : "px-1",
                    )}
                  >
                    <span className="truncate text-muted-foreground">{ghost}</span>
                    <Kbd>Tab</Kbd>
                  </div>
                )}
              </div>

              {controls}
            </div>
          </div>
        </div>

        {isNewTask ? (
          // Gone while a picker is open, and the list sitting over this row is
          // the smaller half of why: Enter completes the highlighted row there
          // rather than sending, and the picker draws its own ↵ hint saying so.
          // Two Enter legends at once, one of them untrue.
          //
          // The menu, not its rows — including while it is still placeholders.
          // Enter does send there, so the legend would be *true*; it is dropped
          // anyway, because a send hint under an open picker reads as belonging
          // to the list and there is nothing in the list to send. Omitting a
          // hint costs less than drawing one that looks like it means the row
          // above it.
          !menuOpen && (
            <div className="flex items-center justify-between gap-3 pt-2">
              <div className={cn("flex items-center gap-1 text-ui text-muted-foreground/60", machineLine && !held ? "min-w-0" : "shrink-0")}>
                {held ?? machineLine ?? (
                  <>
                    Press <CornerDownLeft className="size-3" strokeWidth={2} /> to send
                    {draftHint && <span className="flex items-center gap-1">· {draftHint}</span>}
                  </>
                )}
              </div>
              {agentUpdate}
            </div>
          )
        ) : (
          <div className="pt-1.5">{toolbar}</div>
        )}
      </form>
    </div>
  );
}
