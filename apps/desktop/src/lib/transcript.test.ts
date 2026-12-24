import { describe, expect, it } from "vitest";

import { buildTranscript, canOpenTab, drawsSameItem, drawsTurn, drawsSecretAnswer, drawsSameTurn, hiddenInBotChat, isToolGroup, opensTab, rendersRow, runningRuns, secretCard, segmentMedia, segmentWork, sessionMedia, type Turn } from "@/lib/transcript";
import type { AgentEvent, AgentEventPayload, ToolResult } from "@/types/events";

/// Only the envelope fields `buildTranscript` orders and keys by are filled;
/// the rest has no bearing on the two rules under test.
function event(seq: number, payload: AgentEventPayload): AgentEvent {
  return {
    id: `e-${seq}`,
    sessionId: "s",
    harness: "claude_code",
    seq,
    ts: "2026-08-13T00:00:00Z",
    turnId: null,
    subagent: null,
    payload,
    raw: null,
  } as AgentEvent;
}

function prompt(seq: number, text: string, queued: boolean): AgentEvent {
  return event(seq, {
    type: "user_message",
    text,
    images: [],
    issues: [],
    baseline: null,
    queued,
    from: null,
    cwd: null,
  });
}

function callStarted(seq: number, callId: string, input: Record<string, string> = {}): AgentEvent {
  return event(seq, {
    type: "tool_call_started",
    callId,
    name: "Bash",
    toolType: "other",
    input,
    rawInput: null,
    title: null,
  } as AgentEventPayload);
}

function completed(seq: number, finalText: string | null = null): AgentEvent {
  return event(seq, {
    type: "turn_completed",
    status: "success",
    stopReason: null,
    finalText,
    usage: null,
    durationMs: null,
    head: null,
  } as AgentEventPayload);
}

/// Codex opens a web search with no query and starts it again once it has one.
describe("a call started twice", () => {
  const search = (seq: number, query: string) =>
    event(seq, {
      type: "tool_call_started",
      callId: "s1",
      name: "web_search",
      toolType: "web",
      input: { query },
      rawInput: null,
      title: query || null,
    } as AgentEventPayload);

  it("draws one row, on the newest input, where the first stood", () => {
    const { turns } = buildTranscript(
      [prompt(0, "look it up", false), search(1, ""), callStarted(2, "b1"), search(3, "codex rpc")],
      true,
    );

    expect(turns[0].toolCalls).toBe(2);
    expect(turns[0].work.map((item) => (isToolGroup(item) ? "group" : item.payload))).toMatchObject([
      { callId: "s1", input: { query: "codex rpc" } },
      { callId: "b1" },
    ]);
  });
});

/// A turn that ended badly. `stopReason` is what tells a real failure from the
/// reader's own Stop, which closes as an error too and draws no row for it.
function failed(
  seq: number,
  finalText: string | null,
  stopReason: string | null = null,
): AgentEvent {
  return event(seq, {
    type: "turn_completed",
    status: "error",
    stopReason,
    finalText,
    usage: null,
    durationMs: null,
    head: null,
  } as AgentEventPayload);
}

function text(seq: number, body: string): AgentEvent {
  return event(seq, {
    type: "assistant_text",
    block: null,
    text: body,
  } as AgentEventPayload);
}

/// The text `buildTranscript` files into `resultByCallId` for a call nothing can
/// finish. Matched on rather than imported because it is deliberately private.
const ABANDONED = /session ended/;

describe("a queued prompt", () => {
  /// The whole point of the flag. A queued prompt was typed into a turn that was
  /// already running, so the calls open in front of it are still live — marking
  /// them abandoned would stop a running tool's row shimmering while it works.
  it("leaves the tool calls open in front of it running", () => {
    const { resultByCallId } = buildTranscript(
      [prompt(0, "go", false), callStarted(1, "c1"), prompt(2, "and also", true)],
      true,
    );

    expect(resultByCallId.get("c1")).toBeUndefined();
  });

  /// The rule it inverts has to keep working, or a queued prompt would be the
  /// only thing holding it up.
  it("still abandons them when the prompt is an ordinary one", () => {
    const { resultByCallId } = buildTranscript(
      [prompt(0, "go", false), callStarted(1, "c1"), prompt(2, "never mind", false)],
      true,
    );

    expect(resultByCallId.get("c1")?.text).toMatch(ABANDONED);
  });

  /// The CLI folds a queued prompt into the running turn and emits one
  /// `turn_completed` for the pair. Cutting a turn here would leave the first
  /// permanently open and hand it the rest of the first turn's work.
  it("renders inside the running turn rather than opening one", () => {
    const { turns } = buildTranscript(
      [
        prompt(0, "go", false),
        callStarted(1, "c1"),
        prompt(2, "and also", true),
        completed(3),
      ],
      false,
    );

    expect(turns).toHaveLength(1);
    expect(turns[0].completed).not.toBeNull();
    // It draws a row where it was typed — the count is what the collapsed
    // summary reads, so a prompt that rendered but didn't count would misreport.
    expect(turns[0].work.some((w) => "payload" in w && w.payload.type === "user_message")).toBe(
      true,
    );
  });

  /// It stays on screen through a collapse, so it is not a row the toggle
  /// promises to reveal. Counting it would offer a toggle over rows already
  /// visible — and in the one-call case, over nothing at all.
  it("does not count toward the rows a collapse would hide", () => {
    const withQueued = buildTranscript(
      [prompt(0, "go", false), callStarted(1, "c1"), prompt(2, "and also", true), completed(3)],
      false,
    );
    const without = buildTranscript(
      [prompt(0, "go", false), callStarted(1, "c1"), completed(2)],
      false,
    );

    expect(withQueued.turns[0].rows).toBe(without.turns[0].rows);
  });

  /// It renders, so it breaks a run of same-tool calls rather than being held
  /// and re-emitted after the group — which would move it away from the point in
  /// the turn where it was actually typed.
  it("splits a run of tool calls rather than folding into the group", () => {
    const { turns } = buildTranscript(
      [
        prompt(0, "go", false),
        callStarted(1, "c1"),
        callStarted(2, "c2"),
        prompt(3, "and also", true),
        callStarted(4, "c3"),
        callStarted(5, "c4"),
        completed(6),
      ],
      false,
    );

    const kinds = turns[0].work.map((w) =>
      "kind" in w ? "group" : w.payload.type,
    );
    expect(kinds).toEqual(["group", "user_message", "group"]);
  });

  /// A log replayed from a truncation can open on one, and it has to have
  /// somewhere to go rather than being dropped.
  it("opens a turn when there is none to join", () => {
    const { turns } = buildTranscript([prompt(0, "orphan", true)], false);

    expect(turns).toHaveLength(1);
    expect(turns[0].prompt?.payload.type).toBe("user_message");
  });
});

