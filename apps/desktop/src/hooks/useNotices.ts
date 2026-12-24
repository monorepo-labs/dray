import { useSyncExternalStore } from "react";

import { channel } from "@/lib/channel";

/// What the notice is about. It picks the action label and how long the card
/// stays: `completed` is news that will keep, while `asking` is an agent
/// standing still until the reader answers, so it is given twice as long to be
/// noticed.
///
/// `worktree` is the odd one and breaks two of this store's habits on purpose.
/// It is raised by the reader's own click rather than by something happening
/// off screen, and its button *destroys* rather than navigates — so it is the
/// one kind whose expiry is a real answer. Letting the bar run out means "keep
/// the worktree", which is why the card offers no way to say so: the safe
/// choice is what doing nothing already does.
///
/// `worktree-failed` is the correction, and it exists because the deletion no
/// longer waits: the dialog closes and the card says "Deleted" the moment the
/// click lands, so a failure arrives after the reader has been told it worked.
/// Nothing else can tell them otherwise — the error banner sits above a
/// composer a settled session does not draw.
///
/// `pr` is the only kind raised by something no session did. A turn ending, a
/// question asked and a tree settled are all this app's own doing; a pull
/// request turning green is CI reporting somewhere else, which is why it is the
/// one kind that fires whether or not the window has focus — the reader cannot
/// have seen it happen. `worktree-failed` fires regardless of focus too, for
/// the opposite reason: they have already seen the wrong answer. See `announce`
/// in [useSessions](./useSessions.ts) for the split the first three make.
export type NoticeKind =
  | "completed"
  | "asking"
  | "worktree"
  | "pr"
  | "worktree-failed"
  | "issue-failed"
  // ⌘S emptied the composer, so this says where the text went. Its subject is
  // the draft's id, not a session.
  | "draft-saved";

/// How long each kind stays on screen. Read by the card to time its own progress
/// bar, which is also what dismisses it — see [NoticeStack](../components/NoticeStack.tsx).
///
/// `worktree` takes the longer window for `asking`'s reason turned around: the
/// reader is being asked to decide something irreversible they did not go
/// looking for, and ten seconds is not long enough to read a cost and weigh it.
export const NOTICE_TTL_MS: Record<NoticeKind, number> = {
  completed: 10_000,
  asking: 15_000,
  worktree: 15_000,
  // News that will keep, like a finished turn: the pull request stays ready,
  // and the card is a shortcut to it rather than the only way to find it.
  pr: 10_000,
  // The long window for `worktree`'s reason once more: this one carries git's
  // own sentence, which is the only thing naming why the removal was refused,
  // and a reason nobody had time to read is a reason nobody was given.
  "worktree-failed": 15_000,
  // Linear's own sentence, for the same reason — and this card answers a menu
  // the reader clicked expecting it to just work, so it has to survive the
  // moment they spend looking somewhere else.
  "issue-failed": 15_000,
  // Confirms a key the reader just pressed, with the row already in the sidebar.
  "draft-saved": 4_000,
};

/// One in-app notice — something happened in a session the reader was not
/// looking at. A window in the background gets a desktop notification instead
/// and no notice at all, so nothing here has to survive being unseen.
export type Notice = {
  /// What it reports on. With `kind`, its identity — a second event of the same
  /// kind replaces the first rather than stacking a duplicate row.
  ///
  /// A session for every kind but `issue-failed`, which holds the issue's
  /// identifier. Widened rather than renamed: the field is the notice's
  /// *subject*, and the two vocabularies cannot be confused — a session id is a
  /// UUID and an identifier is `DRA-128`. Only the navigating kinds read it as
  /// a session, and `issue-failed` is deliberately not one of them.
  ///
  /// The session *alone* used to be the key, on the grounds that a session
  /// cannot both be blocked on a question and have finished its turn. That held
  /// for three kinds and stopped holding for `pr`: CI reports on its own
  /// schedule, so a pull request can turn ready while the agent that opened it
  /// is standing still waiting for permission, and one replacing the other
  /// dropped a signal the reader had no other card for.
  sessionId: string;
  kind: NoticeKind;
  /// The whole of the card's text: "Needs permission", "Done". It
  /// deliberately does not name the session or the project — the reader has one
  /// window and the sidebar rail is already marking the row, so repeating the
  /// title here spends the card's width saying what the next glance says anyway.
  ///
  /// The `worktree` card states its *action* here — "Delete worktree?" — which
  /// is the same rule read the other way: it is the one thing the reader has to
  /// know, and a card whose first line was a task title would make them read to
  /// the end to find out what it wanted.
  label: string;
  /// A second line, which only the two worktree cards carry. The others are a
  /// verb the reader acts on immediately; one of these is a decision and the
  /// other is a refusal, and the facts each turns on have to be on the card
  /// rather than a click away.
  detail?: string;
  /// What the notice is about, drawn muted beside the label rather than under
  /// it. Two lines of heading for a card this size read as two separate things
  /// to deal with; on one line the eye takes the action first and the subject
  /// as the qualifier it is. Only the two worktree cards have one.
  subject?: string;
  /// Acted on already, and saying so for a moment before it goes. A card with
  /// this no longer answers to the shortcuts.
  done?: boolean;
};

