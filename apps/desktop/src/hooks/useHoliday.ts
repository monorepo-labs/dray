import { useSyncExternalStore } from "react";

import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { channel } from "@/lib/channel";
import { holidayNow, untilTomorrow } from "@/lib/holiday";

/// Holiday mode, held once: the snowflake on the page and the switch in
/// Settings are the same pick.
const MODE = "dray.holidayMode";

const changed = channel<void>();
let days: boolean | null = null;
let on: boolean | null = null;

function check() {
  const next = holidayNow();
  if (next === days) return;
  days = next;
  changed.emit();
}

/// Read on the first render and kept for the process, so an app left open
/// overnight picks the day up. A timer alone stops while the machine sleeps.
function readDays(): boolean {
  if (days !== null) return days;
  days = holidayNow();
  const nextDay = () =>
    setTimeout(() => {
      check();
      nextDay();
    }, untilTomorrow(new Date()));
  nextDay();
  window.addEventListener("focus", check);
  document.addEventListener("visibilitychange", check);
  return days;
}

const readMode = () => (on ??= readLocalStorage(MODE, true));

/// Whether today is a holiday day: the scene, its button and its switch exist.
export function useHolidayDays(): boolean {
  return useSyncExternalStore(changed.subscribe, readDays);
}

/// Whether the reader has holiday mode on. It is until they turn it off.
export function useHolidayMode(): boolean {
  return useSyncExternalStore(changed.subscribe, readMode);
}

export function setHolidayMode(next: boolean) {
  on = next;
  writeLocalStorage(MODE, next);
  changed.emit();
}
