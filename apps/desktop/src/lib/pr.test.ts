import { describe, expect, it } from "vitest";

import {
  cliFixCommand,
  cliOsOf,
  defaultMergeMethod,
  firstLine,
  isSettling,
  markDisagrees,
  marksGaveUp,
  marksRepo,
  marksRetryDelay,
  readyTransitions,
  sameMark,
  mergeReadiness,
  mergeVerdict,
  pickPrMark,
  prBadgeCount,
  prRepoSlug,
  prStatus,
  slugKey,
  slugOf,
  readyToAnnounce,
  readyToMerge,
  sessionBranch,
  stripBotMarkers,
  summarizeChecks,
  threadLabel,
} from "./pr";
import type { PrCheck, PrMark, PullRequest } from "@/types/events";

function pr(over: Partial<PullRequest> = {}): PullRequest {
  return {
    number: 1,
    title: "t",
    url: "u",
    state: "OPEN",
    isDraft: false,
    author: "a",
    baseRefName: "main",
    headRefName: "feature",
    headRefExists: true,
    isCrossRepository: false,
    mergeable: "MERGEABLE",
    mergeStateStatus: "CLEAN",
    reviewDecision: null,
    checks: [],
    comments: [],
    additions: 0,
    deletions: 0,
    changedFiles: 0,
    updatedAt: "",
    ...over,
  };
}

const check = (state: PrCheck["state"]): PrCheck => ({
  name: "c",
  state,
  url: null,
  workflow: null,
  avatar: null,
});

describe("prRepoSlug", () => {
  it("names a github.com repo as owner/name and any other host in full", () => {
    expect(prRepoSlug("https://github.com/acme/app/pull/7")).toBe("acme/app");
    expect(prRepoSlug("https://git.corp.example/acme/app/pull/7")).toBe("git.corp.example/acme/app");
  });

  it("names a GitLab merge request's project as its whole key, nested groups and all", () => {
    const url = "https://GitLab.example.com/acme/platform/app/-/merge_requests/1732";
    expect(prRepoSlug(url)).toBe("gitlab:gitlab.example.com/acme/platform/app");
    expect(slugKey(prRepoSlug(url)!)).toBe("gitlab:gitlab.example.com/acme/platform/app");
    expect(slugOf("gitlab:gitlab.example.com/acme/app")).toBe("gitlab:gitlab.example.com/acme/app");
    expect(slugKey("acme/app")).toBe("github:acme/app");
    expect(slugOf("github:acme/app")).toBe("acme/app");
    expect(slugOf("/home/me/app")).toBeNull();
  });

  it("names nothing for a URL that is no pull request", () => {
    expect(prRepoSlug("https://github.com/acme/app/issues/7")).toBeUndefined();
    expect(prRepoSlug("https://gitlab.example.com/acme/app/-/issues/7")).toBeUndefined();
    expect(prRepoSlug(undefined)).toBeUndefined();
  });
});

