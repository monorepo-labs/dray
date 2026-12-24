import type { AgentEvent, QueueChangedEvent, SessionServingEvent, SessionSnapshot, SessionStatus } from "@/types/events";
import { forgetTranscript } from "@/lib/keptTranscripts";
import { provisionalOf, retireOldestProvisional } from "@/lib/provisional";

/// What a `dray-serve` sends on every connect: what lives in its memory and in
/// no log. A request is only ever answerable by the child that asked, so this
/// is the whole truth about which cards are open — a reconnect that kept its
/// own copy could draw one already answered, or miss one raised meanwhile.
/// See SERVE-PLAN.md.
export type LiveState = {
  asks: AgentEvent[];
  /// The newest `background_tasks_changed` per session, which replaces.
  tasks: AgentEvent[];
  /// Every non-empty queue. Absent from a server that predates it.
  queued?: QueueChangedEvent[];
  /// Every session left only serving. Absent from a server that predates it.
  serving?: SessionServingEvent[];
  /// Open secret cards. Logged, so already in the transcript: these only say
  /// who is waiting. Absent from a server that predates them.
  secrets?: AgentEvent[];
  /// Set by the app on This Mac's frame re-emitted from a `live_state` call's
  /// reply, never by a server.
  reply?: boolean;
};

/// The logged events a client missed: everything in `fetched` (a log tail, in
/// log order) after the newest event it already `held`. `null` where the tail
/// shares no event with what is held, so an older page is needed first.
///
/// Matched on event id, never `seq`: a Claude Code subagent numbers its own
/// events from 0 inside the same log, so no seq is a cursor.
export function missedEvents(held: AgentEvent[], fetched: AgentEvent[]): AgentEvent[] | null {
  const ids = new Set(held.map((e) => e.id));
  for (let i = fetched.length - 1; i >= 0; i--) {
    if (ids.has(fetched[i].id)) return fetched.slice(i + 1);
  }
  return held.length === 0 ? fetched : null;
}

/// Puts `fresh` — what a log read returned — into `current`, the session's
/// events now. The read was awaited and live events kept landing meanwhile:
/// whatever `current` holds that `held` (taken before the read) lacked and the
/// read did not return arrived after it, so it goes after every event the read
/// did. Appended instead, older events sat behind newer ones and a backward
/// walk read the wrong one as the newest.
///
/// Arrived means *after* the newest held event: one before it is an older page
/// prepended during the read, and stays where it is.
export function mergeMissed(current: AgentEvent[], held: AgentEvent[], fresh: AgentEvent[]): AgentEvent[] {
  const have = new Set(current.map((e) => e.id));
  if (fresh.every((e) => have.has(e.id))) return current;
  const heldIds = new Set(held.map((e) => e.id));
  const freshIds = new Set(fresh.map((e) => e.id));
  let lastHeld = -1;
  current.forEach((e, i) => {
    if (heldIds.has(e.id)) lastHeld = i;
  });
  let events = current.filter((e, i) => i <= lastHeld && !freshIds.has(e.id));
  let arrived = current.filter((e, i) => i > lastHeld && !freshIds.has(e.id));
  for (const e of fresh) {
    // One that arrived live already retired its own provisional prompt.
    const retire = e.payload.type === "user_message" && !have.has(e.id);
    // Sent during the read, its provisional prompt sits past `held`, and the
    // live event finds this one here and retires nothing.
    if (retire && !events.some((p) => provisionalOf(p, e)) && arrived.some((p) => provisionalOf(p, e))) {
      arrived = retireOldestProvisional(arrived, e);
      events = [...events, e];
      continue;
    }
    events = [...(retire ? retireOldestProvisional(events, e) : events), e];
  }
  return [...events, ...arrived];
}

/// `sessions` with what one's catch-up read put into it. One evicted while the
/// read was out loses the copy kept of it: that copy has these missing in its
/// middle, and reopening it asks only for what follows its end.
export function caughtUp(sessions: SessionSnapshot[], sessionId: string, held: AgentEvent[], fresh: AgentEvent[]): SessionSnapshot[] {
  if (!sessions.some((s) => s.sessionId === sessionId)) forgetTranscript(sessionId);
  return sessions.map((s) => {
    if (s.sessionId !== sessionId) return s;
    const events = mergeMissed(s.events, held, fresh);
    return events === s.events ? s : { ...s, events };
  });
}

/// Whether a session has no turn running, by its server's latest word. With
/// none `heard` since that server connected, the row held here can predate the
/// turn, so the server is asked; no answer counts as running.
export async function turnOver(
  heard: () => SessionStatus | undefined,
  read: () => Promise<{ status: SessionStatus } | null>,
): Promise<boolean> {
  if (heard()) return heard() !== "in_progress";
  return read().then(
    (row) => (heard() ?? row?.status) !== "in_progress",
    () => false,
  );
}

/// A live event onto a session's events. The real prompt retires the provisional
/// one drawn at send. One a log read already delivered is dropped: `serve.rs`'s
/// writer picks between replies and events at random, so a read's reply can
/// overtake an event emitted before it.
///
/// A retry replaces the retry before it: fx restates its countdown every second
/// for as long as a network is down, and only the newest one is ever read.
export function appendLive(events: AgentEvent[], event: AgentEvent): AgentEvent[] {
  if (events.some((e) => e.id === event.id)) return events;
  if (event.payload.type === "api_retry" && events.at(-1)?.payload.type === "api_retry") {
    return [...events.slice(0, -1), event];
  }
  return [...(event.payload.type === "user_message" ? retireOldestProvisional(events, event) : events), event];
}
