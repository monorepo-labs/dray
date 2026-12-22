import { qualify, type ServerId } from "@/lib/transport";
import { originalOf } from "@/lib/uploads";
import type { Attachment, QueuedMessage } from "@/types/events";

/// A prompt waiting on the running turn, and what its row draws. See
/// `QueuedPrompt`'s notes in useSessions.ts.
type Row = { message: QueuedMessage; attachments: Attachment[] };

/// `server`'s queue as rows. One already drawn is kept as it is, attachments
/// included; `read` describes the files of the rest, by their paths over there.
export function queueRows(drawn: Row[], queued: QueuedMessage[], read: Attachment[], server: ServerId): Row[] {
  return queued.map(
    (m) =>
      drawn.find((q) => q.message.id === m.id) ?? {
        message: m,
        // Named as the file here where this app uploaded it, so a cancel sends
        // that file as it is by then: this read often outlasts the send's own
        // reply, whose attachments then find no row to land on. Any other is
        // qualified as the server's own copy, which `upload` passes through
        // rather than reading this Mac.
        attachments: read
          .filter((a) => m.attachmentPaths.includes(a.path))
          .map((a) => ({ ...a, path: originalOf(server, a.path) ?? qualify(a.path, server) })),
      },
  );
}
