/// The trackers whose saved sign-in was refused by the last read, which the
/// page's dropdown marks. Known by asking alone, so it is held apart from
/// whether one is connected and forgotten with the app.
import { useSyncExternalStore } from "react";

import { channel } from "@/lib/channel";
import type { IssueTracker } from "@/types/events";

let refused: ReadonlySet<IssueTracker> = new Set();
const changed = channel<void>();

export function setRefused(tracker: IssueTracker, is: boolean): void {
  if (refused.has(tracker) === is) return;
  const next = new Set(refused);
  if (is) next.add(tracker);
  else next.delete(tracker);
  refused = next;
  changed.emit();
}

export function useRefusedTrackers(): ReadonlySet<IssueTracker> {
  return useSyncExternalStore(changed.subscribe, () => refused);
}