describe("an agent switch", () => {
  // Logged between turns, and draws nothing: the reader just picked it.
  it("draws no row and opens no turn", () => {
    const { turns } = buildTranscript(
      [
        prompt(0, "go", false),
        text(1, "done"),
        completed(2, "done"),
        event(3, { type: "agent_switched", from: "claude_code", to: "codex", resumed: false }),
        prompt(4, "carry on", false),
      ],
      false,
    );
    expect(turns.map((t) => t.prompt?.seq)).toEqual([0, 4]);
    expect(turns.flatMap((t) => t.work).some((w) => "payload" in w && w.payload.type === "agent_switched")).toBe(false);
  });
});

describe("a turn that closed without finalText", () => {
  /// An interrupt closes the turn with `finalText: null`. Falling back to the
  /// last message keeps the collapsed view ending on what the agent last said,
  /// instead of filing that message behind the summary with everything else.
  it("falls back to its last message", () => {
    const { turns } = buildTranscript(
      [
        prompt(0, "go", false),
        text(1, "partial answer"),
        callStarted(2, "c1"),
        completed(3),
      ],
      false,
    );

    expect(turns[0].finalText).toBe("partial answer");
  });

  /// A turn nothing ever closed shows its work loose — the fallback is for a
  /// closed turn's collapsed view, and this one never collapses.
  it("does not fall back while the turn is unclosed", () => {
    const { turns } = buildTranscript(
      [prompt(0, "go", false), text(1, "partial answer")],
      true,
    );

    expect(turns[0].finalText).toBeNull();
  });
});

describe("a turn cut off mid-reply", () => {
  /// What Dray writes when it stops under a streaming reply: the text so far,
  /// then a failure with a sentence of its own.
  it("ends on the reply rather than on the failure's sentence", () => {
    const { turns } = buildTranscript(
      [
        prompt(0, "go", false),
        text(1, "Looking."),
        callStarted(2, "c1"),
        text(3, "Found it, now"),
        text(4, "Half a sentence"),
        failed(5, "Cut off: Dray stopped.", "server_stopped"),
      ],
      false,
    );

    expect(turns[0].finalText).toBe("Half a sentence");
  });
});

describe("a turn that draws nothing", () => {
  const draws = (events: AgentEvent[]) => buildTranscript(events, false).turns.map(drawsTurn);

  it("leaves no place in the chat", () => {
    expect(draws([completed(0), prompt(1, "go", false), completed(2)])).toEqual([false, true]);
  });

  it("keeps a turn with a row or a failure in it", () => {
    expect(draws([text(0, "Hello."), completed(1), failed(2, "Overloaded.")])).toEqual([true, true]);
  });

  it("drops one the reader stopped before it said anything", () => {
    expect(draws([failed(0, null, "aborted_streaming")])).toEqual([false]);
  });
});

describe("a run of question calls", () => {
  const ask = (seq: number, count: number) =>
    event(seq, {
      type: "tool_call_started",
      callId: `q${seq}`,
      name: "AskUserQuestion",
      toolType: "other",
      input: { questions: Array.from({ length: count }, (_, i) => ({ question: `${i}?` })) },
      rawInput: null,
      title: null,
    } as AgentEventPayload);

  it("counts the questions, not the calls", () => {
    const { turns } = buildTranscript([prompt(0, "go", false), ask(1, 3), ask(2, 2)], true);

    expect(turns[0].work).toMatchObject([{ kind: "tool_group", targets: 5, target: null }]);
  });
});

describe("a failed turn whose sentence arrived twice", () => {
  const OAUTH = "Failed to authenticate: OAuth session expired and could not be refreshed";

  function textRows(turn: Turn) {
    return turn.work.filter(
      (item) => !isToolGroup(item) && item.payload.type === "assistant_text",
    );
  }

  /// The harness sends its failure sentence as an ordinary message *and* on
  /// `finalText`, so an expired login drew the same line in white and again in
  /// red. The red row wins, so the block is dropped from the turn.
  it("drops the trailing block the red row repeats", () => {
    const { turns } = buildTranscript(
      [prompt(0, "go", false), text(1, OAUTH), failed(2, OAUTH)],
      false,
    );

    expect(textRows(turns[0])).toHaveLength(0);
    expect(turns[0].finalText).toBeNull();
    expect(turns[0].messages).toBe(0);
    expect(turns[0].rows).toBe(0);
  });

  /// Dropping the block must not drop the sentence: the closing event still
  /// carries it, which is what the red row draws from.
  it("leaves the sentence on the closing event", () => {
    const { turns } = buildTranscript(
      [prompt(0, "go", false), text(1, OAUTH), failed(2, OAUTH)],
      false,
    );

    const payload = turns[0].completed?.payload;
    expect(payload?.type === "turn_completed" && payload.finalText).toBe(OAUTH);
  });

  /// The match is on the whole block, never a substring — an agent narrating an
  /// error it went on to recover from keeps its words even when the turn later
  /// fails with that same wording inside them.
  it("keeps a message that merely contains the sentence", () => {
    const { turns } = buildTranscript(
      [prompt(0, "go", false), text(1, `I tried, but: ${OAUTH}. Retrying.`), failed(2, OAUTH)],
      false,
    );

    expect(textRows(turns[0])).toHaveLength(1);
  });

  /// Only the turn's *last* rendered row can be the echo. A message before the
  /// agent went back to work is its own statement, whatever the turn failed
  /// with afterwards.
  it("keeps a matching message that is not the trailing row", () => {
    const { turns } = buildTranscript(
      [prompt(0, "go", false), text(1, OAUTH), callStarted(2, "c1"), failed(3, OAUTH)],
      false,
    );

    expect(textRows(turns[0])).toHaveLength(1);
  });

  /// A user's own Stop closes the turn as an error and deliberately draws no
  /// red row, so there is nothing to be duplicated by — dropping the block
  /// there would take the agent's last words off screen entirely.
  it("keeps the block when the abort draws no row", () => {
    const { turns } = buildTranscript(
      [prompt(0, "go", false), text(1, OAUTH), failed(2, OAUTH, "aborted_streaming")],
      false,
    );

    expect(textRows(turns[0])).toHaveLength(1);
  });

  /// A successful turn's `finalText` is the ordinary duplicate the collapsed
  /// view already handles by standing in for the message, not by dropping it.
  it("leaves a successful turn's own duplicate alone", () => {
    const { turns } = buildTranscript(
      [prompt(0, "go", false), text(1, "all done"), completed(2, "all done")],
      false,
    );

    expect(textRows(turns[0])).toHaveLength(1);
    expect(turns[0].finalText).toBe("all done");
  });
});