describe("sessionBranch", () => {
  it("names a worktree session with no record yet the way the CLI does", () => {
    expect(sessionBranch({ branch: null, worktreeName: "calm-owl" })).toBe("worktree-calm-owl");
  });

  // The index records the tree's branch, which for a tree made on a pull
  // request's head is not `worktree-<name>`.
  it("reads a worktree session's branch off the record", () => {
    expect(sessionBranch({ branch: "worktree-calm-owl", worktreeName: "calm-owl" })).toBe("worktree-calm-owl");
    expect(sessionBranch({ branch: "fix/thing", worktreeName: "pr-7" })).toBe("fix/thing");
    expect(sessionBranch({ branch: "fix/thing", worktreeName: "pr-7" }, "other")).toBe("other");
  });

  it("uses the checked-out branch otherwise", () => {
    expect(sessionBranch({ branch: "feature", worktreeName: null })).toBe("feature");
    expect(sessionBranch({ branch: null, worktreeName: null })).toBeNull();
  });

  // A settled session whose worktree was deleted keeps the branch its work is
  // on and loses only the name of the directory it ran in. The PR outlives
  // both, so the tab has to survive the tidy-up.
  it("keeps naming the PR's branch after the worktree is deleted", () => {
    expect(sessionBranch({ branch: "worktree-calm-owl", worktreeName: null })).toBe(
      "worktree-calm-owl",
    );
  });

  // The name rebuilt from the index is a guess made at creation. Anything that
  // checks out another branch inside the tree leaves it describing a branch the
  // session is no longer on, and the PR tab hid itself over it.
  it("lets git's own reading of HEAD outrank the guess", () => {
    expect(
      sessionBranch({ branch: "worktree-calm-owl", worktreeName: "calm-owl" }, "fix/thing"),
    ).toBe("fix/thing");
    expect(sessionBranch({ branch: "feature", worktreeName: null }, "fix/thing")).toBe(
      "fix/thing",
    );
  });

  // `git push origin HEAD:my-fix` leaves the tree on its own branch, and the
  // server records `my-fix` for its PR (#1838).
  it("lets the recorded push branch outrank a tree still on its own branch", () => {
    expect(sessionBranch({ branch: "my-fix", worktreeName: "calm-owl" }, "worktree-calm-owl")).toBe("my-fix");
    expect(sessionBranch({ branch: "my-fix", worktreeName: "calm-owl" }, "fix/thing")).toBe("fix/thing");
  });

  // The relocated session runs in the project root, so HEAD there is whatever
  // that shared checkout happens to be on — `main`, most of the time. Reading
  // it took the PR tab away the moment a tree was settled.
  it("ignores the shared checkout's HEAD once the worktree is gone", () => {
    expect(
      sessionBranch(
        { branch: "worktree-calm-owl", worktreeName: null, worktreeRemoved: true },
        "main",
      ),
    ).toBe("worktree-calm-owl");
  });

  // A sandbox task branched in its checkout reads HEAD while live, and once
  // settled leaves that checkout to the next task's branch.
  it("believes a settled in-place task's record over the checkout's HEAD", () => {
    const task = { branch: "worktree-calm-owl", worktreeName: null, inPlace: true };
    expect(sessionBranch({ ...task, archived: false }, "my-fix")).toBe("my-fix");
    expect(sessionBranch({ ...task, archived: true }, "worktree-next-task")).toBe("worktree-calm-owl");
  });

  // The read is per-session and lands a frame late, and a non-repo has no
  // branch at all — so both fall back rather than drawing nothing.
  it("falls back while there is no reading to use", () => {
    expect(sessionBranch({ branch: "worktree-calm-owl", worktreeName: "calm-owl" }, null)).toBe(
      "worktree-calm-owl",
    );
    expect(sessionBranch({ branch: null, worktreeName: "calm-owl" }, null)).toBe("worktree-calm-owl");
    expect(sessionBranch({ branch: "feature", worktreeName: null }, undefined)).toBe(
      "feature",
    );
  });
});

describe("mergeReadiness", () => {
  it("reads a clean open PR as ready", () => {
    expect(mergeReadiness(pr()).tone).toBe("ready");
  });

  // The ordering rule: a conflict has to outrank everything, since every other
  // answer here reads as "you may merge".
  it("puts a conflict above every other state", () => {
    expect(mergeReadiness(pr({ mergeable: "CONFLICTING" })).tone).toBe("conflict");
    expect(mergeReadiness(pr({ mergeStateStatus: "DIRTY" })).tone).toBe("conflict");
    expect(mergeReadiness(pr({ mergeable: "CONFLICTING", isDraft: true })).tone).toBe("conflict");
  });

  it("does not call an unresolved mergeability ready", () => {
    expect(mergeReadiness(pr({ mergeable: "UNKNOWN" })).tone).toBe("pending");
  });

  // The two fields settle separately, so `mergeable` coming back `MERGEABLE`
  // says nothing about this one. Left to the switch's default arm it read as
  // ready, which puts a merge button under a PR that cannot take one.
  it("does not call an unresolved merge state ready either", () => {
    expect(mergeReadiness(pr({ mergeStateStatus: "UNKNOWN" })).tone).toBe("pending");
  });

  // The arm everything unnamed falls through to, and the only two words that
  // belong there.
  it("reads a clean tree with hooks to run as ready", () => {
    expect(mergeReadiness(pr({ mergeStateStatus: "HAS_HOOKS" })).tone).toBe("ready");
    expect(mergeReadiness(pr({ mergeStateStatus: "CLEAN" })).tone).toBe("ready");
  });

  it("reports a closed or merged PR from its state, not its merge status", () => {
    expect(mergeReadiness(pr({ state: "MERGED", mergeStateStatus: "UNKNOWN" })).label).toBe(
      "Merged",
    );
    expect(mergeReadiness(pr({ state: "CLOSED" })).tone).toBe("neutral");
  });

  it("names why a blocked PR is blocked", () => {
    const blocked = pr({ mergeStateStatus: "BLOCKED", reviewDecision: "CHANGES_REQUESTED" });
    expect(mergeReadiness(blocked).detail).toBe("Changes were requested.");
  });

  it("distinguishes behind-base from blocked", () => {
    expect(mergeReadiness(pr({ mergeStateStatus: "BEHIND" })).label).toBe("Behind main");
  });

  // GitHub answers `UNSTABLE` for a check still going as for one that failed,
  // and `CLEAN` over one it does not require.
  it("says checks are running while they are, whatever GitHub calls it", () => {
    for (const mergeStateStatus of ["UNSTABLE", "CLEAN"] as const) {
      const running = mergeReadiness(pr({ mergeStateStatus, checks: [check("success"), check("pending")] }));
      expect(running.label).toBe("Checks running");
      expect(running.detail).not.toContain("red");
    }
    const both = mergeReadiness(pr({ mergeStateStatus: "UNSTABLE", checks: [check("failure"), check("pending")] }));
    expect(both.label).toBe("Checks not passing");
    expect(both.detail).toContain("still running");
  });

  it("keeps a real blocker over running checks", () => {
    const checks = [check("pending")];
    expect(mergeReadiness(pr({ mergeStateStatus: "BEHIND", checks })).label).toBe("Behind main");
    expect(mergeReadiness(pr({ mergeable: "CONFLICTING", checks })).tone).toBe("conflict");
  });
});

