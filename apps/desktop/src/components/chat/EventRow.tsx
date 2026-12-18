import { ArrowRightEndOnRectangleIcon, KeyIcon } from "@heroicons/react/16/solid";

import AssistantMessage from "@/components/chat/AssistantMessage";
import { MachineIconNamed } from "@/components/MachineIcon";
import Reasoning from "@/components/chat/Reasoning";
import ToolCall from "@/components/chat/ToolCall";
import { Replyable } from "@/components/chat/Replies";
import UserMessage from "@/components/chat/UserMessage";
import FileEdits from "@/components/chat/FileEdits";
import IssueCard from "@/components/chat/IssueCard";
import MergeCard from "@/components/chat/MergeCard";
import { PartyChip, type Party } from "@/components/chat/PartyChip";
import { useSecretParties } from "@/hooks/useSecretParties";
import { isModClick } from "@/lib/platform";
import { compactTokens, resetTime } from "@/lib/format";
import { drawsFailure, drawsSecretAnswer } from "@/lib/transcript";
import { cn } from "@/lib/utils";
import type { AgentEvent, Bot, FileEdit, SecretTask, ToolResult } from "@/types/events";

/// A quiet single line for the events that are context rather than content.
function Notice({
  children,
  tone = "muted",
  wrap = false,
}: {
  children: React.ReactNode;
  tone?: "muted" | "destructive";
  /// Lets the text run onto a second line. Off by default — most notices are
  /// context the reader skims — but on where every word carries information the
  /// reader has to act on, and a clipped tail would hide it.
  wrap?: boolean;
}) {
  return (
    <p
      className={cn(
        "flex gap-2 text-chat",
        wrap ? "items-start" : "items-center",
        tone === "destructive" ? "text-destructive" : "text-muted-foreground",
      )}
    >
      <span className={wrap ? "min-w-0 wrap-anywhere" : "truncate"}>{children}</span>
    </p>
  );
}

/// A closed secret card, in the words and size of "Started a new task": what
/// happened and who to, never the value or where it went.
export function SecretAnswer({
  name,
  outcome,
  task,
  kept,
  auto,
  machine,
  signIn,
}: {
  name: string;
  outcome: string;
  task?: SecretTask;
  kept?: boolean;
  auto?: boolean;
  /// Saved on another machine and kept here in memory alone.
  machine?: string;
  /// The service a sign-in card named, which the line reads by in place of the name.
  signIn?: string;
}) {
  const parties = useSecretParties();
  const id = name;
  const chip = task && (
    <SecretChip party={{ id: task.sessionId, title: task.title, machine: task.machine }} open={parties.open} />
  );
  if (signIn) {
    const signed =
      outcome === "declined"
        ? `Declined to sign in to ${signIn}${chip ? " for" : ""}`
        : outcome === "signed_in"
          ? `Signed in to ${signIn}${chip ? " for" : ""}`
          : `Sent the ${signIn} sign-in code${chip ? " to" : ""}`;
    return (
      <div className="flex max-w-full items-center gap-0.5 self-start text-ui text-muted-foreground">
        <SignInMark />
        <span className="shrink-0">{signed}</span>
        {chip}
      </div>
    );
  }
  // Declined and Use from read as the reader's own act, so they name no task.
  const said =
    outcome === "declined" ? (
      <>Declined {id}</>
    ) : outcome === "used" && machine ? (
      <span className="flex items-center gap-1">
        Used {id} from
        <MachineIconNamed name={machine} className="size-3.5" />
        {machine}
      </span>
    ) : chip ? (
      <>Sent {id} to</>
    ) : outcome === "used" ? (
      <>Used saved {id}{auto ? " without asking" : ""}</>
    ) : (
      <>Saved {id}{kept ? " on this machine" : " for 24 hours"}</>
    );
  return (
    <div className="flex max-w-full items-center gap-0.5 self-start text-ui text-muted-foreground">
      <SecretKey />
      <span className="shrink-0">{said}</span>
      {outcome !== "declined" && !(outcome === "used" && machine) && chip}
    </div>
  );
}

/// A bot's task on another machine asked its bot: the line in the task's chat.
function SecretAsked({ sessionId, name, signIn }: { sessionId: string; name: string; signIn?: string }) {
  const parties = useSecretParties();
  const bot = parties.botOf(sessionId);
  return (
    <div className="flex max-w-full items-center gap-0.5 self-start text-ui text-muted-foreground">
      {signIn ? <SignInMark /> : <SecretKey />}
      <span className="shrink-0">Asked</span>
      {bot ? <SecretChip party={bot} open={parties.open} /> : <span className="shrink-0 px-1">its bot</span>}
      <span className="shrink-0">
        {signIn ? `to sign in to ${signIn}` : `for ${name}`}
      </span>
    </div>
  );
}

