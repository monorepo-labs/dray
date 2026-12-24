import { patchRow } from "@/lib/keep";
import type { SessionIndexItem, SessionStatusEvent, SessionTitleEvent } from "@/types/events";

/// The active tasks once a server says `item` is new or changed: a settled one
/// leaves, any other is taken as it now stands.
export function withChanged(rows: SessionIndexItem[], item: SessionIndexItem): SessionIndexItem[] {
  if (item.archived) return withoutTask(rows, item.sessionId);
  return rows.some((r) => r.sessionId === item.sessionId) ? patchRow(rows, item.sessionId, () => item) : [...rows, item];
}

/// `rows` without one task, the same list where it held none.
export function withoutTask(rows: SessionIndexItem[], sessionId: string): SessionIndexItem[] {
  return rows.some((r) => r.sessionId === sessionId) ? rows.filter((r) => r.sessionId !== sessionId) : rows;
}

/// A turn ending moves when its task was last active.
export function withStatus(rows: SessionIndexItem[], { sessionId, modified }: SessionStatusEvent): SessionIndexItem[] {
  return modified ? patchRow(rows, sessionId, (r) => ({ ...r, modified })) : rows;
}

/// A new title, bar a generated one landing late on a task the reader renamed.
export function withTitle(rows: SessionIndexItem[], { sessionId, title, titleLocked }: SessionTitleEvent): SessionIndexItem[] {
  return patchRow(rows, sessionId, (r) => (titleLocked || !r.titleLocked ? { ...r, title, titleLocked } : r));
}