describe("readyToMerge", () => {
  const mark = (over: Partial<PrMark> = {}): PrMark => ({
    number: 1,
    url: "",
    headRefName: "feat/x",
    isDraft: false,
    state: "OPEN",
    checksState: "CLEAR",
    mergeable: "MERGEABLE",
    mergeStateStatus: "CLEAN",
    reviewDecision: null,
    ...over,
  });

  // The whole point of the split: a sidebar mark carries four of the panel's
  // fields and is judged by the same ordered rule, so the notice and the
  // panel's own line can never disagree about whether something can land.
  it("answers for a sidebar mark and for a full pull request alike", () => {
    expect(readyToMerge(mark())).toBe(true);
    expect(readyToMerge(pr())).toBe(true);
    expect(mergeReadiness(pr()).tone).toBe("ready");
  });

  it("is false for everything standing in the way", () => {
    expect(readyToMerge(mark({ isDraft: true }))).toBe(false);
    expect(readyToMerge(mark({ mergeable: "CONFLICTING" }))).toBe(false);
    expect(readyToMerge(mark({ mergeStateStatus: "BLOCKED" }))).toBe(false);
    expect(readyToMerge(mark({ mergeStateStatus: "BEHIND" }))).toBe(false);
    expect(readyToMerge(mark({ mergeStateStatus: "UNSTABLE" }))).toBe(false);
  });

  // `isDraft` is a stored fact, not one GitHub recomputes, so an `UNKNOWN`
  // window cannot unsettle it. Read as null it would hold a draft at whatever
  // it last said — a ready PR drafted while the base moved kept its `true`, and
  // going ready again inside the same window then announced nothing.
  it("reads a draft as a plain no even while mergeability is unknown", () => {
    expect(readyToMerge(mark({ isDraft: true, mergeable: "UNKNOWN" }))).toBe(false);
    expect(readyToMerge(mark({ isDraft: true, mergeStateStatus: "UNKNOWN" }))).toBe(false);
    // A drafted conflict still says conflict — the order above drafts holds.
    expect(mergeVerdict(mark({ isDraft: true, mergeable: "CONFLICTING" }))).toBe("conflict");
  });

  // Not a no, and told apart from one so that `readyTransitions` can hold the
  // previous reading instead of recording a PR as having stopped being ready.
  // Every caller that wants a yes-or-no still reads this as a no.
  it("answers null where GitHub has not worked it out", () => {
    // The marks query asks these on its open half alone, so an open mark
    // carrying a null is one whose answer has not arrived.
    expect(readyToMerge(mark({ mergeable: null }))).toBe(null);
    expect(readyToMerge(mark({ mergeStateStatus: null }))).toBe(null);
    // GitHub's own two ways of not knowing. `mergeable` lands there on the
    // first read of a fresh PR and on every open PR in a project whose base has
    // just moved; `mergeStateStatus` can be there while `mergeable` has already
    // settled, which is the case that fired a notification sound for a PR that
    // could not be merged.
    expect(readyToMerge(mark({ mergeable: "UNKNOWN" }))).toBe(null);
    expect(readyToMerge(mark({ mergeStateStatus: "UNKNOWN" }))).toBe(null);
  });

  // A merged mark carries nulls in both fields, and answering `null` for it
  // would be the fix eating itself: the previous reading would then stand, so a
  // pull request that was ready right up to the merge would be held at ready
  // forever. `state` is read before either field for exactly this.
  it("reads a merged pull request as a plain no, never as not knowing", () => {
    expect(readyToMerge(mark({ state: "MERGED", mergeable: null, mergeStateStatus: null }))).toBe(
      false,
    );
  });
});

