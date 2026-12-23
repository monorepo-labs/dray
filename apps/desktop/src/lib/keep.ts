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

/// `record` with `key` set: the same object where it already says so.
export const withEntry = <V>(record: Record<string, V>, key: string, value: V): Record<string, V> =>
  record[key] === value ? record : { ...record, [key]: value };

/// `next` with every value that did not move kept as `prev` had it.
export function keepValues<V extends object>(prev: Readonly<Record<string, V>>, next: Readonly<Record<string, V>>): Record<string, V> {
  return Object.fromEntries(Object.entries(next).map(([k, v]) => [k, keep(prev[k], v)]));
}
