import { useEffect, useRef, useState } from "react";

import { withChanged, withoutTask, withStatus, withTitle } from "@/lib/activeSide";
import { listen } from "@/lib/transport";
import type { SessionDeletedEvent, SessionIndexItem, SessionStatusEvent, SessionTitleEvent } from "@/types/events";

/// The active tasks, whichever side the sidebar shows. The app holds one side at
/// a time, and a bot's chat needs its tasks on both: while the settled side is
/// up this keeps the active one as last loaded, moved on by what the servers say.
export function useActiveSide(items: SessionIndexItem[], settledShown: boolean): SessionIndexItem[] {
  const kept = useRef<SessionIndexItem[]>([]);
  if (!settledShown) kept.current = items;
  const [, redraw] = useState(0);

  useEffect(() => {
    if (!settledShown) return;
    const follow = <T,>(event: string, move: (rows: SessionIndexItem[], payload: T) => SessionIndexItem[]) =>
      listen<T>(event, ({ payload }) => {
        const next = move(kept.current, payload);
        if (next === kept.current) return;
        kept.current = next;
        redraw((n) => n + 1);
      });
    const offs = [
      follow<SessionIndexItem>("session_created", withChanged),
      follow<SessionIndexItem>("session_changed", withChanged),
      follow<SessionStatusEvent>("session_status", withStatus),
      follow<SessionTitleEvent>("session_title", withTitle),
      follow<SessionDeletedEvent>("session_deleted", (rows, { sessionId }) => withoutTask(rows, sessionId)),
    ];
    return () => offs.forEach((off) => void off.then((un) => un()));
  }, [settledShown]);

  return kept.current;
}