describe("readyToAnnounce", () => {
  const state = { state: "OPEN", isDraft: false, mergeable: "MERGEABLE", mergeStateStatus: "CLEAN", reviewDecision: null } as const;

  it("waits for checks GitHub does not", () => {
    expect(readyToAnnounce({ ...state, checksState: "RUNNING" })).toBe(false);
    expect(readyToAnnounce({ ...state, checksState: "CLEAR" })).toBe(true);
    // Not knowing stays not knowing, or a recompute reads as a change.
    expect(readyToAnnounce({ ...state, mergeable: "UNKNOWN", checksState: "RUNNING" })).toBe(null);
  });
});

describe("readyTransitions", () => {
  // Launching onto a sidebar of work that landed last week must not open a card
  // for every row of it. The app cannot tell that from a PR that turned green a
  // second ago, so the first sighting is only ever recorded.
  it("records a first sighting without announcing it", () => {
    const { next, became } = readyTransitions(new Map(), [
      ["a", true],
      ["b", false],
    ]);
    expect(became).toEqual([]);
    expect(next.get("a")).toBe(true);
    expect(next.get("b")).toBe(false);
  });

  it("announces the change out of not-ready, once", () => {
    const first = readyTransitions(new Map([["a", false]]), [["a", true]]);
    expect(first.became).toEqual(["a"]);

    // The same answer again is not news.
    expect(readyTransitions(first.next, [["a", true]]).became).toEqual([]);
  });

  // A check re-runs, goes red and comes back green: that is a pull request
  // becoming ready again, and saying so is right.
  it("announces again after it stops being ready", () => {
    const ready = readyTransitions(new Map([["a", false]]), [["a", true]]);
    const broke = readyTransitions(ready.next, [["a", false]]);
    expect(broke.became).toEqual([]);
    expect(readyTransitions(broke.next, [["a", true]]).became).toEqual(["a"]);
  });

  // Archived, filtered away, or its repo's read simply not landed. Forgetting
  // is the safe direction: it costs an announcement that was never made, where
  // remembering the `false` would raise one for a PR that had been ready the
  // whole time the row was off screen.
  it("forgets a session it stops being told about", () => {
    const seeded = readyTransitions(new Map([["a", false]]), [["a", false]]);
    const away = readyTransitions(seeded.next, []);
    expect(away.next.size).toBe(0);
    expect(readyTransitions(away.next, [["a", true]]).became).toEqual([]);
  });

  // The whole of DRA-112. Merging moves the base, so GitHub recomputes
  // mergeability for every other open pull request in the project and they read
  // `UNKNOWN` for a window — which `refreshAfterWrite` forces a read inside.
  // Recorded as not-ready, each settles back a poll later and announces itself,
  // so the reader got the same cards again on every merge.
  it("says nothing when a ready PR goes unknown and comes back", () => {
    const ready = readyTransitions(new Map(), [["a", true]]);
    const unknown = readyTransitions(ready.next, [["a", null]]);
    expect(unknown.became).toEqual([]);
    // The previous reading stands, which is what leaves nothing to announce.
    expect(unknown.next.get("a")).toBe(true);
    expect(readyTransitions(unknown.next, [["a", true]]).became).toEqual([]);
  });

  // Holding rather than forgetting, so news that was real before the base moved
  // is still news after it.
  it("still announces a PR that was blocked before it went unknown", () => {
    const blocked = readyTransitions(new Map(), [["a", false]]);
    const unknown = readyTransitions(blocked.next, [["a", null]]);
    expect(unknown.next.get("a")).toBe(false);
    expect(readyTransitions(unknown.next, [["a", true]]).became).toEqual(["a"]);
  });

  // Nothing to hold, so nothing is written — and the first real reading is then
  // an ordinary first sighting, which is silent.
  it("records nothing for a session whose first reading is unknown", () => {
    const first = readyTransitions(new Map(), [["a", null]]);
    expect(first.became).toEqual([]);
    expect(first.next.size).toBe(0);
    expect(readyTransitions(first.next, [["a", true]]).became).toEqual([]);
  });
});

describe("summarizeChecks", () => {
  it("counts each terminal state apart from the rest", () => {
    const summary = summarizeChecks([
      check("success"),
      check("failure"),
      check("pending"),
      check("skipped"),
    ]);
    expect(summary).toEqual({ passed: 1, failed: 1, pending: 1, total: 4 });
  });
});

