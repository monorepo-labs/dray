import { invoke } from "@/lib/transport";
import type { IntegrationsView, IssueTracker } from "@/types/events";

/// Right after an update the last version's server runs on until no agent is
/// working, and has none of the commands trackers came with.
export const FINISHING_UPDATE = "Dray is still finishing its update. Try again once no agent is working.";

const lacks = (e: unknown) => String(e).startsWith("unknown command");

/// `invoke` for an issue command a server from before tracker plugins lacks.
export function invokeIssues<T>(cmd: string, args: Record<string, unknown>): Promise<T> {
  return invoke<T>(cmd, args).catch((e) => {
    throw lacks(e) ? FINISHING_UPDATE : e;
  });
}

/// Puts a signed-in tracker on the Issues page. An older server keeps no such
/// list and shows GitHub by itself, so there what was `read` already is right.
export async function putOnIssues(tracker: IssueTracker, read: IntegrationsView): Promise<IntegrationsView> {
  return invoke<IntegrationsView>("set_issue_tracker", { tracker, on: true }).catch((e) => {
    if (lacks(e)) return read;
    throw e;
  });
}
