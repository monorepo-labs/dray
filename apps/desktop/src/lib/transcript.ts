import { rowId } from "@/lib/provisional";
import { questionCount, subagentBrief, toolSummary } from "@/lib/tools";
import type { AgentEvent, FileEdit, ImageRef, ToolResult, Usage } from "@/types/events";

export type SubagentRun = {
  /// The spawning tool call's id — what the envelope correlates on, and the key
  /// the panel selects by.
  id: string;
  /// The harness's own handle on the run, which is what `stop_task` names.
  ///
  /// Not the same id as `id` above, and the difference is silent if confused:
  /// the CLI answers success for a task it does not hold, so stopping by the
  /// spawning call's id looks like a stop that did nothing. Null until a
  /// lifecycle event carries it, which is also the honest reading — a run with
  /// no `agentId` yet is one the harness has not registered as stoppable.
  taskId: string | null;
  label: string | null;
  description: string | null;
  /// Latest `subagent_progress.description`, rewritten per event by the harness.
  status: string | null;
  lastTool: string | null;
  done: boolean;
  /// The spawning call answered while the run was still open, so the harness
  /// put the work in the background. Not "in flight": a dev server started
  /// this way never ends, and a row shimmering for it reads as a call stuck.
  background: boolean;
  usage: Usage | null;
  /// The subagent's own work, excluding its lifecycle events.
  events: AgentEvent[];
  /// Whether the chat draws this run's spawning tool row instead of a link into
  /// the panel.
  ///
  /// fx reports nothing at all about a child — no events, no progress — so the
  /// spawning call *is* the whole run, and a row that only navigates would send
  /// the reader to a panel holding what they were already looking at. Every
  /// other harness streams the child's work, where the link is the point.
  /// fx 0.0.17 names its child, which `fx session` reads back, so only an
  /// older fx's run stays inline.
  ///
  /// Keyed on the harness rather than on "has this run filed any events yet",
  /// which is true of every run for its first frame and would flip the row out
  /// from under a Claude subagent the moment it started working.
  inline: boolean;
  /// The run's tab has nothing to show until the run ends: fx saves a child's
  /// conversation only when its turn does, so its rows open once it is done.
  opensWhenDone: boolean;
  /// The main-thread `tool_call_started` that spawned this run. It is the only
  /// place a `local_bash` task's command and output live — such a task reports
  /// no events of its own, so a run built from the envelope alone is empty —
  /// and for an agent run it carries the prompt and the final report.
  spawn: AgentEvent | null;
  /// When the run last filed anything, its completion included: the time a
  /// finished row shows.
  lastAt?: string;
};

/// A run of consecutive same-tool calls, collapsed behind one row. Built from
/// the turn's work so the renderer walks a single list rather than re-deriving
/// the runs while it draws.
export type ToolGroup = {
  kind: "tool_group";
  /// The tool every call in the run shares — the grouping key.
  name: string;
  /// The spawning events, in `seq` order. Never fewer than `GROUP_MIN`.
  calls: AgentEvent[];
  /// Distinct targets across the run, which is what the label counts — three
  /// edits to one file is "Edited 1 file", not 3. Falls back to the call count
  /// for a tool whose calls carry no identifying field.
  targets: number;
  /// The single target's summary when the whole run hit one, else null. Lets the
  /// row name it — "Edited src/lib/tools.ts" — instead of counting to one.
  target: string | null;
  key: string;
};

/// Either a lone event or a collapsed run of same-tool calls.
export type WorkItem = AgentEvent | ToolGroup;

/// The `permission_requested` payload, narrowed out of the union once here so
/// the renderer doesn't re-check a type the builder already established.
type PermissionRequestPayload = Extract<
  AgentEvent["payload"],
  { type: "permission_requested" }
>;

type QuestionsAskedPayload = Extract<
  AgentEvent["payload"],
  { type: "questions_asked" }
>;

export type SecretRequestedPayload = Extract<
  AgentEvent["payload"],
  { type: "secret_requested" }
>;

export type VaultUnlockPayload = Extract<
  AgentEvent["payload"],
  { type: "vault_unlock_requested" }
>;

/// Something the agent is blocked on until the user answers. The first two
/// arrive on the same channel, share a `requestId` space, and are retired by
/// the same `permission_decided`, so splitting them would mean two pending
/// sets that have to stay ordered against each other. A secret card, and the
/// Unlock vault card a locked vault puts up instead, is logged and retired by
/// its own `secret_answered`, so it outlives its turn.
export type PendingAsk = PermissionRequestPayload | QuestionsAskedPayload | SecretRequestedPayload | VaultUnlockPayload;

/// The secret asks one card draws, led by `ask`: its whole group where it is
/// the group's first, none where another ask leads, and itself where it was
/// asked alone. Each stays its own pending ask, so a field answered elsewhere
/// leaves the card and the rest stay up.
export function secretCard(asks: PendingAsk[], ask: SecretRequestedPayload): SecretRequestedPayload[] {
  if (!ask.group) return [ask];
  const group = asks.filter(
    (a): a is SecretRequestedPayload => a.type === "secret_requested" && a.group === ask.group,
  );
  return group[0] === ask ? group : [];
}

export function isToolGroup(item: WorkItem): item is ToolGroup {
  return "kind" in item && item.kind === "tool_group";
}

/// A prompt typed into the running turn, which is the only kind of user message
/// that lives in a turn's `work` rather than opening one of its own.
///
/// It is the reader's own words, so it is the one work item a collapsed turn
/// keeps on screen — hiding it behind "12 steps" files what someone just typed
/// under the agent's activity. That exemption is also why it is subtracted from
/// `rows`: that count is what the toggle promises to reveal, and a row already
/// visible is not part of the promise.
export function isQueuedPrompt(item: WorkItem): boolean {
  return !isToolGroup(item) && item.payload.type === "user_message";
}

/// A stretch of a turn's work between queued prompts: the items to hide behind
/// one summary line, and the prompt that ends the stretch (`null` on the last).
export type TurnSegment = {
  items: WorkItem[];
  /// A call in this stretch is still awaiting its result, so it draws unfolded
  /// until that lands.
  running: boolean;
  prompt: AgentEvent | null;
  toolCalls: number;
  messages: number;
  /// Rendered rows in `items` — zero means the segment draws no summary line,
  /// which happens between two back-to-back queued prompts.
  rows: number;
};