describe("isSettling", () => {
  it("is true only while something can still change by itself", () => {
    expect(isSettling(pr({ checks: [check("pending")] }))).toBe(true);
    expect(isSettling(pr({ mergeable: "UNKNOWN" }))).toBe(true);
    // The panel reads "Checking mergeability…" for this one too.
    expect(isSettling(pr({ mergeable: "MERGEABLE", mergeStateStatus: "UNKNOWN" }))).toBe(true);
    expect(isSettling(pr({ checks: [check("success")] }))).toBe(false);
    // A closed PR's pending check will never report.
    expect(isSettling(pr({ state: "CLOSED", checks: [check("pending")] }))).toBe(false);
    expect(isSettling(null)).toBe(false);
  });
});

describe("stripBotMarkers", () => {
  it("drops the machinery bots address to GitHub", () => {
    const body = "[vc]: #abc=:eyJ0eXBlIjoiZ2l0aHViIn0=\nThe latest updates.";
    expect(stripBotMarkers(body)).toBe("The latest updates.");
  });

  it("drops HTML comments wrapping a badge", () => {
    expect(stripBotMarkers("## Done\n<!-- badge-begin -->\n<!-- badge-end -->")).toBe("## Done");
  });

  it("leaves an ordinary comment untouched", () => {
    expect(stripBotMarkers("Looks good to me.")).toBe("Looks good to me.");
  });
});

describe("firstLine", () => {
  it("skips blank lines and strips a heading's marks", () => {
    expect(firstLine("\n## Devin Review: No Issues Found\n\nDetails follow.")).toBe(
      "Devin Review: No Issues Found",
    );
  });

  it("is empty for a body with nothing in it", () => {
    expect(firstLine("\n\n")).toBe("");
  });
});

describe("firstLine, markup", () => {
  it("keeps a link's text and drops its URL", () => {
    expect(firstLine("Learn more about [Vercel for GitHub](https://vercel.link/x).")).toBe(
      "Learn more about Vercel for GitHub.",
    );
  });

  it("keeps an image's alt text, which is its only readable part", () => {
    expect(firstLine("![Ready](https://vercel.com/ready.svg)")).toBe("Ready");
  });

  it("drops emphasis marks that render as nothing in a plain preview", () => {
    expect(firstLine("**Deploy** failed on `main`")).toBe("Deploy failed on main");
  });

  it("keeps the words out of a bot's HTML and none of the tags", () => {
    expect(firstLine("<h2>Greptile overview</h2>")).toBe("Greptile overview");
  });

  it("skips a heading that is only a bot's own link and shows what it said", () => {
    expect(
      firstLine(
        '<h2><a href="https://app.greptile.com/api/retrigger?id=1">Greptile</a></h2>\n<p>2 issues found.</p>',
      ),
    ).toBe("2 issues found.");
  });

  it("falls back to a link where the body is nothing else", () => {
    expect(firstLine("[Open the run](https://ci.test/1)")).toBe("Open the run");
  });

  it("skips a link the bot wrote across several lines", () => {
    expect(firstLine('<a href="https://x.test">\nGreptile\n</a>\n2 issues found.')).toBe(
      "2 issues found.",
    );
  });

  it("ends a tag at the real `>`, not one inside an attribute", () => {
    expect(firstLine('<img alt="Build > tests" src="x.svg"> passed')).toBe("passed");
  });

  // Greptile's own summary, the body this was written against: a retrigger
  // badge wrapped in an anchor, then the one thing worth reading.
  it("finds the score under a bot's badge", () => {
    expect(
      firstLine(
        '<h2><a href="https://app.greptile.com/api/retrigger?id=1"><img alt="Retrigger" src="r.svg" align="right"></a>Confidence Score: 4/5</h2>',
      ),
    ).toBe("Confidence Score: 4/5");
  });

  it("leaves a bare `<` in prose alone", () => {
    expect(firstLine("fails when x < y and y > z")).toBe("fails when x < y and y > z");
  });

  it("decodes the entities that HTML body carries", () => {
    expect(firstLine("<p>Ann &amp; Bob said &quot;ship&quot;</p>")).toBe('Ann & Bob said "ship"');
  });

  it("skips a line that was only a tag", () => {
    expect(firstLine("<details>\n<summary>Findings</summary>")).toBe("Findings");
  });
});

describe("prBadgeCount", () => {
  it("says nothing for a single pull request", () => {
    expect(prBadgeCount([pr()])).toBeUndefined();
    expect(prBadgeCount([])).toBeUndefined();
  });

  // A merged PR has no action left on this panel, so it is a record rather
  // than workload — every other state still has one.
  it("leaves merged ones out", () => {
    expect(prBadgeCount([pr({ number: 1 }), pr({ number: 2, state: "MERGED" })])).toBeUndefined();
    expect(prBadgeCount([pr(), pr({ state: "CLOSED" })])).toBe(2);
    expect(
      prBadgeCount([pr(), pr({ isDraft: true }), pr({ state: "MERGED" })]),
    ).toBe(2);
  });
});

