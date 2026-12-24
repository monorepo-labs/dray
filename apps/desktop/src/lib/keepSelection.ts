/// Where offset `at` of `before` sits in `after`, a later drawing of the same
/// text: a reply that grew, or its committed copy. `null` where `after` does
/// not hold what led up to it.
export function carryOffset(before: string, at: number, after: string): number | null {
  const from = after.indexOf(before.slice(0, at));
  return from < 0 ? null : from + at;
}
