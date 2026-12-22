import { useCallback, useSyncExternalStore } from "react";
import { invoke } from "@/lib/transport";
import { pickPaths } from "@/lib/filePicker";

import { channel } from "@/lib/channel";
import { forget } from "@/lib/uploads";
import type { Attachment } from "@/types/events";

/// What is pinned to the composer but not yet sent, keyed by the session it was
/// attached to. `null` is the new task's own key, exactly as in `useDraft` — and
/// for the same reason: `AppShell` moves the footer when it is centered, so
/// crossing from the empty state into a session unmounts `ChatInput` and mounts
/// a fresh one. Anything held in component state would be lost on that switch.
///
/// Module-level also because there are two writers in two places. The `+` button
/// lives in `ComposerToolbar`, which is passed to `ChatInput` as an opaque
/// `ReactNode`, so the two cannot pass props to each other — they share this
/// instead, and neither has to know the other exists.
///
/// Not persisted: an attachment is part of a sentence you were in the middle of,
/// and the file it points at may not survive a restart either.
const bySession = new Map<string | null, Attachment[]>();
const { emit, subscribe } = channel<void>();

// One frozen array for every empty key. `useSyncExternalStore` re-renders on any
// snapshot that isn't reference-equal to the last, so minting `[]` per read
// would loop forever.
const EMPTY: Attachment[] = [];

/// What a tray holds right now, for a reader outside render.
export const readAttachments = (sessionId: string | null): Attachment[] => bySession.get(sessionId) ?? EMPTY;

function write(sessionId: string | null, next: Attachment[]) {
  if (next.length) bySession.set(sessionId, next);
  else bySession.delete(sessionId);
  emit();
}

/// Describes each path in the backend and pins the ones that can be attached.
/// Deduped on path, so dropping the same screenshot twice pins one. One already
/// pinned is described again in place, since it may have been edited since.
///
/// Every upload of these files is forgotten here, whatever tray, draft or
/// deleted session left it behind, so a server is always sent the file as it is
/// now. Not judged by size or date, which an edit can leave as they were.
///
/// Answers whether any of `paths` is pinned afterwards, counting one already in
/// the tray — a folder alone pins nothing, and a paste must then fall back to
/// its text rather than vanish.
export async function addAttachmentPaths(
  sessionId: string | null,
  paths: string[],
): Promise<boolean> {
  if (!paths.length) return false;
  const described = await invoke<Attachment[]>("read_attachments", { paths });
  const added = new Map(described.map((a) => [a.path, a]));

  // Read after the await, or a drop landing during it would be lost.
  const now = bySession.get(sessionId) ?? EMPTY;
  if (added.size) {
    const pinned = new Set(now.map((a) => a.path));
    write(sessionId, [
      ...now.map((a) => added.get(a.path) ?? a),
      ...[...added.values()].filter((a) => !pinned.has(a.path)),
    ]);
    // After the write, so a tray on screen restarts with the size just read.
    forget([...added.keys()]);
  }
  return added.size > 0 || now.some((a) => paths.includes(a.path));
}

/// Pins what the clipboard holds as files — copied files, or an image the
/// backend writes out — and answers whether it did, so the composer pastes the
/// text only where nothing was pinned. A failed read falls back to the text.
export async function pasteAttachments(sessionId: string | null): Promise<boolean> {
  const paths = await invoke<string[]>("paste_attachments").catch(() => []);
  if (!paths.length) return false;

  return addAttachmentPaths(sessionId, paths).catch(() => false);
}

/// Opens the system file picker and pins whatever comes back. Resolves to
/// nothing when the user cancels.
export async function pickAttachments(sessionId: string | null) {
  const picked = await pickPaths({ multiple: true, title: "Attach files" });
  if (!picked.length) return;

  await addAttachmentPaths(sessionId, picked);
}

export function removeAttachment(sessionId: string | null, path: string) {
  const current = bySession.get(sessionId);
  if (!current) return;

  write(
    sessionId,
    current.filter((a) => a.path !== path),
  );
}

export function clearAttachments(sessionId: string | null) {
  if (!bySession.has(sessionId)) return;
  write(sessionId, EMPTY);
}

/// One session's pending attachments. Read-only — every mutation is a
/// module-level function above, so a caller that only writes (the toolbar's `+`)
/// takes no subscription and re-renders for nothing.
export function useAttachments(sessionId: string | null): Attachment[] {
  const getSnapshot = useCallback(() => bySession.get(sessionId) ?? EMPTY, [sessionId]);

  return useSyncExternalStore(subscribe, getSnapshot);
}

/// Pins attachments already described — what a cancelled prompt hands back.
/// Synchronous, unlike `addAttachmentPaths`, since these need no describing.
/// Appended and deduped like a drop, because whatever is pinned now is the
/// user's too.
export function restoreAttachments(sessionId: string | null, attachments: Attachment[]) {
  if (!attachments.length) return;

  const current = bySession.get(sessionId) ?? EMPTY;
  const fresh = attachments.filter((a) => !current.some((b) => b.path === a.path));
  if (!fresh.length) return;

  write(sessionId, [...current, ...fresh]);
}
