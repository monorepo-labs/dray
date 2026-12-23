import { readLocalStorage } from "@/hooks/useLocalStorage";

type Day = { month: number; day: number };

/// The holiday days, both included, in the reader's own time zone. The last
/// may fall before the first in the calendar: the days then run over new year.
export const FIRST_DAY: Day = { month: 12, day: 24 };
export const LAST_DAY: Day = { month: 1, day: 3 };

const order = ({ month, day }: Day) => month * 100 + day;

/// Whether `now` falls on a day from `first` through `last`.
export function inDays(now: Date, first: Day = FIRST_DAY, last: Day = LAST_DAY): boolean {
  const today = order({ month: now.getMonth() + 1, day: now.getDate() });
  const [from, to] = [order(first), order(last)];
  return from <= to ? today >= from && today <= to : today >= from || today <= to;
}

/// Milliseconds until the next local midnight, across a clock change too.
export function untilTomorrow(now: Date): number {
  return new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime() - now.getTime();
}

/// Whether holiday mode is offered now. A dev build can pretend it is, with
/// `VITE_DRAY_HOLIDAY=1` (or `moves`, or `still`) or `dray.pretendHoliday` set to `true` in
/// localStorage; Vite folds `DEV` to false in a release, so neither ships.
export function holidayNow(now = new Date()): boolean {
  if (
    import.meta.env.DEV &&
    (import.meta.env.VITE_DRAY_HOLIDAY || readLocalStorage("dray.pretendHoliday", false))
  )
    return true;
  return inDays(now);
}
