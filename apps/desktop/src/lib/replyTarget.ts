import { useSyncExternalStore } from "react";

import type { ReplyRef } from "@/types/events";

/// What each session's composer is replying to, set by a Reply button and
/// sent with the next message. Per session, as the draft is, and not
/// persisted: a reply is a moment's intent, not text worth keeping.
const targets = new Map<string, ReplyRef>();
const listeners = new Set<() => void>();
const changed = () => listeners.forEach((l) => l());

/// Puts `reply` in `sessionId`'s composer, replacing any earlier one.
export function setReply(sessionId: string, reply: ReplyRef) {
  targets.set(sessionId, reply);
  changed();
}

export function clearReply(sessionId: string | null | undefined) {
  if (sessionId && targets.delete(sessionId)) changed();
}

/// For the send path, outside React.
export const readReply = (sessionId: string | null | undefined): ReplyRef | null =>
  (sessionId && targets.get(sessionId)) || null;

export function useReply(sessionId: string | null | undefined): ReplyRef | null {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => readReply(sessionId),
  );
}