describe("segmentWork", () => {
  /// The collapsed view's whole reason: work is cut at each queued prompt so
  /// the prompt stays after the stretch it interrupted rather than bunching
  /// with the other prompts once the rows between them are hidden.
  it("cuts the work at each queued prompt", () => {
    const { turns } = buildTranscript(
      [
        prompt(0, "go", false),
        callStarted(1, "c1"),
        callStarted(2, "c2"),
        prompt(3, "and also", true),
        callStarted(4, "c3"),
        completed(5),
      ],
      false,
    );

    const segments = segmentWork(turns[0]);
    expect(segments).toHaveLength(2);
    expect(segments[0].toolCalls).toBe(2);
    expect(segments[0].prompt).not.toBeNull();
    expect(segments[1].toolCalls).toBe(1);
    expect(segments[1].prompt).toBeNull();
  });

  /// `finalText` re-renders the turn's last message, and the turn-level counts
  /// discount it — the last segment has to agree, or the summary line promises
  /// a message the collapse isn't hiding.
  it("mirrors the finalText discount on the last segment", () => {
    const { turns } = buildTranscript(
      [
        prompt(0, "go", false),
        callStarted(1, "c1"),
        prompt(2, "and also", true),
        callStarted(3, "c2"),
        text(4, "done"),
        completed(5, "done"),
      ],
      false,
    );

    const segments = segmentWork(turns[0]);
    const last = segments[segments.length - 1];
    expect(last.messages).toBe(0);
    expect(segments.reduce((n, s) => n + s.messages, 0)).toBe(turns[0].messages);
  });

  /// Two prompts with nothing between them: the empty stretch draws no summary
  /// line, so `rows` has to say so.
  it("gives an empty stretch zero rows", () => {
    const { turns } = buildTranscript(
      [
        prompt(0, "go", false),
        callStarted(1, "c1"),
        prompt(2, "first", true),
        prompt(3, "second", true),
        callStarted(4, "c2"),
        completed(5),
      ],
      false,
    );

    const segments = segmentWork(turns[0]);
    expect(segments).toHaveLength(3);
    expect(segments[1].rows).toBe(0);
  });

  /// A build still running when the reader types must not fold away with the
  /// stretch it sits in, or the transcript stands still with no reason shown.
  it("keeps a closed stretch unfolded while a call in it runs", () => {
    const answered = event(5, {
      type: "tool_call_completed",
      callId: "c1",
      result: { text: "", isError: false, structured: null, exitCode: null, durationMs: null, images: [] },
    } as AgentEventPayload);
    const log = [prompt(0, "go", false), callStarted(1, "c1"), prompt(3, "and also", true), callStarted(4, "c2")];

    const running = buildTranscript(log, true);
    const [closed, last] = segmentWork(running.turns[0], running.resultByCallId);
    expect(closed.running).toBe(true);
    expect(last.running).toBe(false);

    const done = buildTranscript([...log, answered], true);
    const [settled] = segmentWork(done.turns[0], done.resultByCallId);
    expect(settled.running).toBe(false);
  });
});

describe("subagent runs", () => {
  /// The envelope's `id` is the spawning call, the payload's `agentId` is the
  /// harness's task handle, and `stop_task` names the second. Confusing them is
  /// silent — the CLI answers success for an id it does not hold — so the panel
  /// has to read it off the lifecycle events rather than off the key.
  function lifecycle(
    seq: number,
    toolUseId: string,
    payload: AgentEventPayload,
  ): AgentEvent {
    return {
      ...event(seq, payload),
      subagent: { id: toolUseId, label: "general-purpose" },
    } as AgentEvent;
  }

  function started(seq: number, toolUseId: string, taskId: string): AgentEvent {
    return lifecycle(seq, toolUseId, {
      type: "subagent_started",
      agentId: taskId,
      label: "general-purpose",
      description: `run ${taskId}`,
      prompt: null,
    } as AgentEventPayload);
  }

  it("carries the task id the stop control needs, not the spawning call's", () => {
    const { subagents } = buildTranscript(
      [callStarted(0, "toolu_1"), started(1, "toolu_1", "a34397eb")],
      true,
    );

    expect(subagents).toHaveLength(1);
    expect(subagents[0].id).toBe("toolu_1");
    expect(subagents[0].taskId).toBe("a34397eb");
  });

  /// Newest first. The list only grows, and the run worth acting on is the one
  /// that just started — at the bottom it sat below every finished run in the
  /// session.
  it("lists the newest run first", () => {
    const { subagents, subagentById } = buildTranscript(
      [
        callStarted(0, "toolu_1"),
        started(1, "toolu_1", "task-a"),
        callStarted(2, "toolu_2"),
        started(3, "toolu_2", "task-b"),
      ],
      true,
    );

    expect(subagents.map((r) => r.taskId)).toEqual(["task-b", "task-a"]);
    // Lookups by id must be unaffected — the chat opens a run from its own row.
    expect(subagentById.get("toolu_1")?.taskId).toBe("task-a");
  });

  /// A run with no lifecycle event yet has nothing to stop by, and the panel
  /// reads null as "not stoppable" rather than falling back to the call id.
  it("leaves the task id null until a lifecycle event names it", () => {
    const { subagents } = buildTranscript(
      [
        callStarted(0, "toolu_1"),
        lifecycle(1, "toolu_1", {
          type: "assistant_text",
          block: null,
          text: "working",
        } as AgentEventPayload),
      ],
      true,
    );

    expect(subagents[0].taskId).toBeNull();
  });

  /// The Background Tasks list is for what is running now. The run the reader
  /// has open stays, or a click on a finished run's chat row opens onto nothing.
  it("lists only running runs, plus the open one", () => {
    const completed = (seq: number, toolUseId: string, taskId: string) =>
      lifecycle(seq, toolUseId, {
        type: "subagent_completed",
        agentId: taskId,
        status: "completed",
        summary: null,
        usage: null,
      } as AgentEventPayload);
    const { subagents } = buildTranscript(
      [
        callStarted(0, "toolu_1"),
        started(1, "toolu_1", "task-a"),
        completed(2, "toolu_1", "task-a"),
        callStarted(3, "toolu_2"),
        started(4, "toolu_2", "task-b"),
        completed(5, "toolu_2", "task-b"),
        callStarted(6, "toolu_3"),
        started(7, "toolu_3", "task-c"),
      ],
      true,
      new Set(["task-c"]),
    );

    expect(runningRuns(subagents, null).map((r) => r.id)).toEqual(["toolu_3"]);
    expect(runningRuns(subagents, "toolu_1").map((r) => r.id)).toEqual(["toolu_3", "toolu_1"]);
  });

  /// A finished subagent stays: its conversation is still worth opening.
  it("keeps finished subagents, dropping only finished shells", () => {
    const agentCall = (seq: number, callId: string): AgentEvent => {
      const e = callStarted(seq, callId);
      return { ...e, payload: { ...e.payload, name: "Agent" } as AgentEventPayload };
    };
    const done = (seq: number, toolUseId: string, taskId: string) =>
      lifecycle(seq, toolUseId, {
        type: "subagent_completed",
        agentId: taskId,
        status: "completed",
        summary: null,
        usage: null,
      } as AgentEventPayload);
    const { subagents } = buildTranscript(
      [
        callStarted(0, "toolu_1"),
        started(1, "toolu_1", "task-a"),
        done(2, "toolu_1", "task-a"),
        agentCall(3, "toolu_2"),
        started(4, "toolu_2", "task-b"),
        done(5, "toolu_2", "task-b"),
      ],
      false,
    );

    expect(runningRuns(subagents, null).map((r) => r.id)).toEqual(["toolu_2"]);
    expect(subagents.map((r) => [r.id, opensTab(r)])).toEqual([
      ["toolu_2", true],
      ["toolu_1", false],
    ]);
  });
});