/// Marks a sign-in card's line, as the key marks a secret's.
function SignInMark() {
  return <ArrowRightEndOnRectangleIcon className="mr-1 size-3.5 shrink-0" aria-hidden />;
}

/// Marks a line as a secret's, the card's own key at the line's text size.
function SecretKey() {
  return <KeyIcon className="mr-1 size-3.5 shrink-0" aria-hidden />;
}

function SecretChip({ party, open }: { party: Party; open: (party: Party, alone: boolean) => void }) {
  return <PartyChip parties={[party]} onClick={(e) => open(party, isModClick(e))} />;
}

/// The one place event payloads become UI. Every variant is handled; the default
/// arm exists for a payload kind from a newer backend than this build.
export default function EventRow({
  event,
  resultByCallId,
  editsByCallId,
  hideToolLabel = false,
  openTool = false,
  onOpenSession,
  onOpenBot,
}: {
  event: AgentEvent;
  /// Results keyed by call id, so a started call renders its own outcome without
  /// searching the event list itself.
  resultByCallId: Map<string, ToolResult>;
  /// The edits each call made, so a patch draws one row rather than a header
  /// and a separate expander naming the same file again.
  editsByCallId?: Map<string, FileEdit[]>;
  /// Passed down by `ToolGroupRow`, whose header already names the tool.
  hideToolLabel?: boolean;
  /// Draws a tool call already expanded. Only the subagent panel sets it, for
  /// the call the reader opened the run to see.
  openTool?: boolean;
  /// Opens the session that relayed a prompt. Only a `user_message` reads it,
  /// and only one that came over the orchestration socket.
  onOpenSession?: (sessionId: string) => void;
  /// Opens a bot a `user_message` tags. Only a bot's chat has bots to tag.
  onOpenBot?: (bot: Bot) => void;
}) {
  const { payload } = event;

  switch (payload.type) {
    case "user_message":
      if (payload.kickoff) return null;
      return (
        <UserMessage
          eventId={event.id}
          text={payload.text}
          images={payload.images}
          issues={payload.issues}
          from={payload.from}
          cwd={payload.cwd}
          replyTo={payload.replyTo}
          onOpenSession={onOpenSession}
          onOpenBot={onOpenBot}
        />
      );

    case "assistant_text":
      if (event.subagent) return <AssistantMessage text={payload.text} />;
      return (
        <Replyable eventId={event.id} text={payload.text}>
          <AssistantMessage text={payload.text} />
        </Replyable>
      );

    case "reasoning":
      return <Reasoning text={payload.text} encrypted={payload.encrypted} />;

    case "tool_call_started":
      return (
        <ToolCall
          name={payload.name}
          toolType={payload.toolType}
          title={payload.title}
          input={payload.input}
          rawInput={payload.rawInput}
          result={resultByCallId.get(payload.callId)}
          edits={editsByCallId?.get(payload.callId)}
          source={{ sessionId: event.sessionId, callId: payload.callId }}
          hideLabel={hideToolLabel}
          defaultOpen={openTool}
        />
      );

    // Rendered by the `tool_call_started` row it completes, via `resultByCallId`.
    case "tool_call_completed":
      return null;

    // Drawn by the `tool_call_started` row it belongs to, via `editsByCallId`
    // — the same bargain `tool_call_completed` makes. A patch with no call to
    // hang off still draws, since losing the diff is worse than a stray row.
    case "file_edits":
      return payload.callId ? null : <FileEdits edits={payload.edits} />;

    case "error":
      return (
        <p className="whitespace-pre-wrap wrap-anywhere text-chat text-destructive">
          {payload.message}
        </p>
      );

    case "turn_completed":
      // Only a failure earns a line. Cost and token counts are accounting, not
      // conversation, and belong in a session-level surface rather than after
      // every message.
      //
      // `drawsFailure` also covers the user's own abort, which ends the turn as
      // an error on the wire (`aborted_streaming` mid-response, `aborted_tools`
      // mid-call) but was done on purpose — reporting a reader's own stop back
      // as a failure is noise. It lives in the builder because the builder drops
      // the text block this row repeats, and it may only do that where this row
      // actually draws.
      if (!drawsFailure(payload)) return null;
      // `finalText` is the harness's own sentence about what went wrong, and it
      // is the only thing here worth reading: "You've hit your session limit ·
      // resets 9:05pm", "Not logged in · Please run /login", "API Error: 529
      // Overloaded". Several name the cure.
      //
      // `stopReason` deliberately never reaches the screen. With the aborts
      // above suppressed, the only value that ever gets this far is
      // `stop_sequence` — a wire token that says nothing to a reader, and which
      // was being shown *instead* of the sentence next to it.
      //
      // `wrap` because these run long and the tail is the part worth having:
      // "raise it at claude.ai/settings/usage", "resets 9:05pm", "run /login".
      // Truncated, every one of them is clipped exactly where the cure starts.
      //
      // No icon. The sentence is already a whole statement and the red already
      // says which kind of statement it is, so a warning glyph in front of it
      // is the third thing on the row saying "this went wrong".
      return (
        <Notice tone="destructive" wrap>
          {payload.finalText?.trim() || "Turn failed"}
        </Notice>
      );

    case "merge_card":
      return <MergeCard event={event} />;

    case "issue_card":
      return <IssueCard event={event} />;

    // The harness's own sentence — a refusal, a safeguard notice — as written.
    case "notice":
      return <Notice wrap>{payload.text}</Notice>;

    case "secret_requested":
      // The card is in the bot's chat on another machine; here, only where it went.
      return payload.bot ? <SecretAsked sessionId={event.sessionId} name={payload.name} signIn={payload.signIn?.service} /> : null;

    case "secret_answered":
      return drawsSecretAnswer(payload.outcome) ? (
        <SecretAnswer
          name={payload.name}
          outcome={payload.outcome}
          task={payload.task}
          kept={payload.kept}
          auto={payload.auto}
          machine={payload.machine}
          signIn={payload.signIn}
        />
      ) : null;

    case "rate_limited": {
      // Only actionable reports reach here — the mapper drops the healthy ones
      // — so anything that arrives is worth a line. Overage in use is the
      // softer case: work continues, but the bill moves to usage.
      const resets = payload.resetsAt ? resetTime(payload.resetsAt) : "";
      const suffix = resets ? ` Resets ${resets}.` : "";

      if (payload.usingOverage) {
        return (
          <Notice wrap>
            Plan limit reached — now billed as usage.{suffix}
          </Notice>
        );
      }

      return (
        <Notice tone="destructive" wrap>
          Usage limit reached.{suffix}
          {payload.overageDisabledReason === "org_level_disabled" &&
            " Your organization has overage turned off."}
        </Notice>
      );
    }

    // First line only, and no red. The auto-mode classifier appends a whole
    // paragraph of reasoning nobody reads, and the refusal is already visible
    // in the tool it refused. Led with the verdict, since the harness buries it
    // at the end of a sentence long enough to be truncated away — "Permission to
    // run `rm -rf /Users/…" on its own reads as a command that ran.
    case "permission_denied": {
      const line = payload.message.split("\n")[0];
      // ponytail: a character count standing in for "does the verdict survive
      // the truncation". Measure the row if a message ever lands near the edge.
      const led = line.slice(0, 40).toLowerCase().includes("denied");

      return (
        <Notice>
          {led ? line : `Permission denied. ${line}`}
        </Notice>
      );
    }

    // Shaped like a settled tool call — label then detail — because that is what
    // it is: work the harness did on the conversation, reported after the fact.
    // No caret; there is nothing underneath to open.
    case "context_compacted": {
      if (payload.aborted) return null;
      const saved =
        payload.preTokens != null && payload.postTokens != null
          ? payload.preTokens - payload.postTokens
          : null;

      return (
        <div className="flex w-full items-center gap-2 text-chat">
          <span className="shrink-0 text-foreground/80">Compacted</span>
          {saved != null && saved > 0 && (
            <span className="min-w-0 max-w-fit truncate text-muted-foreground">
              Saved {compactTokens(saved)} tokens
            </span>
          )}
        </div>
      );
    }

    // Deliberately unrendered. Session setup, token counts, subagent lifecycle,
    // and stream previews drive UI elsewhere (the header, the subagent panel,
    // the live block).
    case "turn_started":
    case "usage_update":
    case "subagent_started":
    case "subagent_progress":
    case "subagent_completed":
    case "background_tasks_changed":
    case "delta":
    // Drives the working indicator, not a row. It marks the start of a wait, and
    // a wait is exactly the thing with nothing to show.
    case "model_request_started":
    // Drives the live indicator, not a row — the compaction it opens draws its
    // own line when it closes.
    case "context_compaction_started":
    // Every held request lives outside the turn stack: `Chat` renders the open
    // ones below the transcript, where a subagent's request has somewhere to go
    // and a main-thread one can't be buried in a turn that collapses. A settled
    // one draws nothing anywhere — for a question because the `AskUserQuestion`
    // row underneath reports what was answered.
    case "permission_requested":
    case "questions_asked":
    case "permission_decided":
      return null;

    default:
      return null;
  }
}
