import type { WorktreeDisposition } from "@/types/events";

/// Whether nobody could say what the tree holds. A server from before
/// `unchecked` answered 0 for ignored files and where git failed, so its zeros
/// prove nothing; what it did count is real.
export const isUnchecked = (disposition: WorktreeDisposition) =>
  (disposition.unchecked as boolean | undefined) ?? worktreeCost(disposition) === null;

/// Whether deleting the tree takes anything, or might.
export const holdsWork = (disposition: WorktreeDisposition) =>
  isUnchecked(disposition) || worktreeCost(disposition) !== null;

/// What a tree whose server never answered is drawn as.
export const UNCHECKED: WorktreeDisposition = {
  exists: true,
  changedFiles: 1,
  ignoredFiles: 0,
  unpushedCommits: 0,
  submoduleCommits: 0,
  unchecked: true,
  lockedBy: null,
};

/// Names what deleting a worktree would take, in the order it would be missed.
///
/// `null` for a tree holding nothing — which is also the signal that no warning
/// is owed. A settled session's empty worktree is the case this whole feature
/// exists for, and copy that hedged about it would make the common answer look
/// like the risky one.
///
/// Shared by the notice and the dialog so the two routes to the same deletion
/// cannot describe it differently. Commits are named "on no other branch"
/// rather than "unpushed": the count is of commits no other ref holds, so a
/// pushed *or* locally-merged branch reads as costing nothing.
///
/// Means nothing on an `unchecked` tree, whose counts are not real. A server
/// from before ignored files and submodules were counted sends neither.
export function worktreeCost({
  changedFiles,
  ignoredFiles = 0,
  unpushedCommits,
  submoduleCommits = 0,
}: WorktreeDisposition): string | null {
  const counted = (n: number, one: string, rest = "") => (n > 0 ? [`${n} ${one}${n === 1 ? "" : "s"}${rest}`] : []);
  const parts = [
    ...counted(changedFiles - ignoredFiles, "uncommitted file"),
    ...counted(ignoredFiles, "ignored file"),
    ...counted(unpushedCommits - submoduleCommits, "commit", " on no other branch"),
    ...counted(submoduleCommits, "commit", " only in a submodule"),
  ];
  const last = parts.pop();

  if (!last) return null;
  return parts.length > 0 ? `${parts.join(", ")} and ${last}` : last;
}

/// The line under "Delete worktree?" on the notice.
///
/// Both halves are load-bearing and they answer the two questions the card
/// raises at once. What survives is stated every time, in the same words,
/// because "delete" next to a conversation the reader wants to keep is the
/// fear that makes them ignore the card. What is lost is stated only when
/// there is something to lose, and named rather than counted vaguely — the
/// reader is deciding in fifteen seconds and "some changes" is not a decision
/// they can make.
export function worktreeNoticeDetail(disposition: WorktreeDisposition): string {
  if (isUnchecked(disposition)) return "Couldn't check for unsaved work. The chat stays either way.";
  const cost = worktreeCost(disposition);

  return cost
    ? `${cost} would go with it. The chat stays either way.`
    : `Nothing unsaved is in it, and the chat stays either way.`;
}