describe("a tool call that came back with pictures", () => {
  function readStarted(seq: number, callId: string, path: string): AgentEvent {
    return event(seq, {
      type: "tool_call_started",
      callId,
      name: "Read",
      toolType: "file_read",
      input: { file_path: path },
      rawInput: null,
      title: null,
    } as AgentEventPayload);
  }

  function readCompleted(seq: number, callId: string, images: number): AgentEvent {
    return event(seq, {
      type: "tool_call_completed",
      callId,
      result: {
        text: "",
        isError: false,
        structured: null,
        exitCode: null,
        durationMs: null,
        images: Array.from({ length: images }, (_, i) => ({
          path: `/archived/${i}.png`,
          url: null,
          mimeType: "image/png",
        })),
      },
    } as AgentEventPayload);
  }

  /// "Read 2 files" is an honest summary of two files and no summary at all of
  /// two screenshots — the row draws them unopened because they are the whole of
  /// what the call returned, and a group puts them back behind a click.
  it("stays its own row instead of joining the run", () => {
    const { turns } = buildTranscript(
      [
        prompt(0, "look", false),
        readStarted(1, "c1", "/tmp/shot.png"),
        readCompleted(2, "c1", 1),
        readStarted(3, "c2", "/src/a.ts"),
        readCompleted(4, "c2", 0),
        readStarted(5, "c3", "/src/b.ts"),
        readCompleted(6, "c3", 0),
        completed(7, "done"),
      ],
      false,
    );

    const work = turns[0].work;
    expect(work.filter((item) => "kind" in item && item.kind === "tool_group")).toHaveLength(1);
    expect(
      work.some(
        (item) => !("kind" in item) && item.payload.type === "tool_call_started" && item.payload.callId === "c1",
      ),
    ).toBe(true);
  });

  /// The rule it bends has to keep working, or every run of reads would come
  /// apart on a result nobody looked at.
  it("leaves an ordinary run grouped", () => {
    const { turns } = buildTranscript(
      [
        prompt(0, "look", false),
        readStarted(1, "c1", "/src/a.ts"),
        readCompleted(2, "c1", 0),
        readStarted(3, "c2", "/src/b.ts"),
        readCompleted(4, "c2", 0),
        completed(5, "done"),
      ],
      false,
    );

    expect(
      turns[0].work.filter((item) => "kind" in item && item.kind === "tool_group"),
    ).toHaveLength(1);
  });

  /// `Reasoning` draws nothing for an empty or encrypted block, so neither may
  /// break the run it lands inside.
  it("stays grouped across reasoning that draws nothing", () => {
    const reasoning = (seq: number, text: string, encrypted: boolean) =>
      event(seq, { type: "reasoning", block: null, text, encrypted });
    const { turns } = buildTranscript(
      [
        prompt(0, "look", false),
        readStarted(1, "c1", "/src/a.ts"),
        reasoning(2, "", false),
        readStarted(3, "c2", "/src/b.ts"),
        reasoning(4, "opaque", true),
        readStarted(5, "c3", "/src/c.ts"),
        completed(6, "done"),
      ],
      false,
    );

    const groups = turns[0].work.filter(isToolGroup);
    expect(groups).toHaveLength(1);
    expect(groups[0].calls).toHaveLength(3);
  });
});

