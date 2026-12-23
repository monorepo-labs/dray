import { useEffect, useSyncExternalStore } from "react";

import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { channel } from "@/lib/channel";
import { holidayNow } from "@/lib/holiday";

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

/// Read on the first render, and again as the window or the page comes back, so
/// an app left open picks the day up with no timer waiting for midnight.
function readDays(): boolean {
  if (days !== null) return days;
  days = holidayNow();
  window.addEventListener("focus", check);
  document.addEventListener("visibilitychange", check);
  return days;
}

const readMode = () => (on ??= readLocalStorage(MODE, true));

/// Whether today is a holiday day: the scene, its button and its switch exist.
/// `open` is whether the page showing them is up, and it looks again as it opens.
export function useHolidayDays(open = true): boolean {
  useEffect(() => {
    if (open) check();
  }, [open]);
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