describe("threadLabel", () => {
  it("keeps the filename and the line, and drops the directory", () => {
    expect(threadLabel("apps/desktop/src/hooks/useRepo.ts:80")).toBe("useRepo.ts:80");
  });

  // GitHub forgets the line once the code has been pushed over, and leaves
  // the path standing alone.
  it("reads a path with no line", () => {
    expect(threadLabel("apps/desktop/src/lib/pr.ts")).toBe("pr.ts");
    expect(threadLabel("README.md")).toBe("README.md");
  });
});

describe("pickPrMark", () => {
  const mark = (over: Partial<PrMark> = {}): PrMark => ({
    number: 1,
    url: "",
    headRefName: "feat/x",
    isDraft: false,
    state: "OPEN",
    checksState: "CLEAR",
    mergeable: null,
    mergeStateStatus: null,
    reviewDecision: null,
    ...over,
  });

  it("has nothing to pick from an empty list", () => {
    expect(pickPrMark([])).toBeUndefined();
  });

  // A branch whose first PR landed and whose follow-up is still open reads as
  // live work, not as done.
  it("takes an open one over a merged one whichever order they arrive in", () => {
    const open = mark({ number: 9 });
    const merged = mark({ number: 4, state: "MERGED" });
    expect(pickPrMark([merged, open])).toBe(open);
    expect(pickPrMark([open, merged])).toBe(open);
  });

  it("takes a draft over a merged one, for the same reason", () => {
    const draft = mark({ number: 9, isDraft: true });
    const merged = mark({ number: 4, state: "MERGED" });
    expect(pickPrMark([merged, draft])).toBe(draft);
  });

  it("takes a real open one over a draft", () => {
    const draft = mark({ number: 9, isDraft: true });
    const open = mark({ number: 8 });
    expect(pickPrMark([draft, open])).toBe(open);
  });

  // Only where nothing is live, which is exactly when "this landed, settle it"
  // is the useful thing for the row to say.
  it("says merged when that is all there is", () => {
    const merged = mark({ number: 4, state: "MERGED" });
    expect(pickPrMark([merged])).toBe(merged);
  });

  // Each half arrives most-recently-updated first, so the first of a rank is
  // the one being worked on.
  it("keeps the first within a rank", () => {
    const newer = mark({ number: 9 });
    const older = mark({ number: 2 });
    expect(pickPrMark([newer, older])).toBe(newer);
  });
});

describe("markDisagrees", () => {
  const mark = (over: Partial<PrMark> = {}): PrMark => ({
    number: 1,
    url: "",
    headRefName: "feature",
    isDraft: false,
    state: "OPEN",
    checksState: "CLEAR",
    mergeable: "MERGEABLE",
    mergeStateStatus: "CLEAN",
    reviewDecision: null,
    ...over,
  });

  it("agrees where the panel says what the mark says", () => {
    expect(markDisagrees(mark(), [pr()])).toBe(false);
    expect(markDisagrees(undefined, [])).toBe(false);
    // Closed without merging is outside the marks' vocabulary, so it is what
    // the marks would have seen: nothing.
    expect(markDisagrees(undefined, [pr({ state: "CLOSED" })])).toBe(false);
  });

  it("disagrees on the fields both carry", () => {
    expect(markDisagrees(mark(), [pr({ state: "MERGED" })])).toBe(true);
    expect(markDisagrees(mark(), [pr({ mergeStateStatus: "BLOCKED" })])).toBe(true);
    expect(markDisagrees(mark(), [pr({ isDraft: true })])).toBe(true);
    expect(markDisagrees(mark(), [])).toBe(true);
    expect(markDisagrees(undefined, [pr()])).toBe(true);
  });

  it("picks the same pull request the mark would", () => {
    const merged = pr({ number: 1, state: "MERGED" });
    const open = pr({ number: 2 });
    expect(markDisagrees(mark({ number: 2 }), [open, merged])).toBe(false);
    const landed = mark({ number: 1, state: "MERGED", mergeable: null, mergeStateStatus: null });
    expect(markDisagrees(landed, [open, merged])).toBe(true);
  });

  it("breaks ties the way the marks do, newest-updated first", () => {
    // The panel lists by number; the marks arrive by update. Two open PRs on
    // one branch must pick the same one on both sides or every panel poll
    // forces a marks read.
    const older = pr({ number: 1, updatedAt: "2026-01-01T00:00:00Z" });
    const newer = pr({ number: 2, updatedAt: "2026-02-01T00:00:00Z" });
    expect(markDisagrees(mark({ number: 2 }), [older, newer])).toBe(false);
    expect(markDisagrees(mark({ number: 1 }), [older, newer])).toBe(true);
  });

  it("compares checks loosely, in the two directions a row shows", () => {
    const running = mark({ checksState: "RUNNING" });
    const failing = mark({ checksState: "FAILING" });
    expect(markDisagrees(running, [pr({ checks: [check("pending")] })])).toBe(false);
    expect(markDisagrees(running, [pr({ checks: [check("success")] })])).toBe(true);
    expect(markDisagrees(failing, [pr({ checks: [check("failure")] })])).toBe(false);
    expect(markDisagrees(failing, [pr({ checks: [check("success")] })])).toBe(true);
    expect(markDisagrees(mark(), [pr({ checks: [check("failure")] })])).toBe(true);
    // A failure with something still pending is not settled; the rollup may
    // still say pending.
    expect(markDisagrees(mark(), [pr({ checks: [check("failure"), check("pending")] })])).toBe(
      false,
    );
    expect(markDisagrees(mark(), [pr({ checks: [check("success")] })])).toBe(false);
  });
});

