import type { SessionIndexItem } from "@/types/events";

/// Holding on to what a list already had, so a write that says nothing new
/// changes no identity and what draws it is left alone.

/// One record against another, field by field. Nested data is plain JSON off
/// the wire, and a spread copy shares it, so it is only written out where the
/// two really hold different objects. A field set to `undefined` is one left out.
function same(a: object, b: object): boolean {
  const [x, y] = [a, b] as Record<string, unknown>[];
  return [...new Set([...Object.keys(x), ...Object.keys(y)])].every(
    (k) =>
      Object.is(x[k], y[k]) ||
      (typeof x[k] === "object" && typeof y[k] === "object" && JSON.stringify(x[k]) === JSON.stringify(y[k])),
  );
}

/// `prev` where it says the same as `next`, else `next`.
export const keep = <T extends object>(prev: T | undefined, next: T): T =>
  prev && (prev === next || same(prev, next)) ? prev : next;

/// `items` with one session's row put through `change`: the very same array
/// where there is no such row or `change` moved nothing in it.
export function patchRow<T extends { sessionId: string }>(items: T[], sessionId: string, change: (row: T) => T): T[] {
  let moved = false;
  const next = items.map((i) => {
    if (i.sessionId !== sessionId) return i;
    const row = keep(i, change(i));
    moved ||= row !== i;
    return row;
  });
  return moved ? next : items;
}

/// A fresh read of a list with every row that did not move kept as it was.
export function keepRows<T extends { sessionId: string }>(prev: readonly T[], next: readonly T[]): T[] {
  const held = new Map(prev.map((i) => [i.sessionId, i]));
  return next.map((i) => keep(held.get(i.sessionId), i));
}

/// A server's `read` list of its rows, with each one that moved here since the
/// read was asked for left as `held` has it. A server's replies and events
/// leave on separate queues, so the list can land after a newer event: taken
/// whole, a task made elsewhere went missing and one settled or deleted came back.
export function overtaken<T extends { sessionId: string }>(
  held: readonly T[],
  read: readonly T[],
  moved: (sessionId: string) => boolean,
): T[] {
  return [...read.filter((i) => !moved(i.sessionId)), ...held.filter((i) => moved(i.sessionId))];
}

/// An open transcript with its own copy of the index fields taken from `row`.
/// The composer reads `archived` off it and the titlebar `title`; the location
/// rides along for `dray session settle --delete-worktree`, which moves `cwd`
/// out of the deleted tree.
export const withRow = <T extends SessionIndexItem>(open: T, row: SessionIndexItem): T => ({
  ...open,
  title: row.title,
  titleLocked: row.titleLocked,
  harness: row.harness,
  archived: row.archived,
  pinned: row.pinned,
  hidden: row.hidden,
  cwd: row.cwd,
  worktreeName: row.worktreeName,
  worktreeRemoved: row.worktreeRemoved,
  branch: row.branch,
});

type Titled = Pick<SessionIndexItem, "title" | "titleLocked">;

/// `row` as read, under the title `heard` since the read was asked for, `was`
/// being the last one heard before. One made by Dray never undoes a rename.
export const retitled = <T extends Titled>(row: T, was: Titled | undefined, heard: Titled | undefined): T =>
  heard && heard !== was && (heard.titleLocked || !row.titleLocked)
    ? { ...row, title: heard.title, titleLocked: heard.titleLocked }
    : row;

/// `status` once a server's rows are read: a task its server says is running,
/// with no live word since, is not idle because it was marked read here on an
/// older row. That mark would outrank the row for the whole turn.
export function stillRunning<S extends string>(
  status: Record<string, S>,
  read: readonly { sessionId: string; status: S }[],
  heard: Readonly<Record<string, S>>,
): Record<string, S> {
  return read.reduce(
    (now, { sessionId, status }) =>
      status === "in_progress" && now[sessionId] === "idle" && !heard[sessionId] ? withEntry(now, sessionId, status) : now,
    status,
  );
}

/// `record` with `key` set: the same object where it already says so.
export const withEntry = <V>(record: Record<string, V>, key: string, value: V): Record<string, V> =>
  record[key] === value ? record : { ...record, [key]: value };

/// `next` with every value that did not move kept as `prev` had it.
export function keepValues<V extends object>(prev: Readonly<Record<string, V>>, next: Readonly<Record<string, V>>): Record<string, V> {
  return Object.fromEntries(Object.entries(next).map(([k, v]) => [k, keep(prev[k], v)]));
}