describe("a call whose background task the child still holds", () => {
  const spawn = (seq: number, callId: string, taskId: string): AgentEvent => ({
    ...event(seq, {
      type: "subagent_started",
      agentId: taskId,
      label: "Explore",
      description: null,
      prompt: null,
    } as AgentEventPayload),
    subagent: { id: callId, label: "Explore" },
  });

  /// The turn ends on its `result` now, so the session reads idle while a
  /// background subagent still runs. Its call must not flicker to "never
  /// finished" in the gap before the report-back turn brings its result.
  it("stays pending after the turn ends", () => {
    const { resultByCallId } = buildTranscript(
      [prompt(0, "go", false), callStarted(1, "c1"), spawn(2, "c1", "t1"), completed(3)],
      false,
      new Set(["t1"]),
    );

    expect(resultByCallId.get("c1")).toBeUndefined();
  });

  /// A new prompt ordinarily closes the book on every open call. A task the
  /// child still holds is the exception: the prompt proves nothing about it.
  it("survives a later prompt too", () => {
    const { resultByCallId } = buildTranscript(
      [callStarted(0, "c1"), spawn(1, "c1", "t1"), completed(2), prompt(3, "next", false)],
      true,
      new Set(["t1"]),
    );

    expect(resultByCallId.get("c1")).toBeUndefined();
  });

  /// A background task's call answers at once ("running in background with
  /// ID …") and its run never completes, so the row must read it off the
  /// result rather than shimmer for the rest of the session.
  it("reads as background once the spawning call has answered", () => {
    const answered = (seq: number, callId: string): AgentEvent =>
      event(seq, {
        type: "tool_call_completed",
        callId,
        result: { text: "", isError: false, structured: null, exitCode: null, durationMs: null, images: [] },
      } as AgentEventPayload);

    const { subagentById } = buildTranscript(
      [callStarted(0, "c1"), spawn(1, "c1", "t1"), answered(2, "c1"), callStarted(3, "c2"), spawn(4, "c2", "t2")],
      true,
      new Set(["t1", "t2"]),
    );

    expect(subagentById.get("c1")?.background).toBe(true);
    expect(subagentById.get("c2")?.background).toBe(false);
  });

  /// omp keeps a finished subagent idle and the model can message it back to
  /// work under the same id, which starts the run again.
  it("runs again when a finished run starts again", () => {
    const ended = (seq: number, callId: string, taskId: string): AgentEvent => ({
      ...event(seq, { type: "subagent_completed", agentId: taskId, status: "aborted", summary: null, usage: null } as AgentEventPayload),
      subagent: { id: callId, label: "task" },
    });
    const events = [callStarted(0, "c1"), spawn(1, "c1", "t1"), ended(2, "c1", "t1")];
    expect(buildTranscript(events, true, new Set()).subagentById.get("c1")?.done).toBe(true);
    const again = [...events, spawn(3, "c1", "t1")];
    expect(buildTranscript(again, true, new Set(["t1"])).subagentById.get("c1")?.done).toBe(false);
  });

  /// A Claude Code subagent numbers its events from 0 again, so its newest
  /// call sorts ahead of every later prompt on the main thread. That prompt
  /// says nothing about it: the call is open for as long as its run is.
  describe("the subagent's own call", () => {
    const inner = (seq: number, callId: string, runId: string): AgentEvent => ({
      ...callStarted(seq, callId),
      subagent: { id: runId, label: "Explore" },
    });
    const answered = (seq: number, callId: string): AgentEvent =>
      event(seq, {
        type: "tool_call_completed",
        callId,
        result: { text: "", isError: false, structured: null, exitCode: null, durationMs: null, images: [] },
      } as AgentEventPayload);

    it("stays pending under a prompt its restarted seq sorts ahead of", () => {
      const { resultByCallId } = buildTranscript(
        [
          prompt(0, "first", false),
          completed(10),
          prompt(11, "second", false),
          callStarted(12, "c1"),
          spawn(13, "c1", "t1"),
          inner(5, "inner", "c1"),
        ],
        true,
        new Set(["t1"]),
      );

      expect(resultByCallId.get("inner")).toBeUndefined();
    });

    it("is abandoned once its run is over", () => {
      const { resultByCallId, subagentById } = buildTranscript(
        [
          prompt(0, "first", false),
          callStarted(1, "c1"),
          spawn(2, "c1", "t1"),
          inner(5, "inner", "c1"),
          answered(6, "c1"),
          completed(10),
          prompt(11, "second", false),
        ],
        true,
      );

      expect(subagentById.get("c1")?.done).toBe(true);
      expect(resultByCallId.get("inner")?.text).toMatch(ABANDONED);
    });

    it("is abandoned with everything else once nothing is running", () => {
      const { resultByCallId } = buildTranscript(
        [prompt(0, "go", false), callStarted(1, "c1"), spawn(2, "c1", "t1"), inner(5, "inner", "c1")],
        false,
      );

      expect(resultByCallId.get("inner")?.text).toMatch(ABANDONED);
    });
  });

  /// The abandoned stand-in is a result too, and must not count: nothing
  /// answered, the child died.
  it("does not read an abandoned run as background", () => {
    const { subagentById, resultByCallId } = buildTranscript(
      [callStarted(0, "c1"), spawn(1, "c1", "t1"), completed(2)],
      false,
    );

    expect(resultByCallId.get("c1")?.text).toMatch(ABANDONED);
    expect(subagentById.get("c1")?.background).toBe(false);
  });

  /// And with the task gone, the ordinary rule is back.
  it("is abandoned once the task drains", () => {
    const { resultByCallId } = buildTranscript(
      [callStarted(0, "c1"), spawn(1, "c1", "t1"), completed(2)],
      false,
    );

    expect(resultByCallId.get("c1")?.text).toMatch(ABANDONED);
  });

  /// The notification a background task closes on dies with the child that
  /// would send it, so a run the harness has stopped naming is over however it
  /// went — otherwise the panel keeps it shimmering with a Stop button for the
  /// rest of the session.
  it("is done once the task drains, with or without a notification", () => {
    const answered = (seq: number, callId: string): AgentEvent =>
      event(seq, {
        type: "tool_call_completed",
        callId,
        result: {
          text: "Command running in background with ID: t1",
          isError: false,
          structured: null,
          exitCode: null,
          durationMs: null,
          images: [],
        },
      } as AgentEventPayload);

    const log = [callStarted(0, "c1"), spawn(1, "c1", "t1"), answered(2, "c1")];

    expect(buildTranscript(log, true, new Set(["t1"])).subagentById.get("c1")?.done).toBe(false);
    expect(buildTranscript(log, true, new Set()).subagentById.get("c1")?.done).toBe(true);
  });

  /// fx reports nothing at all about a child: no events, no progress, and no
  /// handle a stop could name. Both readings that follow from that are made
  /// here rather than in the renderer, so both are pinned here.
  describe("a run from a harness that streams nothing", () => {
    const fx = (seq: number, payload: AgentEventPayload): AgentEvent => ({
      ...event(seq, payload),
      harness: "fx",
    });

    const fxCall = (seq: number, callId: string): AgentEvent =>
      fx(seq, {
        type: "tool_call_started",
        callId,
        name: "subagent",
        toolType: "subagent_spawn",
        input: { request: { action: "run", task: "Reply with exactly: hi" } },
        rawInput: null,
        title: null,
      } as AgentEventPayload);

    /// `agentId` is empty on the wire because fx publishes no handle, and the
    /// spawning call's id is what the envelope correlates on.
    const fxSpawn = (seq: number, callId: string): AgentEvent => ({
      ...fx(seq, {
        type: "subagent_started",
        agentId: "",
        label: "Subagent",
        description: "Reply with exactly: hi",
        prompt: null,
      } as AgentEventPayload),
      subagent: { id: callId, label: "Subagent" },
    });

    it("files the run against the call that spawned it", () => {
      const { subagentById, turns } = buildTranscript(
        [prompt(0, "go", false), fxCall(1, "c1"), fxSpawn(2, "c1"), completed(3)],
        false,
      );

      const run = subagentById.get("c1");
      expect(run?.description).toBe("Reply with exactly: hi");
      expect(run?.spawn?.payload.type).toBe("tool_call_started");
      // The lifecycle event belongs to the run, not to the conversation, so it
      // draws no row — the spawning call is the only thing in the turn.
      expect(turns[0].work).toHaveLength(1);
    });

    /// `inline` is what keeps the chat drawing the tool row. A row that only
    /// navigated would open a panel holding what the reader was already reading.
    it("is drawn inline, where a harness that streams the child's work is not", () => {
      const { subagentById } = buildTranscript([fxCall(0, "c1"), fxSpawn(1, "c1")], true);
      expect(subagentById.get("c1")?.inline).toBe(true);

      const claude = buildTranscript([callStarted(0, "c2"), spawn(1, "c2", "t1")], true);
      expect(claude.subagentById.get("c2")?.inline).toBe(false);
    });

    /// An empty `agentId` is *no handle*, not a handle that has yet to arrive —
    /// filled with the call id it would read as stoppable and the panel would
    /// offer a button whose request fx could not take.
    it("names no task, so nothing offers to stop it", () => {
      const { subagentById } = buildTranscript([fxCall(0, "c1"), fxSpawn(1, "c1")], true);
      expect(subagentById.get("c1")?.taskId).toBeNull();
    });

    /// fx 0.0.17's call answers at once and the child works on; the mapper
    /// lists it as a background task under the call's id until the report.
    describe("a named child working in the background", () => {
      const named = (seq: number, callId: string): AgentEvent =>
        fx(seq, {
          type: "tool_call_started",
          callId,
          name: "subagent",
          toolType: "subagent_spawn",
          input: { action: "message", agent: "worker", message: "Reply with exactly: hi" },
          rawInput: null,
          title: null,
        } as AgentEventPayload);
      const answered = (seq: number, callId: string): AgentEvent =>
        fx(seq, {
          type: "tool_call_completed",
          callId,
          result: { text: "Sent to worker, which works on it now.", isError: false, structured: null, exitCode: null, durationMs: null, images: [] },
        } as AgentEventPayload);
      const log = [named(0, "c1"), fxSpawn(1, "c1"), answered(2, "c1")];

      it("is running while its task is live, and opens only once done", () => {
        const run = buildTranscript(log, false, new Set(["c1"])).subagentById.get("c1")!;
        expect([run.done, run.background, opensTab(run), canOpenTab(run)]).toEqual([false, false, true, false]);
        // No Stop: fx has no request to end a child.
        expect(run.taskId).toBeNull();
      });

      it("is done once its task is gone", () => {
        const run = buildTranscript(log, false, new Set()).subagentById.get("c1")!;
        expect([run.done, canOpenTab(run)]).toEqual([true, true]);
      });
    });
  });
});

