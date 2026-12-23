import { openIssue, trackerOf } from "@/lib/issue";
import type { AgentEvent, IssueCardRow, IssueRef } from "@/types/events";

export type IssueCardPayload = Extract<AgentEvent["payload"], { type: "issue_card" }>;

/// Each card's issues the reader handed to the agent, by card id.
export type IssueStarts = Map<string, Set<number>>;

export function issueStarts(events: readonly AgentEvent[]): IssueStarts {
  const out: IssueStarts = new Map();
  for (const { payload } of events) {
    if (payload.type !== "issue_approved") continue;
    const card = out.get(payload.cardId) ?? new Set<number>();
    card.add(payload.number);
    out.set(payload.cardId, card);
  }
  return out;
}

/// A stable string for `issueStarts`, so a context built from it changes
/// only when a hand-off lands, not on every event.
export function startsKey(starts: IssueStarts): string {
  return [...starts].map(([card, rows]) => `${card}:${[...rows].join(",")}`).join(";");
}

/// What `openIssue` takes for a row: GitHub's `owner/repo#n` identifier, or
/// GitLab's `group/project#n`. A plugin's row holds its own.
export function rowRef(repo: string, row: IssueCardRow): IssueRef {
  const identifier = row.identifier ?? `${repo}#${row.number}`;
  return { tracker: trackerOf(identifier), id: "", identifier, title: row.title, url: row.url };
}

/// Where a card's row opens. `App` installs one that shows the issue in the
/// chat's own side panel; a module slot for `setIssueOpener`'s reason.
let cardOpener: ((sessionId: string, issue: IssueRef) => void) | null = null;

export function setCardIssueOpener(fn: ((sessionId: string, issue: IssueRef) => void) | null): void {
  cardOpener = fn;
}

/// A click on a card's row: the chat's side panel, GitHub on ⌘-click (Ctrl
/// elsewhere), and an issue tag's way where nothing is installed.
export function openCardIssue(sessionId: string, issue: IssueRef, event: { metaKey: boolean; ctrlKey: boolean }): void {
  if (cardOpener && !event.metaKey && !event.ctrlKey) return cardOpener(sessionId, issue);
  openIssue(issue, event);
}
