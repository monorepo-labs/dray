import { useCallback, useSyncExternalStore } from "react";

import { channel } from "@/lib/channel";

/// Unsent composer text, keyed by the session it was typed into. `null` is the
/// new-task composer's own key, which a session UUID can never collide with.
///
/// Module-level rather than a ref, because the composer does not survive the
/// trip: `AppShell` renders the footer in a different position when it is
/// centered, so going from the empty state to a session unmounts `ChatInput`
/// and mounts a fresh one. A ref would lose the draft on exactly the switch the
/// user is most likely to make.
///
/// Module-level *also* because there are now two writers in two places, exactly
/// as in `useAttachments`: the textarea is in `ChatInput`, and the mic button
/// is in `ComposerToolbar`, which reaches `ChatInput` as an opaque `ReactNode`.
/// A transcript has to land in the draft without those two sharing props.
///
/// Deliberately not persisted. A draft is what you were in the middle of
/// saying, and an app restart is long enough that restoring it a week later
/// would read as the composer having text in it for no reason.
const drafts = new Map<string | null, string>();
const changed = channel<void>();

/// Hears every write to any composer's text. An open draft's autosave follows
/// the text through this, so `App` is not re-rendered on every keystroke.
export const onDraftWrite = changed.subscribe;

/// Sets a session's draft outright. Exported for tests and for `appendToDraft`;
/// the composer reaches it through the setter [`useDraft`] returns.
export function writeDraft(sessionId: string | null, next: string) {
  // An empty draft is the absence of one. Dropping the key keeps the map to
  // sessions actually holding text, so a long-lived process doesn't accumulate
  // an entry per session ever opened.
  if (next) drafts.set(sessionId, next);
  else drafts.delete(sessionId);

  changed.emit();
}

/// A session's draft without subscribing to it. For tests and for callers that
/// need the current text at a moment rather than across renders.
export function readDraft(sessionId: string | null): string {
  return drafts.get(sessionId) ?? "";
}

/// Adds dictated text to the end of a session's draft.
///
/// Appends rather than replaces, and separated by a space, so speaking twice
/// builds one prompt and speaking after typing continues the sentence rather
/// than eating it. The join is skipped where the draft already ends in
/// whitespace, or a second dictation lands two spaces in.
export function appendToDraft(sessionId: string | null, text: string) {
  const trimmed = text.trim();
  if (!trimmed) return;

  const current = readDraft(sessionId);
  const join = !current || /\s$/.test(current) ? "" : " ";

  writeDraft(sessionId, current + join + trimmed);
}

/// A recording read again: its new words take the old ones' place, the last
/// place they appear, or follow the draft where the reader edited them away.
export function replaceInDraft(sessionId: string | null, old: string, next: string) {
  const current = readDraft(sessionId);
  const at = old ? current.lastIndexOf(old) : -1;
  if (at < 0) return appendToDraft(sessionId, next);
  writeDraft(sessionId, current.slice(0, at) + next.trim() + current.slice(at + old.length));
}

/// Whether a session's draft holds anything, without subscribing to what it
/// holds.
///
/// A keystroke changes the string on every press, where this answer changes
/// twice in a whole prompt — so a consumer that only asks "is the box empty"
/// is not re-rendered by typing. `SplitView` is one, and it holds every
/// mounted transcript, none of which are memoized.
export function useHasDraft(sessionId: string | null): boolean {
  // Safe against `useSyncExternalStore`'s reference check for `useDraft`'s own
  // reason, one type over: equal booleans compare equal.
  return useSyncExternalStore(changed.subscribe, () => readDraft(sessionId).length > 0);
}

/// The composer's text for one session, kept apart from every other session's.
///
/// Switching sessions must not carry a half-typed prompt across, and coming
/// back must find it where it was left. Writes go straight to the store as they
/// happen, so neither a switch nor an unmount needs to stash anything on its way
/// out — the map is already current, and the mount on the other side seeds
/// itself from it.
export function useDraft(sessionId: string | null) {
  const message = useSyncExternalStore(
    changed.subscribe,
    // Reads the map on every render rather than holding a copy, so a write from
    // the mic button is seen by the textarea without the two being connected.
    // Safe against `useSyncExternalStore`'s reference check because the value is
    // a string: equal strings compare equal.
    () => readDraft(sessionId),
  );

  const setMessage = useCallback((next: string) => writeDraft(sessionId, next), [sessionId]);

  return [message, setMessage] as const;
}