describe("a pending ask", () => {
  const ask = (seq: number, requestId: string) =>
    event(seq, { type: "permission_requested", requestId, toolName: "shell" } as AgentEventPayload);
  const decided = (seq: number, requestId: string) =>
    event(seq, { type: "permission_decided", requestId } as AgentEventPayload);
  const pending = (events: AgentEvent[]) =>
    buildTranscript(events, true).pendingAsks.map((a) => a.requestId);

  it("is retired by its decision", () => {
    expect(pending([ask(0, "a"), decided(1, "a"), ask(2, "b")])).toEqual(["b"]);
  });

  // #301: a respawned Codex child numbered its requests from 0 again.
  it("is not retired by a decision made before it under the same id", () => {
    expect(pending([ask(0, "0"), decided(1, "0"), ask(2, "0")])).toEqual(["0"]);
  });
});

describe("a secret card", () => {
  const asked = (seq: number, requestId: string) =>
    event(seq, { type: "secret_requested", requestId, name: "GH_TOKEN", reason: "gh login" });
  type Outcome = "saved" | "declined" | "replaced" | "used" | "withdrawn" | "signed_in";
  const answered = (seq: number, requestId: string, outcome: Outcome) =>
    event(seq, { type: "secret_answered", requestId, name: "GH_TOKEN", outcome });
  const pending = (events: AgentEvent[], live: boolean) =>
    buildTranscript(events, live).pendingAsks.map((a) => a.requestId);

  it("stays open past its turn and with no child running", () => {
    expect(pending([prompt(0, "log in", false), asked(1, "r"), completed(2)], false)).toEqual(["r"]);
  });

  it("closes on its own answer, whatever the outcome", () => {
    for (const outcome of ["saved", "declined", "replaced", "used", "withdrawn", "signed_in"] as const) {
      expect(pending([asked(0, "r"), answered(1, "r", outcome)], true)).toEqual([]);
    }
  });

  it("draws a row for a saved, declined or signed-in answer, none for a replaced or withdrawn one or the ask", () => {
    const draws = (outcome: Outcome) => rendersRow(answered(0, "r", outcome));
    const rows = [draws("saved"), draws("declined"), draws("used"), draws("signed_in"), draws("replaced"), draws("withdrawn")];
    expect([...rows, rendersRow(asked(0, "r"))]).toEqual([true, true, true, true, false, false, false]);
  });

  it("draws names asked together as one card, led by the first still open", () => {
    const inGroup = (seq: number, requestId: string, name: string, group?: string) =>
      event(seq, { type: "secret_requested", requestId, name, reason: "deploy", group });
    const events = [
      inGroup(0, "a", "R2_ACCOUNT_ID", "g"),
      inGroup(1, "b", "R2_ACCESS_KEY_ID", "g"),
      asked(2, "alone"),
      inGroup(3, "c", "R2_BUCKET", "g"),
    ];
    const cards = (list: AgentEvent[]) => {
      const asks = buildTranscript(list, true).pendingAsks;
      return asks.flatMap((ask) => {
        if (ask.type !== "secret_requested") return [];
        const card = secretCard(asks, ask);
        return card.length ? [card.map((a) => a.requestId)] : [];
      });
    };
    expect(cards(events)).toEqual([["a", "b", "c"], ["alone"]]);
    // One field answered from a phone leaves the card; the rest stay up as one.
    expect(cards([...events, answered(4, "a", "saved")])).toEqual([["b", "c"], ["alone"]]);
  });

  it("waits behind an Unlock vault card that closes silently once unlocked", () => {
    const locked = event(1, { type: "vault_unlock_requested", requestId: "v", names: ["GH_TOKEN"] });
    expect(pending([prompt(0, "log in", false), locked, completed(2)], false)).toEqual(["v"]);
    const unlocked = event(3, { type: "secret_answered", requestId: "v", name: "GH_TOKEN", outcome: "unlocked" });
    const after = buildTranscript([prompt(0, "log in", false), locked, completed(2), unlocked], false);
    expect(after.pendingAsks).toEqual([]);
    expect(drawsSecretAnswer("unlocked")).toBe(false);
  });
});