/// Notices, oldest first.
///
/// Module-level for the same reason `useDraft` is: the two ends are far apart.
/// `useSessions` pushes from inside a Tauri event listener and `App` renders the
/// stack, so threading a setter between them would put toast plumbing through
/// the session hook's return.
///
/// No timers live here. Each card's countdown *is* its progress bar, and the
/// `animationend` of that bar is what calls `dismissNotice` — so pausing the
/// animation on hover pauses the dismissal too, with no second clock to keep in
/// step. It also means a card cannot expire while the window is occluded and the
/// animation is throttled, which is the behaviour we want anyway.
let notices: Notice[] = [];
const { emit, subscribe } = channel<void>();

/// A card's identity, and its React key: the session it is about and what it
/// says about it.
export function noticeKey(notice: Notice): string {
  return `${notice.sessionId}:${notice.kind}`;
}

/// The stack as it stands. What `useSyncExternalStore` reads, so the array
/// identity is the subscription's change signal and must not be rebuilt on
/// read.
export function getNotices(): Notice[] {
  return notices;
}

/// Raise a notice, replacing any this session already had of the same kind.
/// A refused delete also takes down the card still saying "Deleted".
export function pushNotice(notice: Notice) {
  const { sessionId, kind } = notice;
  const replaced = (n: Notice) =>
    n.sessionId === sessionId && (n.kind === kind || (kind === "worktree-failed" && n.kind === "worktree"));
  notices = [...notices.filter((n) => !replaced(n)), notice];
  emit();
}

/// Marks a card as acted on. Kept on the card itself, so one raised again for
/// the same session starts over.
export function markNoticeDone(sessionId: string, kind: NoticeKind) {
  notices = notices.map((n) => (n.sessionId === sessionId && n.kind === kind ? { ...n, done: true } : n));
  emit();
}

/// Retire a notice — its bar ran out, the reader dismissed it or acted on it, or
/// the request it pointed at was answered.
///
/// `kind` narrows it to one card, or to a set of them. Left off, every card for
/// the session goes.
export function dismissNotice(sessionId: string, kind?: NoticeKind | NoticeKind[]) {
  const kinds = kind === undefined ? null : Array.isArray(kind) ? kind : [kind];
  const gone = (n: Notice) => n.sessionId === sessionId && (!kinds || kinds.includes(n.kind));
  if (!notices.some(gone)) return;
  notices = notices.filter((n) => !gone(n));
  emit();
}

/// What opening a session answers: the completion is read, and a pending
/// request is now on screen next to the transcript that explains it.
///
/// `pr` is deliberately absent, because nothing *answers* it. Every other kind
/// reports something about the session itself, which opening it settles; a pull
/// request being ready is true whether or not the reader is looking at the
/// session, and stays true after they look away. That card runs its own
/// countdown out and goes. See [usePrReady](./usePrReady.ts).
///
/// `worktree-failed` is answered because the nearest thing to a cure is in the
/// session: the step that clears the index entry is the last one, so a cleanup
/// that stopped anywhere left the settled bar carrying the button that runs the
/// rest, and opening the session is what puts it on screen.
///
/// Spelled out rather than written as "everything but `pr`", so a kind added
/// later has to be placed here on purpose instead of inheriting a default that
/// may not suit it.
export const ANSWERED_BY_OPENING: NoticeKind[] = [
  "completed",
  "asking",
  "worktree",
  "worktree-failed",
];

/// The live notice stack.
export function useNotices(): Notice[] {
  return useSyncExternalStore(subscribe, getNotices, getNotices);
}