/// Cuts a turn's work at each queued prompt, for the collapsed view.
///
/// Hiding the work flattens its order: with every row between them gone, the
/// prompts all bunch together above the final answer, which misplaces the one
/// thing in the turn the reader wrote — *when* they said it is part of what
/// they said. Each stretch gets its own summary line instead, so a prompt sits
/// after the work it interrupted, collapsed or not.
///
/// The last segment's counts absorb the same discount `groupTurns` applies to
/// the turn: `finalText` re-renders the turn's last message, and that message is
/// always in the last segment — a queued prompt after it would have unset the
/// discount by being the last rendered row itself.
///
/// Given `resultByCallId`, a stretch a prompt closed stays unfolded while a
/// call in it is still running. A build or a test run folded away
/// the moment the reader types leaves the transcript standing still with
/// nothing on screen saying why. The last stretch keeps everything: it is the
/// one being worked on and draws its rows anyway.
export function segmentWork(turn: Turn, resultByCallId?: Map<string, ToolResult>): TurnSegment[] {
  const segments: TurnSegment[] = [];
  let items: WorkItem[] = [];
  const pending = (item: WorkItem) =>
    !!resultByCallId &&
    (isToolGroup(item) ? item.calls : [item]).some(
      (e) => e.payload.type === "tool_call_started" && !resultByCallId.has(e.payload.callId),
    );

  const push = (prompt: AgentEvent | null) => {
    const running = prompt !== null && items.some(pending);
    let toolCalls = 0;
    let messages = 0;
    let rows = 0;
    for (const item of items) {
      if (isToolGroup(item)) {
        toolCalls += item.calls.length;
        rows += 1;
        continue;
      }
      if (item.payload.type === "tool_call_started") toolCalls += 1;
      if (item.payload.type === "assistant_text") messages += 1;
      if (rendersRow(item)) rows += 1;
    }
    segments.push({ items, running, prompt, toolCalls, messages, rows });
    items = [];
  };

  for (const item of turn.work) {
    if (isQueuedPrompt(item)) {
      push(item as AgentEvent);
      continue;
    }
    items.push(item);
  }
  push(null);

  const raw = segments.reduce((n, s) => n + s.messages, 0);
  const discount = raw - turn.messages;
  const last = segments[segments.length - 1];
  last.messages -= discount;
  last.rows -= discount;

  return segments;
}

/// Every recording named in a text, absolute paths only — the asset protocol
/// reads nothing else. Unanchored where Markdown's own test is anchored, since
/// this searches prose and tool output rather than judging one path. Any home,
/// since `DRAY_HOME` moves it. The group is the path, and what it must follow
/// is what keeps `~/.dray/…` from reading as `/.dray/…`; `@` is there since a
/// reply's `@/…` mention plays too, and must count as already shown.
const RECORDING_IN_TEXT =
  /(?:^|[\s"'`(<>\[=:@])(\/[^\s"'`()<>]*\/browser(?:-dev)?\/recordings\/[^/\s"'`()<>]+\/[^/\s"'`()<>]+\.mp4)/gm;

