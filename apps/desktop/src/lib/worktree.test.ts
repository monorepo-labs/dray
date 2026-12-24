import { describe, expect, it } from "vitest";

import { holdsWork, UNCHECKED, worktreeCost, worktreeNoticeDetail } from "@/lib/worktree";

const tree = (changedFiles: number, unpushedCommits: number, ignoredFiles = 0, submoduleCommits = 0) => ({
  exists: true,
  changedFiles,
  ignoredFiles,
  unpushedCommits,
  submoduleCommits,
  unchecked: false,
  lockedBy: null,
});

describe("worktreeCost", () => {
  it("says nothing about a tree holding nothing", () => {
    expect(worktreeCost(tree(0, 0))).toBeNull();
  });

  it("counts each kind on its own and joins them", () => {
    expect(worktreeCost(tree(2, 0))).toBe("2 uncommitted files");
    expect(worktreeCost(tree(0, 3))).toBe("3 commits on no other branch");
    expect(worktreeCost(tree(2, 3))).toBe(
      "2 uncommitted files and 3 commits on no other branch",
    );
  });

  it("reads as English at one of each", () => {
    expect(worktreeCost(tree(1, 1))).toBe("1 uncommitted file and 1 commit on no other branch");
  });
});

describe("what git keeps to itself", () => {
  it("names ignored files and submodule commits apart from the rest", () => {
    expect(worktreeCost(tree(1, 0, 1))).toBe("1 ignored file");
    expect(worktreeCost(tree(0, 2, 0, 2))).toBe("2 commits only in a submodule");
    expect(worktreeCost(tree(3, 3, 2, 1))).toBe(
      "1 uncommitted file, 2 ignored files, 2 commits on no other branch and 1 commit only in a submodule",
    );
  });

  // A remote server from before these counts sends neither.
  it("believes an older server's counts, not its zeros", () => {
    const older = (files: number, commits: number) => {
      const { ignoredFiles: _, submoduleCommits: __, unchecked: ___, ...rest } = tree(files, commits);
      return rest as ReturnType<typeof tree>;
    };
    expect(worktreeNoticeDetail(older(2, 1))).toContain("2 uncommitted files and 1 commit on no other branch");
    expect(holdsWork(older(0, 0))).toBe(true);
    expect(worktreeNoticeDetail(older(0, 0))).toContain("Couldn't check");
  });

  it("never calls a tree git couldn't read empty", () => {
    expect(holdsWork(tree(0, 0))).toBe(false);
    expect(holdsWork({ ...tree(0, 0), unchecked: true })).toBe(true);
    expect(worktreeNoticeDetail(UNCHECKED)).toBe("Couldn't check for unsaved work. The chat stays either way.");
  });
});

describe("worktreeNoticeDetail", () => {
  // The promise the card exists to make: settling deletes a directory, and the
  // conversation is the thing the reader is most afraid of losing. Dropping it
  // from either branch is what would make the card ignorable.
  it("promises the chat survives whether or not anything is lost", () => {
    expect(worktreeNoticeDetail(tree(0, 0))).toContain("the chat stays");
    expect(worktreeNoticeDetail(tree(1, 0))).toContain("The chat stays");
  });

  it("names what goes only when something would", () => {
    expect(worktreeNoticeDetail(tree(0, 0))).toContain("Nothing unsaved");
    expect(worktreeNoticeDetail(tree(2, 1))).toContain(
      "2 uncommitted files and 1 commit on no other branch",
    );
  });
});