describe("sameMark", () => {
  const mark = (over: Partial<PrMark> = {}): PrMark => ({
    number: 1,
    url: "",
    headRefName: "feature",
    isDraft: false,
    state: "OPEN",
    checksState: "CLEAR",
    mergeable: "MERGEABLE",
    mergeStateStatus: "CLEAN",
    reviewDecision: null,
    ...over,
  });

  it("reads every field a row or notice does", () => {
    expect(sameMark(mark(), mark())).toBe(true);
    expect(sameMark(mark(), mark({ checksState: "RUNNING" }))).toBe(false);
    expect(sameMark(mark(), mark({ mergeStateStatus: "BLOCKED" }))).toBe(false);
    expect(sameMark(mark(), mark({ reviewDecision: "CHANGES_REQUESTED" }))).toBe(false);
    expect(sameMark(mark(), undefined)).toBe(false);
    expect(sameMark(undefined, undefined)).toBe(true);
  });
});

describe("prStatus", () => {
  const mark = (over: Partial<PrMark> = {}): PrMark => ({
    number: 1,
    url: "",
    headRefName: "feature",
    isDraft: false,
    state: "OPEN",
    checksState: "CLEAR",
    mergeable: "MERGEABLE",
    mergeStateStatus: "CLEAN",
    reviewDecision: null,
    ...over,
  });
  const label = (over: Partial<PrMark>) => prStatus(mark(over)).label;

  it("names each state a row draws", () => {
    expect(prStatus(mark())).toEqual({ key: "ready", tone: "ready", label: "Ready to merge" });
    expect(label({ state: "MERGED", mergeable: null, mergeStateStatus: null })).toBe("Merged");
    expect(label({ mergeable: "CONFLICTING", mergeStateStatus: "DIRTY" })).toBe("Conflicts");
    expect(label({ checksState: "RUNNING", mergeStateStatus: "BLOCKED" })).toBe("Checks running");
    expect(label({ checksState: "FAILING", mergeStateStatus: "UNSTABLE" })).toBe("Checks failing");
    expect(label({ mergeStateStatus: "BLOCKED", reviewDecision: "REVIEW_REQUIRED" })).toBe("Needs review");
    expect(label({ mergeStateStatus: "BLOCKED", reviewDecision: "CHANGES_REQUESTED" })).toBe("Changes requested");
    expect(label({ isDraft: true, mergeStateStatus: "DRAFT" })).toBe("Draft");
    expect(label({ mergeable: "UNKNOWN" })).toBe("Checking…");
  });

  // The thing to fix first wins: a conflict before red checks, red checks
  // before a review, and a merged PR's leftover fields say nothing.
  it("orders what is in the way before what is running", () => {
    expect(label({ mergeable: "CONFLICTING", checksState: "FAILING" })).toBe("Conflicts");
    expect(label({ checksState: "FAILING", reviewDecision: "CHANGES_REQUESTED", mergeStateStatus: "BLOCKED" })).toBe(
      "Checks failing",
    );
    expect(label({ state: "MERGED", checksState: "FAILING", reviewDecision: "CHANGES_REQUESTED" })).toBe("Merged");
  });

  it("uses the PR panel's yellow for checks and review", () => {
    expect(prStatus(mark({ checksState: "RUNNING" })).tone).toBe("pending");
    expect(prStatus(mark({ checksState: "FAILING" })).tone).toBe("pending");
    expect(prStatus(mark({ mergeStateStatus: "BLOCKED", reviewDecision: "REVIEW_REQUIRED" })).tone).toBe("blocked");
  });
});

