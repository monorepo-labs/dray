import { patchRow } from "@/lib/keep";
import type { SessionIndexItem } from "@/types/events";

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

/// Every row held: the side on screen, and the active tasks it leaves out.
export function everyRow(shown: SessionIndexItem[], active: SessionIndexItem[]): SessionIndexItem[] {
  if (shown === active) return shown;
  const ids = new Set(shown.map((r) => r.sessionId));
  return [...shown, ...active.filter((r) => !ids.has(r.sessionId))];
}
