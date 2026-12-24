import { restoreAttachments } from "@/hooks/useAttachments";
import { readDraft, writeDraft } from "@/hooks/useDraft";
import { readReply, setReply } from "@/lib/replyTarget";
import type { Attachment, ReplyRef } from "@/types/events";

/// What a send that failed leaves its composer to take back.
export type NotSent = { message: string; attachments: Attachment[]; replyTo: ReplyRef | null };

/// Puts words that did not go out back in the composer they were typed in,
/// under what has been typed there since. `null` is the New task composer.
export function giveBack(sessionId: string | null, { message, attachments, replyTo }: NotSent) {
  const there = readDraft(sessionId);
  const gap = sessionId === null ? "\n\n" : "\n";
  if (message) writeDraft(sessionId, there.trim() ? `${there}${gap}${message}` : message);
  restoreAttachments(sessionId, attachments);
  if (replyTo && sessionId && !readReply(sessionId)) setReply(sessionId, replyTo);
}