describe("drawsSameTurn", () => {
  const result = (seq: number, callId: string) =>
    event(seq, {
      type: "tool_call_completed",
      callId,
      result: { text: "ok", isError: false, structured: null, exitCode: 0, durationMs: null, images: [] },
    } as AgentEventPayload);

  const view = (events: AgentEvent[], index: number) => {
    const t = buildTranscript(events);
    return { ...t, turn: t.turns[index] };
  };

  const log = [prompt(1, "one", false), callStarted(2, "a"), result(3, "a"), completed(4)];

  it("holds for an old turn when a later one moves", () => {
    const next = [...log, prompt(5, "two", false), callStarted(6, "b")];
    expect(drawsSameTurn(view(log, 0), view(next, 0))).toBe(true);
  });

  it("breaks when a result lands for one of the turn's calls", () => {
    const open = [prompt(1, "one", false), callStarted(2, "a")];
    expect(drawsSameTurn(view(open, 0), view([...open, result(3, "a")], 0))).toBe(false);
  });
});

describe("drawsSameItem", () => {
  const result = (seq: number, callId: string) =>
    event(seq, {
      type: "tool_call_completed",
      callId,
      result: { text: "ok", isError: false, structured: null, exitCode: 0, durationMs: null, images: [] },
    } as AgentEventPayload);
  const child = (seq: number, callId: string, payload: object) =>
    ({ ...event(seq, payload as AgentEventPayload), subagent: { id: callId, label: "Explore" } }) as AgentEvent;

  /// Which of a running turn's rows a new event redraws.
  const redrawn = (before: AgentEvent[], next: AgentEvent) => {
    const a = buildTranscript(before, true);
    const b = buildTranscript([...before, next], true);
    const [x, y] = [a.turns[0].work, b.turns[0].work];
    return y.flatMap((item, i) => (x[i] && drawsSameItem(x[i], item, a, b) ? [] : [i]));
  };

  const log = [prompt(1, "one", false), callStarted(2, "a"), text(3, "between"), callStarted(4, "b")];

  it("redraws the new row alone", () => {
    expect(redrawn(log, text(5, "next"))).toEqual([3]);
  });

  it("redraws an old row its result lands on", () => {
    expect(redrawn(log, result(5, "a"))).toContain(0);
    expect(redrawn(log, result(5, "a"))).not.toContain(2);
  });

  it("redraws an old row its edits land on", () => {
    const edits = event(5, { type: "file_edits", callId: "a", edits: [] } as AgentEventPayload);
    expect(redrawn(log, edits)).toContain(0);
  });

  it("counts edits as a row only where no call draws them", () => {
    const edits = (callId: string | null) => event(5, { type: "file_edits", callId, edits: [] } as AgentEventPayload);
    expect([rendersRow(edits(null)), rendersRow(edits("a"))]).toEqual([true, false]);
    const rows = (callId: string | null) => buildTranscript([...log, edits(callId)], true).turns[0].rows;
    expect(rows(null)).toBe(rows("a") + 1);
  });

  it("redraws a subagent's row as the subagent moves", () => {
    const started = [...log, child(5, "a", { type: "subagent_started", agentId: "t", label: "Explore", description: null, prompt: null })];
    const moved = child(6, "a", { type: "subagent_progress", agentId: "t", description: "reading", lastTool: null, usage: null });
    expect(redrawn(started, moved)).toEqual([0]);
  });

  it("redraws a group a call joins", () => {
    const calls = [2, 3, 4, 5].map((seq) => callStarted(seq, `g${seq}`));
    const before = [prompt(1, "one", false), ...calls];
    expect(isToolGroup(buildTranscript(before, true).turns[0].work[0])).toBe(true);
    expect(redrawn(before, callStarted(6, "g6"))).toEqual([0]);
  });
});

