import { invoke, serverOfSession } from "@/lib/transport";

/// Tells a chat's server its reader is typing, so Dray Cloud never pauses the
/// machine under a half-written prompt (#1800). The server holds each note
/// 30s (`TYPING_LEASE` in idle.rs); this renews it at most every 15s, so a
/// burst of keys is one call and a pause to think stays inside the lease.
export const RENEW_MS = 15_000;

const said = new Map<string, number>();

/// Whether `sessionId` is due a note at `now`, and records it if so.
export function typingDue(last: Map<string, number>, sessionId: string, now: number): boolean {
  const at = last.get(sessionId);
  if (at !== undefined && now - at < RENEW_MS) return false;
  last.set(sessionId, now);
  return true;
}

/// One keystroke into a chat's composer. The new-task composer has no chat
/// and no machine yet, so it says nothing. A server from before `note_typing`
/// answers `unknown command`, which nothing needs to read.
export function noteTyping(sessionId: string | null) {
  if (!sessionId || !typingDue(said, sessionId, Date.now())) return;
  void invoke("note_typing", { sessionId }, serverOfSession(sessionId)).catch(() => {});
}
