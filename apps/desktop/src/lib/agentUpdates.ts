import type { AgentRun, AgentUpdate, Harness, SessionIndexItem, SessionStatus } from "@/types/events";

/// Whether this agent's updater overwrites files a live child reads. The other
/// three install beside the running binary, so only these wait on a turn and
/// hold Send. `opencode upgrade` rewrites its one binary in `~/.opencode/bin`.
export function overwritesInPlace(harness: Harness): boolean {
  return harness === "pi" || harness === "omp" || harness === "fx" || harness === "opencode";
}

/// Whether a turn may be running on this agent.
///
/// Walks the statuses, not `rows`: the archived view swaps the running sessions
/// out of the sidebar's list. A running session with no row could be on any
/// agent, so it counts, which delays an update and never breaks a turn. One on
/// another machine does not: it reads none of this Mac's files.
export function turnRunningOn(
  harness: Harness,
  statuses: Record<string, SessionStatus>,
  rows: Pick<SessionIndexItem, "sessionId" | "harness">[],
  isLocal: (sessionId: string) => boolean,
): boolean {
  const harnessOf = new Map(rows.map((row) => [row.sessionId, row.harness]));
  return Object.entries(statuses).some(
    ([sessionId, status]) =>
      status === "in_progress" &&
      isLocal(sessionId) &&
      (harnessOf.get(sessionId) ?? harness) === harness,
  );
}

/// What Update agents did on a server, as its row says it. A failure leads
/// with why; an agent mid-turn updates once that ends.
export function agentRunsSaid(runs: AgentRun[]): string {
  if (!runs.length) return "Up to date.";
  const of = (outcome: AgentRun["outcome"]) => runs.filter((r) => r.outcome === outcome);
  return [
    ...of("failed").map((r) => `${r.label} failed: ${r.error ?? "no reason given"}`),
    ...of("updated").map((r) => `${r.label} ${r.latest}`),
    ...of("waiting").map((r) => `${r.label} after its turn`),
  ].join(" · ");
}

/// The update to run on its own now, or `null`.
///
/// `tried` is each agent's last attempted version: a failure stays on the update
/// list, and every update ends in a fresh check, so without it a failing updater
/// would run again the moment it finished. A newer release is a new attempt.
export function nextAutoUpdate(
  updates: AgentUpdate[],
  enabled: Harness[],
  turnRunning: (harness: Harness) => boolean,
  tried: ReadonlyMap<Harness, string>,
): AgentUpdate | null {
  return (
    updates.find(
      (u) =>
        enabled.includes(u.harness) &&
        tried.get(u.harness) !== u.latest &&
        !(overwritesInPlace(u.harness) && turnRunning(u.harness)),
    ) ?? null
  );
}