describe("segmentMedia", () => {
  function result(seq: number, callId: string, body: string, images: number): AgentEvent {
    return event(seq, {
      type: "tool_call_completed",
      callId,
      result: {
        text: body,
        isError: false,
        structured: null,
        exitCode: null,
        durationMs: null,
        images: Array.from({ length: images }, (_, i) => ({
          path: `/archived/${callId}-${i}.png`,
          url: null,
          mimeType: "image/png",
        })),
      },
    } as AgentEventPayload);
  }

  const video = "/Users/me/.dray/browser/recordings/s1/flow.mp4";
  const stop = { command: 'dray browser record stop "flow"' };

  /// A grouped run's results sit after the group in `work`, so the pictures of
  /// calls folded into one row must still be found.
  it("finds every picture, grouped calls included, and each recording once", () => {
    const { turns, resultByCallId } = buildTranscript(
      [
        prompt(0, "go", false),
        callStarted(1, "a"),
        result(2, "a", "", 1),
        callStarted(3, "b", stop),
        result(4, "b", `saved ${video}`, 2),
        text(5, `watch ${video}.`),
        text(6, "done"),
        completed(7, "done"),
      ],
      false,
    );
    const [seg] = segmentWork(turns[0]);
    const media = segmentMedia(seg.items, turns[0].finalText, resultByCallId);
    expect(media.map((m) => ("image" in m ? m.image.path : m.video))).toEqual([
      "/archived/a-0.png",
      video,
      "/archived/b-0.png",
      "/archived/b-1.png",
    ]);
  });

  const paths = (items: AgentEvent[]) => {
    const results = new Map(
      items.flatMap(({ payload }) => (payload.type === "tool_call_completed" ? [[payload.callId, payload.result]] : [])) as [string, ToolResult][],
    );
    return segmentMedia(items, null, results).map((m) => ("video" in m ? m.video : null));
  };

  /// A file that only mentions a recording path — this very test file, read
  /// back by an agent, or searched for the command — is not a recording.
  it("reads a video add's output, in any home", () => {
    const moved = "/srv/dray/browser/recordings/s1/screen.mp4";
    const items = [
      { seq: 1, payload: { type: "tool_call_started", callId: "add", input: { command: `dray video add /tmp/screen.mov` } } },
    ] as never[];
    const results = new Map([["add", { text: `${moved}\n` }]]) as never;
    expect(segmentMedia(items, null, results)).toEqual([{ video: moved }]);
  });

  /// The final message plays an `@` mention of a recording too, so the row
  /// under the summary must not play it a second time.
  it("skips a recording the final message names as an @ mention", () => {
    const items = [{ seq: 1, payload: { type: "assistant_text", text: `saved ${video}` } }] as never[];
    expect(segmentMedia(items, `Proof: @${video}`, new Map())).toEqual([]);
  });

  it("does not read a home-relative path as an absolute one", () => {
    const items = [
      { seq: 1, payload: { type: "assistant_text", text: "see ~/.dray/browser/recordings/s1/a.mp4 for it" } },
    ] as never[];
    expect(segmentMedia(items, null, new Map())).toEqual([]);
  });

  it("reads recordings out of record stop's output alone", () => {
    const fixture = `const video = "${video}"`;
    expect(paths([callStarted(1, "a", { file_path: "/x/transcript.test.ts" }), result(2, "a", fixture, 0)])).toEqual([]);
    expect(paths([callStarted(1, "a", { command: "rg -n 'dray browser record stop' src" }), result(2, "a", fixture, 0)])).toEqual([]);
  });

  /// Codex wraps every command in its shell's `-lc '…'`.
  it("takes record stop wherever a shell runs it", () => {
    for (const command of [`/bin/zsh -lc 'dray browser record stop flow'`, "cd /x && dray browser record stop"]) {
      expect(paths([callStarted(1, "a", { command }), result(2, "a", `saved ${video}`, 0)])).toEqual([video]);
    }
  });

  /// A prompt sent mid-call can leave the result in a later segment, so it is
  /// read through the transcript's own map rather than out of `items`.
  it("finds a recording whose result landed after its segment", () => {
    const results = new Map([["a", (result(2, "a", `saved ${video}`, 0).payload as { result: ToolResult }).result]]);
    expect(segmentMedia([callStarted(1, "a", stop)], null, results)).toEqual([{ video }]);
  });

  /// The collapsed view already draws the final message, video and all.
  it("leaves the final message's recording to the final message", () => {
    const media = segmentMedia(
      [result(1, "a", `saved ${video}`, 0), text(2, `here: ${video}`)],
      `here: ${video}`,
      new Map(),
    );
    expect(media).toEqual([]);
  });

  it("finds a recording under any dev home", () => {
    const paths = [
      "/Users/me/.dray-dev/browser/recordings/s1/a.mp4",
      "/Users/me/.dray-worktrees/opal-plum/browser/recordings/s1/b.mp4",
    ];
    const items = paths.flatMap((path, i) => [callStarted(2 * i, `c${i}`, stop), result(2 * i + 1, `c${i}`, `saved ${path}`, 0)]);
    const results = new Map(
      items.flatMap(({ payload }) => (payload.type === "tool_call_completed" ? [[payload.callId, payload.result]] : [])) as [string, ToolResult][],
    );
    const media = segmentMedia(items, "done", results);
    expect(media.map((m) => ("video" in m ? m.video : null))).toEqual(paths);
  });

  /// The More tab's grid: the reader's own pictures too, newest first, each
  /// recording once, and nothing a subagent produced.
  it("sessionMedia lists the main thread's media newest first", () => {
    const attached = event(0, {
      type: "user_message",
      text: "look",
      images: [{ path: "/att/mine.png", url: null, mimeType: "image/png" }],
      issues: [],
      baseline: null,
      queued: false,
      from: null,
      cwd: null,
    });
    const fromSubagent = { ...result(3, "c", "", 1), subagent: { toolUseId: "t" } } as unknown as AgentEvent;
    const other = "/Users/me/.dray/browser/recordings/s1/other.mp4";
    const media = sessionMedia([
      attached,
      callStarted(1, "a", stop),
      result(2, "a", `saved ${video}`, 1),
      callStarted(3, "b"),
      result(4, "b", `read ${other}`, 0),
      fromSubagent,
    ]);
    expect(media.map((m) => ["image" in m ? m.image.path : m.video, m.byYou])).toEqual([
      [video, false],
      ["/archived/a-0.png", false],
      ["/att/mine.png", true],
    ]);
  });

  it("sessionMedia names a picture by the file its tool read and keeps the time", () => {
    const media = sessionMedia([callStarted(1, "a", { file_path: "/tmp/proj/dashboard.png" }), result(2, "a", "", 1)]);
    expect(media).toEqual([
      { image: expect.objectContaining({ path: "/archived/a-0.png" }), byYou: false, at: "2026-08-13T00:00:00Z", name: "dashboard.png" },
    ]);
  });

  it("hiddenInBotChat keeps only media a bot's chat does not draw", () => {
    const named = "/Users/me/.dray/browser/recordings/s1/named.mp4";
    const unnamed = "/Users/me/.dray/browser/recordings/s1/unnamed.mp4";
    const shot = { path: "/shots/tool.png", url: null, mimeType: "image/png" };
    const mine = { path: "/att/mine.png", url: null, mimeType: "image/png" };
    const events = [event(0, { type: "assistant_text", block: null, text: `Proof: ${named}` })];
    const hidden = hiddenInBotChat(events, [
      { video: named, byYou: false },
      { video: unnamed, byYou: false },
      { image: shot, byYou: false },
      { image: mine, byYou: true },
    ]);
    expect(hidden.map((m) => ("video" in m ? m.video : m.image.path))).toEqual([unnamed, "/shots/tool.png"]);
  });
});

describe("a compaction", () => {
  const compacted = (aborted?: boolean) =>
    event(0, { type: "context_compacted", trigger: "manual", preTokens: null, postTokens: null, durationMs: null, aborted });

  it("draws a row when it landed and none when it stopped short", () => {
    expect([rendersRow(compacted()), rendersRow(compacted(true))]).toEqual([true, false]);
  });
});