describe("marksRepo", () => {
  const at = (url: string): PrMark => ({
    number: 1,
    url,
    headRefName: "feature",
    isDraft: false,
    state: "OPEN",
    checksState: "CLEAR",
    mergeable: null,
    mergeStateStatus: null,
    reviewDecision: null,
  });

  it("reads host, owner and name off a PR's URL", () => {
    expect(marksRepo([at("https://github.com/Monorepo-Labs/dray/pull/1075")])).toBe("github.com/monorepo-labs/dray");
    // git's remote key drops a port, so the MR's repo does too.
    expect(marksRepo([at("http://localhost:8929/acme/platform/web-app/-/merge_requests/3")])).toBe("localhost/acme/platform/web-app");
  });

  it("reads a GitLab project off a merge request", () => {
    expect(marksRepo([at("https://gitlab.example.com/Acme/platform/app/-/merge_requests/9")])).toBe(
      "gitlab.example.com/acme/platform/app",
    );
  });

  it("knows nothing for a repo with no PRs or an odd URL", () => {
    expect(marksRepo([])).toBeUndefined();
    expect(marksRepo([at("https://github.com/monorepo-labs/dray/issues/3")])).toBeUndefined();
  });
});

describe("marksRetryDelay", () => {
  it("doubles from 15s and stops at 10 minutes", () => {
    expect([1, 2, 3, 4, 5, 6, 7, 20].map(marksRetryDelay)).toEqual([
      15_000, 30_000, 60_000, 120_000, 240_000, 480_000, 600_000, 600_000,
    ]);
  });
});

describe("marksGaveUp", () => {
  it("gives up only where no retry can mend it", () => {
    expect(marksGaveUp({ kind: "no_cli" })).toBe(true);
    expect(marksGaveUp({ kind: "no_remote" })).toBe(true);
    expect(marksGaveUp({ kind: "not_authenticated" })).toBe(false);
    expect(marksGaveUp({ kind: "no_glab" })).toBe(true);
    expect(marksGaveUp({ kind: "glab_not_authenticated", detail: "gitlab.example.com" })).toBe(false);
    expect(marksGaveUp({ kind: "other", detail: "API rate limit exceeded" })).toBe(false);
    expect(marksGaveUp(new Error("not connected"))).toBe(false);
    expect(marksGaveUp(null)).toBe(false);
  });
});

describe("defaultMergeMethod", () => {
  it("starts on the MR's own squash setting, and on squash for GitHub", () => {
    expect(defaultMergeMethod({ squashOnMerge: false })).toBe("merge");
    expect(defaultMergeMethod({ squashOnMerge: true })).toBe("squash");
    expect(defaultMergeMethod({})).toBe("squash");
    expect(defaultMergeMethod(undefined)).toBe("squash");
  });
});

describe("cliOsOf", () => {
  it("reads a server's OS off its kind, Linux for sandboxes and the unsaid", () => {
    expect(cliOsOf("mac")).toBe("mac");
    expect(cliOsOf("windows")).toBe("windows");
    expect(cliOsOf("boat")).toBe("linux");
    expect(cliOsOf("cloud")).toBe("linux");
    expect(cliOsOf("server")).toBe("linux");
    expect(cliOsOf(undefined)).toBe("linux");
  });
});

describe("cliFixCommand", () => {
  it("names the cure for each missing CLI, glab's login with its host", () => {
    expect(cliFixCommand("no_cli", true)).toBe("brew install gh");
    expect(cliFixCommand("no_cli", true, undefined, "windows")).toBe("winget install GitHub.cli");
    expect(cliFixCommand("no_cli", true, undefined, "linux")).toBeNull();
    expect(cliFixCommand("no_cli", false, undefined, "linux")).toBe("dray server install");
    expect(cliFixCommand("not_authenticated", true)).toBe("gh auth login");
    expect(cliFixCommand("no_glab", false)).toBe("brew install glab");
    expect(cliFixCommand("no_glab", false, undefined, "linux")).toBe("sudo snap install glab");
    expect(cliFixCommand("no_glab", true, undefined, "windows")).toBe("winget install glab.glab");
    expect(cliFixCommand("no_glab", true, undefined, "mac")).toBe("brew install glab");
    expect(cliFixCommand("glab_not_authenticated", true, "gitlab.example.com")).toBe("glab auth login -h gitlab.example.com");
    expect(cliFixCommand("glab_not_authenticated", true)).toBe("glab auth login");
  });
});
