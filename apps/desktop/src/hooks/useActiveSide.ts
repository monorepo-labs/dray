import { useCallback, useRef, useState } from "react";

import type { SessionIndexItem } from "@/types/events";

/// The active tasks, whichever side the sidebar shows, and how to change them.
/// The app reads one side at a time, and a bot's chat needs its tasks on both:
/// while the settled side is up this keeps the active one as last read, and
/// every write to a row goes through `move` as well as to the list on screen.
export function useActiveSide(items: SessionIndexItem[], settledShown: boolean) {
  const kept = useRef<SessionIndexItem[]>([]);
  if (!settledShown) kept.current = items;
  const settled = useRef(settledShown);
  settled.current = settledShown;
  const [, redraw] = useState(0);

  const move = useCallback((change: (rows: SessionIndexItem[]) => SessionIndexItem[]) => {
    // On the active side the list on screen is this one, and takes the write itself.
    if (!settled.current) return;
    const next = change(kept.current);
    if (next === kept.current) return;
    kept.current = next;
    redraw((n) => n + 1);
  }, []);

  return [kept.current, move] as const;
}