/// A command that prints a recording's path, run as a command: opening it,
/// after a shell separator, or quoted after `-c` the way Codex wraps every
/// command. `rg 'dray browser record stop'` only quotes it, and prints a
/// fixture's fake path beside it.
const RECORD_STOP = /(?:^|[;&|(\n]|\s-\w*c\s+['"])\s*dray\s+(?:browser\s+record\s+stop|video\s+add)\b/;

/// The call's id where it is a `dray browser record stop` or `dray video add`,
/// which print the MP4's path. No other tool's output is read for one, or a file that merely
/// mentions a path — a test fixture read back — draws a player for a video
/// that was never made. Every string in the input is tried, since each harness
/// shapes a shell command its own way.
function recordStopId({ payload }: AgentEvent): string | null {
  if (payload.type !== "tool_call_started") return null;
  const values = Object.values((payload.input ?? {}) as Record<string, unknown>).flat();
  return values.some((v) => typeof v === "string" && RECORD_STOP.test(v)) ? payload.callId : null;
}

/// A picture or a recording, in the order the work produced them.
export type Media = { image: ImageRef } | { video: string };

/// The pictures and recordings a collapsed stretch of work would hide.
///
/// A screenshot the agent took is the one thing in its work the reader most
/// wants to see and the least able to guess from "6 tool calls", so a closed
/// segment draws these under its summary line the way a prompt draws its
/// attachments. Pictures are read off the results sitting in `items` between
/// the calls — a group's results are there too, held after it. A recording is
/// read off its call's result through `resultByCallId`, since a prompt sent
/// mid-call can leave that result in a later segment. `finalText` is skipped:
/// the collapsed view already draws that message, video and all.
export function segmentMedia(
  items: WorkItem[],
  finalText: string | null,
  resultByCallId: Map<string, ToolResult>,
): Media[] {
  const media: Media[] = [];
  // Seeded with the final message's own, which it plays itself — wherever else
  // in the stretch the same path turns up.
  const seen = new Set(finalText ? [...finalText.matchAll(RECORDING_IN_TEXT)].map(([, path]) => path) : []);
  const scan = (text: string) => {
    for (const [, path] of text.matchAll(RECORDING_IN_TEXT)) {
      if (seen.has(path)) continue;
      seen.add(path);
      media.push({ video: path });
    }
  };
  for (const event of items.flatMap((item) => (isToolGroup(item) ? item.calls : [item]))) {
    const { payload } = event;
    const stop = recordStopId(event);
    if (stop) scan(resultByCallId.get(stop)?.text ?? "");
    else if (payload.type === "tool_call_completed") {
      media.push(...payload.result.images.map((image) => ({ image })));
    } else if (payload.type === "assistant_text") {
      scan(payload.text);
    }
  }
  return media;
}

/// `byYou` is the reader's own attachment, against anything the agent produced.
/// `at` is the event's timestamp, empty where the harness sent none. `name` is
/// the file a tool read the picture from: the copy kept is named by an id.
export type SessionMedia = Media & { byYou: boolean; at?: string; name?: string };

/// Every picture and recording in a session, newest first, for the More tab's
/// attachment grid: what the reader attached and what the agent produced.
/// Main thread only — a subagent's screenshots are its own working material.
export function sessionMedia(events: AgentEvent[]): SessionMedia[] {
  const media: SessionMedia[] = [];
  const seen = new Set<string>();
  const add = (key: string, m: SessionMedia) => {
    if (seen.has(key)) return;
    seen.add(key);
    media.push(m);
  };
  const scan = (text: string, at: string) => {
    for (const [, path] of text.matchAll(RECORDING_IN_TEXT)) add(path, { video: path, byYou: false, at });
  };
  const images = (list: ImageRef[], byYou: boolean, at: string, name?: string) => {
    for (const image of list) {
      const key = image.path ?? image.url;
      if (key) add(key, { image, byYou, at, name });
    }
  };
  const stops = new Set(events.map(recordStopId));
  const readFrom = new Map<string, string>();
  for (const { subagent, payload, ts } of events) {
    if (subagent) continue;
    // A relayed `dray send` arrives as a user message too, but another
    // session sent it, so it counts as the agent's.
    if (payload.type === "user_message") images(payload.images, payload.from === null, ts);
    else if (payload.type === "tool_call_started") {
      const input = payload.input as Record<string, unknown> | null;
      const path = input?.file_path ?? input?.path;
      if (typeof path === "string") readFrom.set(payload.callId, path.split("/").pop() ?? path);
    } else if (payload.type === "tool_call_completed") {
      const from = readFrom.get(payload.callId);
      images(payload.result.images, false, ts, payload.result.images.length === 1 ? from : undefined);
      if (stops.has(payload.callId)) scan(payload.result.text, ts);
    } else if (payload.type === "assistant_text") scan(payload.text, ts);
  }
  return media.reverse();
}

/// The media a bot's chat draws nowhere, so the More tab is still their home:
/// tool-result screenshots and task reports' pictures, which the chat hides,
/// and a recording no reply names. The reader's own pictures and the videos
/// a reply names play in the chat.
export function hiddenInBotChat(events: AgentEvent[], media: SessionMedia[]): SessionMedia[] {
  const said = events
    .flatMap(({ subagent, payload }) => (!subagent && payload.type === "assistant_text" ? [payload.text] : []))
    .join("\n");
  return media.filter((m) => ("video" in m ? !said.includes(m.video) : !m.byYou));
}

export type Turn = {
  /// The user's prompt opening this turn, absent only for a transcript that
  /// starts mid-conversation.
  prompt: AgentEvent | null;
  /// Everything the agent did between the prompt and completion — tool calls,
  /// subagent spawns, reasoning, and its intermediate messages. Runs of
  /// consecutive same-tool calls arrive pre-collapsed into a `ToolGroup`.
  work: WorkItem[];
  /// Merge cards posted this turn. Kept out of `work` so no fold or live
  /// window hides one: `MergeCard` decides when it shrinks.
  cards: AgentEvent[];
  /// The closing `turn_completed`, absent while the turn is still running.
  completed: AgentEvent | null;
  /// `turn_completed.finalText`, which is a verbatim copy of the turn's last
  /// `assistant_text` — so showing both would print the answer twice. A turn
  /// that closed without one (an interrupt) falls back to its last
  /// `assistant_text` directly, so a collapsed turn always ends on what the
  /// agent last said; still `null` when the turn produced no text at all.
  finalText: string | null;
  toolCalls: number;
  messages: number;
  /// How many rows collapsing this turn would actually hide — groups count as
  /// one, events the transcript renders nothing for count as none, and the
  /// message duplicated into `finalText` counts as none because the collapsed
  /// view shows it anyway. What the toggle is worth is a function of this, not
  /// of `work.length`.
  rows: number;
  key: string;
};

/// Payload types that put something on screen — the complement of the
/// `return null` arms in [EventRow](../components/chat/EventRow.tsx). Keep the
/// two in step: this set decides what a collapse would reveal, what can break a
/// tool run, and whether `finalText` duplicates the last visible row, so a
/// missing entry miscounts turns and splits groups on an invisible event.
const RENDERS = new Set([
  // Only ever reached by a *queued* prompt. An ordinary one is a turn's header
  // rather than its work, so it never enters `work` for this to be asked about.
  "user_message",
  "assistant_text",
  "reasoning",
  "tool_call_started",
  "error",
  "context_compacted",
  "rate_limited",
  "permission_denied",
  "notice",
  "secret_answered",
]);

/// A card a newer one replaced closes silently: the newer card is the row.
export function drawsSecretAnswer(outcome: string): boolean {
  return outcome === "saved" || outcome === "declined" || outcome === "used" || outcome === "signed_in";
}

/// Whether an item draws a row. A group always does — it is built from tool
/// calls, which always draw.
///
/// Not a gate for the working indicator: that once read this as "nothing has
/// happened in this turn yet", which only ever described a turn's *first* wait.
/// It reads `model_request_started` instead now.
export function rendersRow(item: WorkItem): boolean {
  if (isToolGroup(item)) return true;
  const { payload } = item;
  // Reasoning is in `RENDERS` by type, but `Reasoning` draws nothing for an
  // encrypted or empty block — which Claude Code and Codex both send — so by
  // content it is no row: it must not split a tool run or take a live slot.
  if (payload.type === "reasoning") return !payload.encrypted && payload.text.trim() !== "";
  if (payload.type === "secret_answered") return drawsSecretAnswer(payload.outcome);
  if (payload.type === "secret_requested") return !!payload.bot;
  if (payload.type === "context_compacted") return !payload.aborted;
  // With a call, the call's own row draws the diff.
  if (payload.type === "file_edits") return !payload.callId;
  return RENDERS.has(payload.type);
}

/// `seq` is the ordering key — most Claude Code events carry no usable `ts`.
function bySeq(a: AgentEvent, b: AgentEvent) {
  return a.seq - b.seq;
}

/// The `turn_completed` payload, narrowed once so both readers of the failure
/// rule take the same shape.
type TurnCompletedPayload = Extract<
  AgentEvent["payload"],
  { type: "turn_completed" }
>;

/// Whether a closed turn draws the red failure row.
///
/// Stated here rather than inline in [EventRow](../components/chat/EventRow.tsx)
/// because the builder asks the same question: it drops the trailing text block
/// that row repeats, and dropping it for a turn that draws no row would take the
/// agent's own words off screen with nothing standing in for them. A user abort
/// is exactly that case — it closes as an error on the wire and deliberately
/// draws nothing.
export function drawsFailure(payload: TurnCompletedPayload): boolean {
  return payload.status === "error" && !payload.stopReason?.startsWith("aborted");
}

/// Whether a turn puts anything of its own in the chat. One can draw nothing, a
/// silent reply to a report say, and must not leave a gap where it stands.
export function drawsTurn(turn: Turn): boolean {
  const prompt = turn.prompt?.payload;
  if (prompt?.type === "user_message" && !prompt.kickoff) return true;
  if (turn.completed?.payload.type === "turn_completed" && drawsFailure(turn.completed.payload)) return true;
  return turn.cards.length > 0 || turn.work.some(rendersRow);
}

/// The sentence a failed turn is about to draw in red, or null where the row
/// falls back to its own words instead. Only the harness's own sentence can be
/// echoed by a text block, so an empty `finalText` answers null: the row still
/// says "Turn failed", and nothing in the turn is suppressed for it.
function failureSentence(completed: AgentEvent | null): string | null {
  if (completed === null || completed.payload.type !== "turn_completed") return null;
  if (!drawsFailure(completed.payload)) return null;
  return completed.payload.finalText?.trim() || null;
}

/// The trailing text block a failed turn's red row would repeat, or null.
///
/// The harness sends its failure sentence twice — once as an ordinary assistant
/// message and again on `turn_completed.finalText` — so an expired login drew
/// the same line in white and then in red. The red row wins: it is the one that
/// says which kind of statement this is.
///
/// Two conditions, both narrow on purpose. The block must be the turn's *last
/// rendered* row, so a genuine message that happens to end the same way as a
/// later failure keeps its place; and its text must equal the sentence whole,
/// never contain it, so an agent explaining an error it recovered from is not
/// swallowed by the turn that later fails with that same wording.
function echoedFailure(turn: OpenTurn): AgentEvent | null {
  const sentence = failureSentence(turn.completed);
  if (sentence === null || !turn.lastWasAssistantText) return null;
  for (let i = turn.work.length - 1; i >= 0; i--) {
    const event = turn.work[i];
    if (event.payload.type !== "assistant_text") continue;
    return event.payload.text.trim() === sentence ? event : null;
  }
  return null;
}

/// How many consecutive same-tool calls collapse into one group row.
///
/// Any repeat groups. Consistency is the point: the tool name never appears
/// twice in a row, so a run reads the same whether it is two calls or thirty.
///
/// Constrained by `COLLAPSE_MIN` in [TurnBlock](../components/chat/TurnBlock.tsx):
/// keep this at or below it. A run too short to group still costs a row each,
/// so raising this above the collapse threshold puts ungrouped repeats inside a
/// collapsed turn — expand it and you find two rows of the same tool under a
/// summary, which is the double summary the row count exists to prevent. That
/// is exactly what a 3/3 pairing did before: a run of 2 grouped nowhere and
/// collapsed anyway.
export const GROUP_MIN = 2;

/// Bookkeeping the summary count needs while a turn is open, dropped from the
/// `Turn` handed to the UI.
type OpenTurn = Omit<Turn, "work" | "rows"> & {
  /// Ungrouped while the turn is open; `groupTools` runs once on close.
  work: AgentEvent[];
  lastWasAssistantText: boolean;
};

/// The grouping key: same tool name, and only for calls that render as a
/// `ToolCall` row. A subagent spawn draws a `SubagentRow` instead, so folding
/// several into a "Task 4 calls" row would hide the panel links they exist for.
///
/// A call that came back with pictures is left out for the same reason. "Read 3
/// files" is an honest summary of three files and no summary at all of three
/// screenshots — the row draws them without being opened precisely because they
/// are the whole of what the call returned, and grouping puts them back behind a
/// click.
function groupKey(
  event: AgentEvent,
  subagentIds: Set<string>,
  withImages: Set<string>,
): string | null {
  const { payload } = event;
  if (payload.type !== "tool_call_started") return null;
  if (payload.toolType === "subagent_spawn") return null;
  if (subagentIds.has(payload.callId)) return null;
  if (withImages.has(payload.callId)) return null;
  return payload.name;
}

/// Distinct summaries across a run — the same string a row shows, so the label
/// counts exactly what the reader will see listed. A call with no summary counts
/// as its own target: it is something that happened, just unnamed.
///
/// Returns the count and, when the run hit exactly one *named* target, that name.
/// Unnamed calls never yield a name — there is nothing to print — so a pair of
/// them stays a count.
function countTargets(run: AgentEvent[]): { count: number; only: string | null } {
  const seen = new Set<string>();
  let unnamed = 0;
  for (const event of run) {
    if (event.payload.type !== "tool_call_started") continue;
    const { title, name, toolType, input } = event.payload;
    // One call can ask several questions, and the row counts questions.
    const asked = questionCount(name, input);
    if (asked !== null) {
      unnamed += asked;
      continue;
    }
    const summary = title ?? toolSummary(name, toolType, input);
    if (summary === null) unnamed += 1;
    else seen.add(summary);
  }
  const count = seen.size + unnamed;
  return { count, only: count === 1 && seen.size === 1 ? [...seen][0] : null };
}

/// Collapses runs of `GROUP_MIN`+ consecutive calls to the same tool into one
/// item. Only *consecutive* runs group: anything the transcript actually draws
/// between them — a message, a reasoning block — is the agent changing subject,
/// and swallowing that into a single row would reorder the transcript.
///
/// `calls` holds only the spawning events. The transparent events that fell
/// between them are re-emitted after the group — they draw nothing, so their
/// exact position among the calls carries no meaning, and keeping `calls` pure
/// means the row can count it directly.
function groupTools(work: AgentEvent[], subagentIds: Set<string>): WorkItem[] {
  // Read off the results in the same array: a call's images arrive on the event
  // that answers it, and those sit here unrendered between the calls.
  const withImages = new Set(
    work.flatMap((event) =>
      event.payload.type === "tool_call_completed" && event.payload.result.images.length > 0
        ? [event.payload.callId]
        : [],
    ),
  );

  const items: WorkItem[] = [];
  let run: AgentEvent[] = [];
  let runKey: string | null = null;
  // Transparent events seen since the last call. Held rather than emitted so a
  // run that continues past them isn't broken in two.
  let held: AgentEvent[] = [];
  // The held events from *inside* a run, which must outlive `held` being reset
  // as the run continues.
  let passthrough: AgentEvent[] = [];

  const flush = () => {
    if (runKey !== null && run.length >= GROUP_MIN) {
      const { count, only } = countTargets(run);
      items.push({
        kind: "tool_group",
        name: runKey,
        calls: run,
        targets: count,
        target: only,
        key: `group-${run[0].id}`,
      });
    } else {
      items.push(...run);
    }
    items.push(...passthrough, ...held);
    run = [];
    held = [];
    passthrough = [];
    runKey = null;
  };

  for (const event of work) {
    // Anything that draws nothing cannot break a run — derived from `RENDERS`
    // rather than kept as a second list, which drifted. It matters constantly: a
    // `tool_call_completed` lands between every pair of calls (consumed via
    // `resultByCallId`, never rendered), so treating those as breakers would
    // mean no run ever exceeds length 1.
    if (runKey !== null && !rendersRow(event)) {
      held.push(event);
      continue;
    }

    const key = groupKey(event, subagentIds, withImages);
    if (key !== null && key === runKey) {
      run.push(event);
      passthrough.push(...held);
      held = [];
      continue;
    }

    flush();
    if (key !== null) {
      run = [event];
      runKey = key;
    } else {
      items.push(event);
    }
  }
  flush();

  return items;
}

/// Cuts the main thread into turns: each runs from a user prompt to the
/// `turn_completed` that closes it. A turn's intermediate work collapses behind
/// one summary line, leaving the prompt and the final answer as the default view.
function groupTurns(events: AgentEvent[], subagentIds: Set<string>): Turn[] {
  const turns: Turn[] = [];
  let current: OpenTurn | null = null;
  const startedAt = new Map<string, { turn: OpenTurn; index: number }>();

  // A turn is only pushed once, here, so the tool grouping runs exactly once
  // per turn rather than on every render.
  const close = (turn: OpenTurn) => {
    const { lastWasAssistantText, ...rest } = turn;
    // The one text block the red failure row is about to repeat, dropped here
    // rather than skipped while drawing: the transcript has three surfaces that
    // could put it on screen — the expanded walk, the collapsed view's standing
    // `finalText`, and the summary counts — and taking it out of the turn
    // settles all three at once.
    const echoed = echoedFailure(turn);
    const body = echoed ? turn.work.filter((event) => event !== echoed) : turn.work;
    const work = groupTools(body, subagentIds);
    // An interrupted or otherwise cut-short turn closes with no `finalText` —
    // the CLI only writes one for a turn that ended on its own terms. Fall back
    // to the turn's last message so the collapsed view still ends on what the
    // agent last said, instead of filing every row including that message
    // behind the summary. Only for a *closed* turn: a running one shows its
    // work anyway, and a turn a dead child never closed does too.
    //
    // An echoed failure takes neither route: the red row is what this turn ends
    // on, so `finalText` is cleared rather than reaching back to an earlier
    // message that was never the turn's last word.
    //
    // A failure's own sentence is no message of the agent's: the row draws it,
    // and standing in for the last message it would fold that one away.
    let finalText = echoed || failureSentence(turn.completed) !== null ? null : turn.finalText;
    if (!echoed && finalText === null && turn.completed !== null) {
      for (let i = turn.work.length - 1; i >= 0; i--) {
        const p = turn.work[i].payload;
        if (p.type === "assistant_text") {
          finalText = p.text;
          break;
        }
      }
    }
    // `finalText` is a verbatim copy of the turn's last `assistant_text`, and
    // the collapsed view renders it in that message's place — so when the last
    // rendered row really is that message, it is on screen either way:
    // collapsing hides one fewer row, and the summary has one fewer message to
    // claim. An interrupted turn has no `finalText`, and a tool call after the
    // last message means the copy is of an earlier one; neither discounts.
    const duplicated = finalText !== null && lastWasAssistantText ? 1 : 0;
    // Queued prompts stay on screen through a collapse, so they are not rows
    // the toggle has to account for. Without this a turn whose only extra row is
    // a queued prompt offers a toggle that reveals nothing.
    const alwaysShown = work.filter(isQueuedPrompt).length;
    turns.push({
      ...rest,
      finalText,
      work,
      // An echoed block is gone from `work`, so the row count already excludes
      // it and only the message tally still has to be told. `duplicated` is
      // zero there by construction — it needs a `finalText`, and an echoed turn
      // has none.
      messages: turn.messages - (echoed ? 1 : duplicated),
      rows: work.filter(rendersRow).length - duplicated - alwaysShown,
    });
  };

  const open = (prompt: AgentEvent | null, key: string): OpenTurn => ({
    prompt,
    work: [],
    cards: [],
    completed: null,
    finalText: null,
    toolCalls: 0,
    messages: 0,
    key,
    lastWasAssistantText: false,
  });

  for (const event of events) {
    // A queued prompt does not open a turn: it was typed into one already
    // running, and the CLI answers both inside it and emits a single
    // `turn_completed` for the pair. Cutting here would leave the first turn
    // permanently open and hand its remaining work to a second one. It falls
    // through to the bottom instead and renders as a row where it was typed.
    //
    // `current` still guards it — a queued prompt is only ever queued onto a
    // turn, but a log replayed from a truncation could start on one, and it
    // has to have somewhere to go.
    const inlineQueued = event.payload.type === "user_message" && event.payload.queued && current;

    if (event.payload.type === "user_message" && !inlineQueued) {
      if (current) close(current);
      current = open(event, rowId(event));
      continue;
    }
    // Draws nothing: the reader just picked the agent (#1414). Kept out of
    // `work` so it neither opens a head turn nor splits a tool run.
    if (event.payload.type === "agent_switched") continue;

    // Events before any prompt still need a home — a resumed session replays
    // the log from wherever it was truncated.
    current ??= open(null, `head-${event.id}`);

    if (event.payload.type === "turn_completed") {
      current.completed = event;
      current.finalText = event.payload.finalText;
      close(current);
      current = null;
      continue;
    }

    if (event.payload.type === "merge_card" || event.payload.type === "issue_card") {
      current.cards.push(event);
      continue;
    }
    // Where a secret went is always in view, never folded behind tool calls.
    if (
      (event.payload.type === "secret_answered" && drawsSecretAnswer(event.payload.outcome)) ||
      (event.payload.type === "secret_requested" && event.payload.bot)
    ) {
      current.cards.push(event);
      continue;
    }
    // Drawn on its card, never as a row of its own.
    if (event.payload.type === "issue_approved") continue;
    if (event.payload.type === "tool_call_started") {
      // Started again once its input is known, as a Codex web search is: one
      // call, one row, under the first's identity so an opened row stays open.
      const at = startedAt.get(event.payload.callId);
      if (at?.turn === current) {
        const { id, seq } = current.work[at.index];
        current.work[at.index] = { ...event, id, seq };
        continue;
      }
      startedAt.set(event.payload.callId, { turn: current, index: current.work.length });
      current.toolCalls += 1;
    }
    if (event.payload.type === "assistant_text") current.messages += 1;
    // Only a *rendered* row unseats the flag. A replayed log carries trailing
    // `delta`s the live path filters out of `events` — let those clear it and
    // the finalText discount applies live but not on reload, so the same turn
    // counts differently across a restart.
    if (rendersRow(event)) {
      current.lastWasAssistantText = event.payload.type === "assistant_text";
    }
    current.work.push(event);
  }

  // The open trailing turn groups too — a run of reads collapses as it arrives
  // rather than only once the turn closes. A run still below `GROUP_MIN` renders
  // as loose rows until the call that reaches it, which is the same thing the
  // reader would see anyway.
  if (current) close(current);
  return turns;
}

/// The live-task set of a session with none. One shared instance, because
/// `buildTranscript`'s memo compares the set by identity: two empty sets from
/// two readers of one session cost a second walk per event.
export const EMPTY_TASKS: ReadonlySet<string> = new Set();

/// Stands in for the result a call will now never get.
///
/// Not an error: nothing went wrong with the call, the process it belonged to
/// stopped existing. Flagging it would tint the row red and spring it open on
/// load, which is a lot of noise for "this didn't finish".
const ABANDONED: ToolResult = {
  text: "No result — the session ended before this call finished.",
  isError: false,
  structured: null,
  exitCode: null,
  durationMs: null,
  images: [],
};

/// Recent builds per log, so the several readers of one session's transcript —
/// the chat, the shell's subagent panel, a crew card — share one walk instead of
/// each paying for it on every event. Keyed on the array, which every append
/// replaces, plus its length so a caller that pushes into one in place still
/// gets a fresh build. A handful per log, since the readers ask with different
/// `live` flags.
const built = new WeakMap<
  AgentEvent[],
  { length: number; live: boolean; liveTaskIds: ReadonlySet<string>; result: Transcript }[]
>();

type Transcript = ReturnType<typeof build>;

/// The transcript a session's log draws — see [`build`]. Memoized per log, so
/// every reader of one session shares a single walk.
export function buildTranscript(
  source: AgentEvent[],
  live = false,
  liveTaskIds: ReadonlySet<string> = EMPTY_TASKS,
): Transcript {
  const cached = built.get(source) ?? [];
  const hit = cached.find(
    (c) => c.length === source.length && c.live === live && c.liveTaskIds === liveTaskIds,
  );
  if (hit) return hit.result;

  const result = build(source, live, liveTaskIds);
  built.set(source, [{ length: source.length, live, liveTaskIds, result }, ...cached].slice(0, 4));
  return result;
}

/// Splits the event log into the main thread and the subagent runs the panel
/// lists.
///
/// Correlation is `envelope.subagent.id === the spawning call's callId`, not the
/// `agentId` on the subagent payloads — that is the harness's own handle and
/// matches nothing else.
function build(
  source: AgentEvent[],
  /// Whether a child is actually running this session. A call with no result is
  /// only *pending* while something could still produce one; with the process
  /// gone it is abandoned, and rendering it as in-flight leaves a row shimmering
  /// forever. Most visible on `AskUserQuestion`, which blocks the harness until
  /// the app answers and so is the call most likely to be open at a quit — but
  /// it is true of any tool call caught mid-flight.
  live = false,
  /// Background tasks the child still holds, by task id. A call that spawned
  /// one of these is pending whatever `live` says: the turn ends on its
  /// `result`, but a background subagent reports back in a turn of its own, and
  /// marking its call abandoned in between would flicker the row to "never
  /// finished" seconds before its result lands.
  liveTaskIds: ReadonlySet<string> = EMPTY_TASKS,
): {
  /// Main-thread events only, in `seq` order. Subagent work is excluded; the
  /// spawning tool call stays so the chat can show a row linking to the panel.
  events: AgentEvent[];
  /// The same main-thread events, cut into user-prompt-to-turn-completed spans.
  turns: Turn[];
  subagents: SubagentRun[];
  subagentById: Map<string, SubagentRun>;
  resultByCallId: Map<string, ToolResult>;
  /// The edits a call made, keyed by that call.
  ///
  /// Codex reports a patch as two events — the tool call and a `file_edits`
  /// carrying the real unified diff — and drawing both put the filename on
  /// screen twice, once as "Edited <path>" and again as a separate expander
  /// with the bare wire word "update" at the end of it. They are one action, so
  /// they are one row: the call draws the header and this is what it opens
  /// onto. The join is `call_id`, which `file_edits` has always carried.
  editsByCallId: Map<string, FileEdit[]>;
  /// Consent requests and questions still waiting on the user, oldest first.
  ///
  /// Lifted out of the turns on purpose. A subagent's request would otherwise
  /// have nowhere to render — its events are filed into the panel, not the
  /// chat — and a main-thread one would sit buried in a turn that collapses
  /// once it closes. One place, below the transcript, works for both.
  pendingAsks: PendingAsk[];
} {
  // Events arrive in `seq` order, so the copy and sort are skipped where the
  // log already is — the common case — rather than paid on every build.
  const sorted = source.every((e, i) => i === 0 || source[i - 1].seq <= e.seq);
  const events = sorted ? source : [...source].sort(bySeq);

  const resultByCallId = new Map<string, ToolResult>();
  const editsByCallId = new Map<string, FileEdit[]>();
  // Calls with no result yet, and the ones a later event proved will never get
  // one. Only the second is decided during the walk — a result routinely lands
  // many events after its call, so "still open" is a running state, not a
  // verdict.
  const open = new Set<string>();
  const abandoned = new Set<string>();
  // A decision retires only the asks before it, so this is walked in order
  // rather than filtered by a set of answered ids at the end. An id is not
  // unique for a session's whole life on every harness — Codex's restarted at 0
  // in each child — and a set let an answer from before a respawn swallow the
  // new child's first question, card and all (#301).
  const asks = new Map<string, PendingAsk>();
  const callById = new Map<string, AgentEvent>();
  for (const event of events) {
    if (event.payload.type === "tool_call_started") {
      open.add(event.payload.callId);
      callById.set(event.payload.callId, event);
    }
    if (event.payload.type === "tool_call_completed") {
      open.delete(event.payload.callId);
      resultByCallId.set(event.payload.callId, event.payload.result);
    }
    // A patch reworked mid-turn sends its edits again under the same call id;
    // the newest is the one that describes the file as it now stands.
    if (event.payload.type === "file_edits" && event.payload.callId) {
      editsByCallId.set(event.payload.callId, event.payload.edits);
    }
    // A new prompt closes the book on everything before it: whatever the agent
    // was mid-way through, this turn is not going to finish it. Without this the
    // marks below would be undone by the next send — the session goes live
    // again, and a row abandoned at the last restart would start shimmering a
    // second time.
    //
    // A *queued* prompt proves the opposite. It was typed into a turn that was
    // already running, and the CLI folds it into that turn — so the calls open
    // in front of it are still live, and marking them here would stop a running
    // tool's row shimmering while it is genuinely still working.
    //
    // The main thread's calls only. A subagent's are judged with its run,
    // below: a prompt does not end a background run, and this walk cannot
    // place one against the main thread in the first place — a Claude Code
    // subagent numbers its events from 0 again, so its newest call sorts ahead
    // of every later prompt and was filed abandoned while it was still running.
    if (event.payload.type === "user_message" && !event.payload.queued) {
      for (const callId of open) {
        if (callById.get(callId)?.subagent) continue;
        abandoned.add(callId);
        open.delete(callId);
      }
    }
    if (
      event.payload.type === "permission_requested" ||
      event.payload.type === "questions_asked"
    ) {
      asks.set(event.payload.requestId, event.payload);
    }
    if (event.payload.type === "permission_decided" || event.payload.type === "secret_answered") {
      asks.delete(event.payload.requestId);
    }
    // A task's ask of its bot on another machine is that chat's card, not this one's.
    if (event.payload.type === "secret_requested" && !event.payload.bot) asks.set(event.payload.requestId, event.payload);
    if (event.payload.type === "vault_unlock_requested") asks.set(event.payload.requestId, event.payload);
  }

  const pendingAsks = [...asks.values()];

  // Whatever is still open at the end of the log is only pending while something
  // could still produce a result. With no child running, nothing can.
  if (!live) for (const callId of open) abandoned.add(callId);

  const subagentById = new Map<string, SubagentRun>();
  for (const event of events) {
    const ref = event.subagent;
    if (!ref) continue;

    let run = subagentById.get(ref.id);
    if (!run) {
      run = {
        id: ref.id,
        taskId: null,
        label: ref.label,
        description: null,
        status: null,
        lastTool: null,
        done: false,
        background: false,
        usage: null,
        inline: event.harness === "fx",
        opensWhenDone: false,
        events: [],
        spawn: null,
      };
      subagentById.set(ref.id, run);
    }

    // The envelope label is null on some events (the completion, notably), so
    // keep the first non-null rather than letting a later one erase it.
    run.label ??= ref.label;
    if (event.ts) run.lastAt = event.ts;

    switch (event.payload.type) {
      // An empty `agentId` is "this harness names no handle for the child",
      // which is not the same as a handle that has not arrived yet — but both
      // mean the same thing to the Stop button, which is that there is nothing
      // to name in the request. fx is the case: its children are reported only
      // through the call that spawned them.
      // A start after an end is the run brought back (omp messages an idle
      // subagent back to work under its old id), so it is running again.
      case "subagent_started":
        run.taskId = event.payload.agentId || null;
        run.label ??= event.payload.label;
        run.description = event.payload.description ?? run.description;
        run.done = false;
        break;
      case "subagent_progress":
        run.taskId = event.payload.agentId || null;
        run.status = event.payload.description;
        run.lastTool = event.payload.lastTool;
        break;
      case "subagent_completed":
        run.taskId = event.payload.agentId || null;
        run.done = true;
        run.usage = event.payload.usage;
        break;
      default:
        // Only real work goes in the body; the lifecycle events above drive the
        // header and the live status line instead.
        run.events.push(event);
    }
  }

  // A second pass, because the spawning call is logged before the `task_started`
  // that creates the run — the tool_use block lands in the assistant message
  // first. Before the abandoned marks below, so `background` reads real
  // results only: a foreground run's call answers when the run ends, so a
  // result beside an open run is the harness saying it backgrounded the work,
  // where the abandoned stand-in says nothing answered at all.
  for (const run of subagentById.values()) {
    run.spawn = callById.get(run.id) ?? null;
    run.background = !run.done && resultByCallId.has(run.id);
    // fx 0.0.17 names its child, and `fx session <id>/<agent>` reads the
    // child's conversation back, so the run has a tab to open after all. Its
    // call answers at once, so that answer is fx taking the work, not a
    // backgrounded run: the child ends, and the run is working until it does.
    const input = run.spawn?.payload.type === "tool_call_started" ? run.spawn.payload.input : null;
    if (run.inline && input && subagentBrief(input)?.agent) {
      run.inline = false;
      run.opensWhenDone = true;
      run.background = false;
    }
  }

  // Applied last, and only where no real result exists. A background subagent
  // can report back after the turn that spawned it, so a call marked above must
  // still lose to the result that eventually arrives — and while the child
  // still holds its task, it is not abandoned at all. After the runs are built,
  // because the task id lives on the run and not on the call.
  for (const callId of abandoned) {
    if (resultByCallId.has(callId)) continue;
    const run = subagentById.get(callId);
    if (run && liveTaskIds.has(taskHandle(run))) continue;
    resultByCallId.set(callId, ABANDONED);
  }

  // A run the child no longer holds is over whether or not it said so:
  // `subagent_completed` only arrives from a child still alive to send it.
  // After the abandoned marks, since a stand-in is an answer here too.
  for (const run of subagentById.values()) {
    if (run.done || liveTaskIds.has(taskHandle(run))) continue;
    run.done = resultByCallId.has(run.id);
  }

  // A subagent's call left open is pending for exactly as long as its run is.
  for (const callId of open) {
    if (resultByCallId.has(callId)) continue;
    const ref = callById.get(callId)?.subagent;
    if (ref && subagentById.get(ref.id)?.done) resultByCallId.set(callId, ABANDONED);
  }

  const mainThread = events.filter((event) => !event.subagent);

  return {
    events: mainThread,
    // `subagentById` is keyed by the spawning call's id, so its key set is
    // exactly the calls that render as a `SubagentRow` and must not group.
    turns: groupTurns(mainThread, new Set(subagentById.keys())),
    // Newest first. The map is keyed in spawn order, which put the run the
    // reader is waiting on at the bottom of a list that only ever grows — and
    // the panel keeps its scroll position, so a long session opened the tab on
    // whatever was running an hour ago. `subagentById` keeps insertion order for
    // everything that looks a run up by id.
    subagents: [...subagentById.values()].reverse(),
    subagentById,
    resultByCallId,
    editsByCallId,
    pendingAsks,
  };
}

/// The id a run's live background task goes by. fx names no handle for its
/// child, so its mapper lists the task under the spawning call's id, which a
/// harness's own task id never equals.
function taskHandle(run: SubagentRun): string {
  return run.taskId ?? run.id;
}

/// Whether a click can open the run's tab now: one that has a conversation and
/// can already show it.
export function canOpenTab(run: SubagentRun): boolean {
  return opensTab(run) && !(run.opensWhenDone && !run.done);
}

/// The runs the More tab lists: every subagent, and the shells still running
/// plus the one the reader has open. A finished shell is done with; a finished
/// subagent is a conversation the reader may still want to open. The open one
/// stays, or a run finishing while the reader reads it would vanish from under
/// them.
export function runningRuns(runs: SubagentRun[], openId: string | null): SubagentRun[] {
  return runs.filter((run) => !run.done || run.id === openId || !isShellRun(run));
}

/// A backgrounded shell — Claude Code's `Bash` or `Monitor`, which register
/// as `local_bash` tasks, or a grok task-list run, labelled `bash` — rather
/// than an agent with a conversation of its own.
export function isShellRun(run: SubagentRun): boolean {
  const name = run.spawn?.payload.type === "tool_call_started" ? run.spawn.payload.name : null;
  return name === "Bash" || name === "Monitor" || run.label === "local_bash" || run.label === "bash";
}

/// Whether a run has a conversation to open as a tab. A shell's whole account
/// is its spawning call, and an older fx's run names no child to read back.
export function opensTab(run: SubagentRun): boolean {
  return !run.inline && !isShellRun(run);
}

/// What a turn draws from: the turn and the maps its rows look calls up in.
type TurnView = {
  turn: Turn;
  subagentById: Map<string, SubagentRun>;
  resultByCallId: Map<string, ToolResult>;
  editsByCallId?: Map<string, FileEdit[]>;
};

/// What a row reads besides its own events, each rebuilt on every event.
export type RowMaps = Omit<TurnView, "turn">;

/// Whether a turn would draw exactly what it drew last time, as far as its data
/// goes — `TurnBlock`'s memo.
///
/// Every committed event rebuilds the transcript, so each turn arrives as a new
/// object beside new maps even when nothing in it moved — and with identity as
/// the test, one event re-rendered every turn in the session (78 of them, ~2,450
/// components, in the session this was measured on). An unchanged turn keeps
/// the same event objects, so it is compared by those, and the maps only by the
/// entries its own calls read.
export function drawsSameTurn(a: TurnView, b: TurnView): boolean {
  const t = a.turn;
  const u = b.turn;
  if (
    t === u &&
    a.resultByCallId === b.resultByCallId &&
    a.editsByCallId === b.editsByCallId &&
    a.subagentById === b.subagentById
  ) {
    return true;
  }
  if (
    t.key !== u.key ||
    t.prompt !== u.prompt ||
    t.completed !== u.completed ||
    t.finalText !== u.finalText ||
    t.work.length !== u.work.length ||
    !sameItems(t.cards, u.cards)
  ) {
    return false;
  }

  return t.work.every((item, i) => drawsSameItem(item, u.work[i], a, b));
}

/// [`drawsSameTurn`] for one row of the work: its own events, and the map
/// entries its calls read.
export function drawsSameItem(x: WorkItem, y: WorkItem, a: RowMaps, b: RowMaps): boolean {
  if (isToolGroup(x)) {
    return isToolGroup(y) && sameItems(x.calls, y.calls) && x.calls.every((call) => drawsSameCall(call, a, b));
  }
  return x === y && drawsSameCall(x, a, b);
}

function drawsSameCall({ payload }: AgentEvent, a: RowMaps, b: RowMaps): boolean {
  if (payload.type !== "tool_call_started") return true;
  const id = payload.callId;
  return (
    a.resultByCallId.get(id) === b.resultByCallId.get(id) &&
    sameItems(a.editsByCallId?.get(id), b.editsByCallId?.get(id)) &&
    sameRun(a.subagentById.get(id), b.subagentById.get(id))
  );
}

/// A run is rebuilt on every pass, so it is compared field by field; its events
/// are the log's own objects.
function sameRun(a: SubagentRun | undefined, b: SubagentRun | undefined): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  return (Object.keys(a) as (keyof SubagentRun)[]).every((k) =>
    k === "events" ? sameItems(a.events, b.events) : a[k] === b[k],
  );
}

function sameItems<T>(a: readonly T[] | undefined, b: readonly T[] | undefined): boolean {
  if (a === b) return true;
  if (!a || !b || a.length !== b.length) return false;
  return a.every((x, i) => x === b[i]);
}
