import { basename } from "@/lib/format";
import type { MergeMethod, PrCheck, PrChecksState, PrMark, PrUnavailable, PullRequest, ServerKind } from "@/types/events";

/// The branch a session's work lands on, for the PR lookup and the header.
///
/// `observed` is what git says HEAD is, and it wins wherever the session still
/// has a checkout of its own to be read off. Everything else
/// here is a *guess made at creation*: a worktree session's branch is the
/// CLI's to name, so it is rebuilt from the worktree name, and the recorded
/// `branch` is whatever was checked out when the session was first sent to.
/// Neither is re-read, so a checkout inside the tree moves HEAD and leaves
/// both describing a branch the session is no longer on — which the PR tab
/// fails *closed* on, asking GitHub about a branch that has no PR and hiding
/// itself because the answer is empty.
///
/// A null `observed` is the ordinary resting state, not an error: the read is
/// per-session and lands a frame late, and a non-repo has no branch at all.
/// The guess is right for every session that leaves HEAD where the CLI put it,
/// which is most of them, so falling back to it beats drawing nothing.
///
/// `worktreeRemoved` is the one case `observed` loses. A relocated session runs
/// in the project root, shared with every other session and with the reader's
/// own editor — so HEAD there answers "what is this checkout on", never "where
/// did this session's work land". Reading it moved the PR tab onto `main` the
/// moment a tree was settled, which is exactly when the PR is most likely open.
/// The recorded `branch` survives the removal for this, and the sidebar's mark
/// kept working throughout because it never had an `observed` to be misled by.
///
/// The record outranks the name. Every index entry since the first release
/// records a worktree session's branch at creation — `worktree-<name>`, or the
/// pull request's head a tree from the pull requests page was made on — so the
/// name is rebuilt only for an object with no record yet.
///
/// One function because the header and the PR lookup have to agree about which
/// branch the session is on; two rebuilding it apart is how they come to
/// disagree about which PR it has.
export function sessionBranch(
  session: {
    branch: string | null;
    worktreeName: string | null;
    worktreeRemoved?: boolean;
    inPlace?: boolean;
    archived?: boolean;
  },
  observed?: string | null,
): string | null {
  // A settled sandbox task's checkout is the next task's to move (#1927).
  if (session.worktreeRemoved || (session.inPlace && session.archived)) return session.branch;
  const own = session.worktreeName ? `worktree-${session.worktreeName}` : null;
  // A tree still on its own branch whose record names another pushed its work
  // there, and the server recorded that branch for its PR (#1838).
  if (observed && !(observed === own && session.branch)) return observed;
  return session.branch ?? own;
}

/// Which pull request a sidebar row draws, out of every one on its branch.
///
/// One branch can carry several — the same fix opened against `main` and a
/// release branch, or a follow-up opened after the first one landed — and the
/// row has space for exactly one glyph. Live work outranks a record: an open PR
/// wins over a merged one however recently that merged, because the mark's job
/// is "what is there to do here", and a draft beats a merged one for the same
/// reason. Only where *nothing* is open does the row say merged, which is
/// precisely when that is the useful thing to say: the work landed and the
/// session can be settled.
///
/// Ties inside a rank go to the first, and the backend hands both halves back
/// ordered by most recently updated — so a branch with two open PRs marks
/// itself from the one being worked on.
export function pickPrMark(prs: PrMark[]): PrMark | undefined {
  const rank = (pr: PrMark) => (pr.state !== "OPEN" ? 2 : pr.isDraft ? 1 : 0);

  let best: PrMark | undefined;
  for (const pr of prs) {
    if (!best || rank(pr) < rank(best)) best = pr;
  }
  return best;
}

/// Whether two readings of one branch's mark say the same thing, on every field
/// a row or a notice reads. What [usePrMarks](../hooks/usePrMarks.ts) asks after
/// each read to decide whether the panel's own cache for that branch is stale.
export function sameMark(a: PrMark | undefined, b: PrMark | undefined): boolean {
  if (!a || !b) return a === b;
  return (
    a.number === b.number &&
    a.state === b.state &&
    a.isDraft === b.isDraft &&
    a.checksState === b.checksState &&
    a.mergeable === b.mergeable &&
    a.mergeStateStatus === b.mergeStateStatus &&
    a.reviewDecision === b.reviewDecision
  );
}

/// Whether the panel's answer for a branch contradicts the sidebar's mark for
/// it — the trigger for a marks re-read, never the mark itself.
///
/// Compared on the fields both carry: which pull request the mark would pick,
/// and its merge state. Checks are compared loosely, since the mark's checks
/// state is the backend's fold of GitHub's rollup and the panel holds a
/// per-check list; a row spinning with nothing pending, or plain with something
/// failed, are the disagreements a reader sees, so those are what is asked. A
/// wrong answer here costs one extra `gh` and never a wrong glyph, because the
/// re-read is what draws.
///
/// Closed-without-merging sits outside the marks' vocabulary, so the panel's
/// list is narrowed to what the marks would have seen first.
export function markDisagrees(mark: PrMark | undefined, prs: PullRequest[]): boolean {
  // Newest-updated first, the order the marks arrive in. `pickPrMark` breaks
  // ties within a rank by position, and the panel's list is ordered by number,
  // so without this two open PRs on one branch pick differently on each side
  // and every panel poll would force a marks read that changes nothing.
  const seen = prs
    .filter((pr) => pr.state === "OPEN" || pr.state === "MERGED")
    .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
  const pick = pickPrMark(
    seen.map((pr) => ({
      number: pr.number,
      url: pr.url,
      headRefName: pr.headRefName,
      isDraft: pr.isDraft,
      state: pr.state as PrMark["state"],
      checksState: "CLEAR",
      mergeable: pr.state === "OPEN" ? pr.mergeable : null,
      mergeStateStatus: pr.state === "OPEN" ? pr.mergeStateStatus : null,
      reviewDecision: pr.state === "OPEN" ? pr.reviewDecision : null,
    })),
  );

  if (!mark || !pick) return mark !== pick;
  if (!sameMark({ ...mark, checksState: "CLEAR" }, pick)) return true;

  const checks = seen.find((pr) => pr.number === pick.number)?.checks ?? [];
  const pending = checks.some((c) => c.state === "pending");
  const failing = checks.some((c) => c.state === "failure");
  if (mark.checksState === "RUNNING") return !pending;
  if (mark.checksState === "FAILING") return !failing;
  return failing && !pending;
}

/// `gh`'s refusal as the backend types it, or the text of anything else.
export function asUnavailable(e: unknown): PrUnavailable {
  if (e && typeof e === "object" && "kind" in e) return e as PrUnavailable;
  return { kind: "other", detail: String(e) };
}

/// A GitLab merge request's URL, `https://host/group/sub/project/-/merge_requests/7`,
/// as its host and project path.
export function mergeRequestProject(url: string | undefined): { host: string; path: string } | undefined {
  const match = url?.match(/^https?:\/\/([^/]+)\/(.+?)\/-\/merge_requests\/\d+/);
  return match ? { host: match[1].toLowerCase(), path: match[2] } : undefined;
}

/// The repo a pull request's URL names, as `gh --repo` takes it: `owner/name`
/// on github.com, `host/owner/name` on any other host. A GitLab merge request
/// names its project as the whole `gitlab:host/path` key, since a GitLab path
/// has no fixed depth; [slugKey] passes one through as it is.
export function prRepoSlug(url: string | undefined): string | undefined {
  const project = mergeRequestProject(url);
  if (project) return `gitlab:${project.host}/${project.path}`;
  const match = url?.match(/^https?:\/\/([^/]+)\/([^/]+)\/([^/]+)\/pull\/\d+/);
  if (!match) return undefined;
  const [, host, owner, name] = match;
  return host.toLowerCase() === "github.com" ? `${owner}/${name}` : `${host}/${owner}/${name}`;
}

/// A marks key for `slug` read through This Mac's `gh`, which needs no
/// checkout: how a task's PR is read and merged while its machine is down.
export const slugKey = (slug: string): string => (slug.startsWith("gitlab:") ? slug : `github:${slug}`);

/// The slug a [slugKey] names, or nothing for a checkout's path.
export const slugOf = (key: string): string | null =>
  key.startsWith("github:") ? key.slice("github:".length) : key.startsWith("gitlab:") ? key : null;

/// The GitHub repo a marks read answered for, `host/owner/name`, off its PRs'
/// URLs. Nothing for a repo with no PRs: there is no URL to read it from.
///
/// What lets one read serve every key naming the same repo — this Mac's
/// checkout, the same path on each Boat, a merge card's `github:` slug — since
/// the marks are the repo's and not the checkout's.
export function marksRepo(prs: readonly PrMark[]): string | undefined {
  const project = mergeRequestProject(prs[0]?.url);
  // Without the port, as git's own remote key spells the host, so a
  // `localhost:8929` MR still matches its checkout's `remote`.
  if (project) return `${project.host.replace(/:\d+$/, "")}/${project.path}`.toLowerCase();
  const match = prs[0]?.url.match(/^https?:\/\/([^/]+\/[^/]+\/[^/]+)\/pull\/\d+/);
  return match?.[1].toLowerCase();
}

/// How long a marks read that failed `failures` times in a row waits before
/// the next try: 15s, doubling, at most 10 minutes. Long enough apart that a
/// spent rate limit is not hammered, short enough that a PR opened during one
/// shows up soon after it resets.
export function marksRetryDelay(failures: number): number {
  return Math.min(15_000 * 2 ** Math.max(0, failures - 1), 10 * 60_000);
}

/// Whether a failed marks read is one no retry can mend: no `gh` (or `glab`)
/// here, or no remote. Logged out is retried, since logging in mends it.
export function marksGaveUp(error: unknown): boolean {
  const kind = (error as { kind?: unknown } | null)?.kind;
  return kind === "no_cli" || kind === "no_glab" || kind === "no_remote";
}

/// The refusals that mean a CLI to install or sign in to, which keep the tab
/// and draw [MissingCli] rather than an error line.
export type CliMissing = Extract<PrUnavailable, { kind: "no_cli" | "not_authenticated" | "no_glab" | "glab_not_authenticated" }>;

export function cliMissing(error: PrUnavailable | null | undefined): CliMissing | null {
  switch (error?.kind) {
    case "no_cli":
    case "not_authenticated":
    case "no_glab":
    case "glab_not_authenticated":
      return error;
    default:
      return null;
  }
}

/// The merge menu's first pick: a GitLab MR's own squash setting, else
/// squash, as GitHub's has always started.
export function defaultMergeMethod(pr: { squashOnMerge?: boolean } | null | undefined): MergeMethod {
  return pr?.squashOnMerge === false ? "merge" : "squash";
}

/// The OS a missing CLI is installed on, for [cliFixCommand].
export type CliOs = "mac" | "linux" | "windows";

/// A server's OS off its kind. A Boat or Cloud machine is Linux underneath,
/// and so is a server that never said: only an old `dray-serve` says nothing.
export function cliOsOf(kind: ServerKind | undefined): CliOs {
  return kind === "mac" ? "mac" : kind === "windows" ? "windows" : "linux";
}

/// The command that cures a missing or logged-out CLI. Homebrew on this Mac,
/// since that is how `gh` arrives here, and winget on Windows; `dray server
/// install` for `gh` on a server, which installs it whatever the distribution. glab by the machine's own OS
/// (#2007): Homebrew on a Mac, winget on Windows, and the Snap Store on Linux,
/// the one way glab's docs give that does not depend on the distribution. Its
/// login names the host it is logged out of. Null where there is no one
/// command: `gh` on Linux, which gets [GH_LINUX_PAGE] instead.
export function cliFixCommand(kind: CliMissing["kind"], local: boolean, host?: string, os: CliOs = "mac"): string | null {
  switch (kind) {
    case "glab_not_authenticated":
      return `glab auth login${host ? ` -h ${host}` : ""}`;
    case "no_glab":
      return os === "windows" ? "winget install glab.glab" : os === "linux" ? "sudo snap install glab" : "brew install glab";
    case "not_authenticated":
      return "gh auth login";
    case "no_cli":
      if (!local) return "dray server install";
      return os === "windows" ? "winget install GitHub.cli" : os === "linux" ? null : "brew install gh";
  }
}

/// GitHub's own steps for installing `gh`, one set per distribution.
export const GH_LINUX_PAGE = "https://github.com/cli/cli/blob/trunk/docs/install_linux.md";

/// What the tab's badge says, or nothing.
///
/// Merged PRs are left out. Every other state on this panel has something the
/// reader can still do — an open one merges, a draft goes ready, a closed one
/// reopens — and a merged one has nothing at all, so counting it inflates a
/// badge that exists to say how much is still live. It stays in the list
/// either way; the list is a record and the badge is a workload.
///
/// Absent at one, like the subagent count: a tab reading "PR 1" says what
/// opening it says.
export function prBadgeCount(prs: PullRequest[]): number | undefined {
  const live = prs.filter((pr) => pr.state !== "MERGED").length;
  return live > 1 ? live : undefined;
}

export type Tone = "ready" | "blocked" | "conflict" | "pending" | "neutral";

export type Readiness = {
  tone: Tone;
  label: string;
  /// One line of why, or nothing where the label says all of it.
  detail?: string;
};

/// The fields the verdict below turns on, and no more — so a sidebar mark can
/// be judged by the same rule the panel is, without carrying a panel's worth of
/// pull request to do it. Nullable because the marks query asks for them on its
/// open half alone.
type MergeState = {
  state: string;
  isDraft: boolean;
  mergeable: string | null;
  mergeStateStatus: string | null;
};

/// Why a pull request can or cannot land, as one word.
///
/// GitHub answers this across three fields that overlap — `state`, `mergeable`,
/// `mergeStateStatus` — and the order they're read in is the whole of the
/// logic: a closed PR's merge state is stale, a conflict outranks a failing
/// check, and `UNKNOWN` means GitHub hasn't worked it out rather than that the
/// answer is no. Reading them in any other order puts "Ready to merge" above a
/// conflict.
///
/// Split from the words it is said in because two surfaces need the verdict and
/// only one of them needs a sentence: [mergeReadiness] writes the panel's line,
/// and [readyToMerge] asks the one question a notice turns on. A predicate
/// written beside this rather than out of it would be a second copy of an order
/// that took a while to get right.
type MergeVerdict =
  | "merged"
  | "closed"
  | "conflict"
  | "unknown"
  | "draft"
  | "behind"
  | "blocked"
  | "unstable"
  | "ready";

export function mergeVerdict(pr: MergeState): MergeVerdict {
  if (pr.state === "MERGED") return "merged";
  if (pr.state === "CLOSED") return "closed";

  if (pr.mergeable === "CONFLICTING" || pr.mergeStateStatus === "DIRTY") return "conflict";

  // Ahead of the unknown arm, and the difference is what kind of fact each is.
  // `isDraft` is stored, never recomputed, so an `UNKNOWN` window cannot make
  // it less true — where letting unknown mask it held a draft at whatever it
  // last read, and a draft that went ready inside one window then said nothing.
  // The statuses below stay behind that arm for the mirrored reason: they are
  // exactly what GitHub is recomputing while it says `UNKNOWN`, and trusting a
  // leftover `BLOCKED` mid-recompute writes the false this order exists not to.
  if (pr.isDraft) return "draft";

  // `UNKNOWN` is asked lazily by GitHub, so the first read of a fresh PR lands
  // here and the next poll settles it. A *null* is the other way of not
  // knowing — the sidebar's marks carry these for open pull requests only — and
  // it has to land in the same place: not having asked is not an answer, and
  // reading it as one would announce a merged PR as ready to merge.
  if (pr.mergeable === "UNKNOWN" || pr.mergeable === null || pr.mergeStateStatus === null) {
    return "unknown";
  }

  switch (pr.mergeStateStatus) {
    case "BEHIND":
      return "behind";
    case "BLOCKED":
      return "blocked";
    case "UNSTABLE":
      return "unstable";
    // GitHub's own word for "I cannot work this out right now", and the second
    // way this field says nothing — `mergeable` settling to `MERGEABLE` does not
    // settle this one, so it has to be named rather than left to the arm below.
    // Read as ready it puts a merge button under a PR that cannot take one, and
    // now also sounds a notification for it.
    case "UNKNOWN":
      return "unknown";
    // What is left is `CLEAN` and `HAS_HOOKS` — nothing in the way, with or
    // without a pre-receive hook to run on the way in.
    default:
      return "ready";
  }
}

/// Whether it can land right now — nothing in the way, nothing left to wait
/// for — or `null` where GitHub has not worked the answer out yet. What the
/// "Ready to merge" notice fires on.
///
/// The missing `is` is the point: three answers, because the third one is a
/// real state and folding it into `false` is what [readyTransitions] cannot
/// afford. GitHub computes mergeability lazily *and recomputes it for every
/// open pull request whose base moves*, so `UNKNOWN` is not only what a fresh
/// PR reads on its first poll — it is what the rest of a project reads for a
/// window after any merge. Read as a no, each of those is a pull request that
/// has just stopped being ready, and settling back a poll later is then news.
///
/// A surface wanting a straight yes — a merge button, the panel's own line —
/// reads `null` as a no. Only the transition test needs the two apart.
export function readyToMerge(pr: MergeState): boolean | null {
  const verdict = mergeVerdict(pr);
  return verdict === "unknown" ? null : verdict === "ready";
}

/// One step of "which pull requests have just become ready", against what they
/// last said. `observed` is every session being watched paired with its answer
/// now; the result is what to remember and which sessions changed.
///
/// **A session seen for the first time changes nothing.** Its answer is
/// recorded and no more, because the app cannot tell a pull request that turned
/// green a moment ago from one that has been green for a week — so announcing
/// on a first sighting would open a card for every landed branch in the list
/// each time the app starts, or a project is switched back to.
///
/// **Pruning falls out of building the map from `observed` alone.** A session
/// that stops being watched — archived, filtered away, its repo's read not
/// landed — is forgotten rather than carried, so it comes back as a first
/// sighting. That is the safe direction: re-seeding costs one announcement that
/// was never made, where remembering a `false` across an absence would raise
/// one for a pull request that was ready the whole time the row was gone.
///
/// **A `null` reading is held, not recorded.** GitHub recomputes mergeability
/// for every open pull request the moment their base moves, so one merge drops
/// the whole rest of a project to `UNKNOWN` for a window — and the marks read
/// that `usePrMarks.refreshAfterWrite` forces on that same merge lands inside
/// it. Written down as not-ready, every one of those settles back a poll later
/// and announces itself, which is a card per open PR on every merge. So the
/// last real reading stands and nothing is compared against.
///
/// Held rather than forgotten, and that is the difference from a session with
/// no mark at all: not knowing yet is a brief bounded window in a session still
/// being watched, where an absent row may be gone for a day. Forgetting here
/// would drop a genuine `false`, so a pull request that was blocked before the
/// merge would come back ready and say nothing.
export function readyTransitions(
  prev: Map<string, boolean>,
  observed: Iterable<readonly [string, boolean | null]>,
): { next: Map<string, boolean>; became: string[] } {
  const next = new Map<string, boolean>();
  const became: string[] = [];

  for (const [sessionId, ready] of observed) {
    if (ready === null) {
      // Nothing to carry on a first sighting that is already unknown, so it is
      // left absent and the next real reading seeds it in silence.
      const held = prev.get(sessionId);
      if (held !== undefined) next.set(sessionId, held);
      continue;
    }

    next.set(sessionId, ready);
    if (ready && prev.get(sessionId) === false) became.push(sessionId);
  }

  return { next, became };
}

/// [readyToMerge] for the "Ready to merge" notice, which also waits for the
/// checks: GitHub reads a PR as `CLEAN` while a check it does not require runs.
export function readyToAnnounce(pr: MergeState & { checksState: PrChecksState }): boolean | null {
  const ready = readyToMerge(pr);
  return ready && pr.checksState === "RUNNING" ? false : ready;
}

/// Whether the PR can land, in the words the reader needs.
export function mergeReadiness(pr: PullRequest): Readiness {
  const verdict = mergeVerdict(pr);
  const checks = summarizeChecks(pr.checks);
  // GitHub says `UNSTABLE` for a check still going as for one that failed, and
  // `CLEAN` over one it does not require, so the checks themselves settle it.
  if (checks.pending > 0 && (verdict === "unstable" || verdict === "ready")) {
    return checks.failed > 0
      ? {
          tone: "pending",
          label: "Checks not passing",
          detail: "Merging is allowed, but something is red and checks are still running.",
        }
      : { tone: "pending", label: "Checks running", detail: "Merging is allowed, but checks are still running." };
  }
  switch (verdict) {
    case "merged":
      return { tone: "neutral", label: "Merged" };
    case "closed":
      return { tone: "neutral", label: "Closed without merging" };
    case "conflict":
      return {
        tone: "conflict",
        label: "Conflicts with base",
        detail: `Resolve against ${pr.baseRefName} before merging.`,
      };
    // Saying so beats showing a merge button that fails.
    case "unknown":
      return { tone: "pending", label: "Checking mergeability…" };
    case "draft":
      return { tone: "neutral", label: "Draft", detail: "Mark ready to request review and merge." };
    case "behind":
      return {
        tone: "blocked",
        label: `Behind ${pr.baseRefName}`,
        detail: "Update the branch before merging.",
      };
    case "blocked":
      return {
        tone: "blocked",
        label: "Blocked",
        detail:
          pr.reviewDecision === "CHANGES_REQUESTED"
            ? "Changes were requested."
            : pr.reviewDecision === "REVIEW_REQUIRED"
              ? "A review is required."
              : "A required check or rule is not satisfied.",
      };
    case "unstable":
      return {
        tone: "pending",
        label: "Checks not passing",
        detail: "Merging is allowed, but something is red.",
      };
    case "ready":
      return { tone: "ready", label: "Ready to merge" };
  }
}

const STATUS = {
  merged: { tone: "neutral", label: "Merged" },
  closed: { tone: "neutral", label: "Closed" },
  conflict: { tone: "conflict", label: "Conflicts" },
  checksFailing: { tone: "pending", label: "Checks failing" },
  checksRunning: { tone: "pending", label: "Checks running" },
  draft: { tone: "neutral", label: "Draft" },
  changesRequested: { tone: "blocked", label: "Changes requested" },
  needsReview: { tone: "blocked", label: "Needs review" },
  behind: { tone: "blocked", label: "Behind base" },
  blocked: { tone: "blocked", label: "Blocked" },
  unknown: { tone: "neutral", label: "Checking…" },
  ready: { tone: "ready", label: "Ready to merge" },
} as const satisfies Record<string, Readiness>;

export type PrStatusKey = keyof typeof STATUS;

/// A pull request's state in a word or two, for a row or a card that has no
/// room for the panel's sentence. What is in the way comes first, then what is
/// still running, then what review says, then GitHub's own verdict — so a PR
/// that is both conflicting and red says conflicts, the thing to fix first.
///
/// `key` lets a surface draw a state as an icon or an action instead of its
/// words. Off the sidebar's mark rather than the panel's whole pull request,
/// since that is the read every row and card already has.
export function prStatus(
  pr: MergeState & { checksState: PrChecksState; reviewDecision: string | null },
): Readiness & { key: PrStatusKey } {
  const key = statusKey(pr);
  return { key, ...STATUS[key] };
}

function statusKey(pr: MergeState & { checksState: PrChecksState; reviewDecision: string | null }): PrStatusKey {
  const verdict = mergeVerdict(pr);
  if (verdict === "merged" || verdict === "closed" || verdict === "conflict") return verdict;
  if (pr.checksState === "FAILING") return "checksFailing";
  if (pr.checksState === "RUNNING") return "checksRunning";
  if (verdict === "draft") return "draft";
  if (pr.reviewDecision === "CHANGES_REQUESTED") return "changesRequested";
  if (pr.reviewDecision === "REVIEW_REQUIRED") return "needsReview";
  return verdict === "unstable" ? "checksFailing" : verdict;
}

type CheckSummary = {
  passed: number;
  failed: number;
  pending: number;
  total: number;
};

export function summarizeChecks(checks: PrCheck[]): CheckSummary {
  const summary: CheckSummary = { passed: 0, failed: 0, pending: 0, total: checks.length };

  for (const check of checks) {
    if (check.state === "success") summary.passed += 1;
    else if (check.state === "failure") summary.failed += 1;
    else if (check.state === "pending") summary.pending += 1;
  }

  return summary;
}

/// True while something is *visibly* in flight — a check still running, a
/// mergeability GitHub has not worked out yet.
///
/// This picks the panel's poll *rate*, not whether it polls at all. It used to
/// gate the poll outright, and that was wrong in the one window that mattered:
/// a check which has not registered yet leaves the rollup empty, exactly like a
/// repo with no CI, so a PR the app had just opened read as settled and never
/// re-asked. See `OPEN_POLL_MS`.
export function isSettling(pr: PullRequest | null): boolean {
  if (!pr || pr.state !== "OPEN") return false;
  return (
    pr.mergeable === "UNKNOWN" ||
    // The second way GitHub says "not worked out yet" — see `mergeVerdict`.
    pr.mergeStateStatus === "UNKNOWN" ||
    pr.checks.some((c) => c.state === "pending")
  );
}

const ENTITIES: Record<string, string> = {
  amp: "&",
  lt: "<",
  gt: ">",
  quot: '"',
  "#39": "'",
  nbsp: " ",
};

/// A tag's attributes. Quoted, so a tag does not end at the first `>` — an
/// `alt="Build > tests"` would otherwise leave the rest of the tag on screen.
const ATTRS = String.raw`[^>"']*(?:(?:"[^"]*"|'[^']*')[^>"']*)*`;

/// A tag. It must open with a letter, `/` or `!`, so a bare `<` in prose
/// ("if x < y") stays the word it is rather than eating the sentence to the
/// next `>`.
const TAG = new RegExp(`<[a-zA-Z/!]${ATTRS}>`, "g");

/// A markdown or HTML link, whole. An image is deliberately not one: its alt
/// text is a badge's state (`Ready`, `Failed`), which is the comment's news.
const LINKS = new RegExp(`<a\\b${ATTRS}>[\\s\\S]*?</a>|(?<!!)\\[[^\\]]*\\]\\([^)]*\\)`, "gi");

/// How much of a body the preview reads. It draws one truncated line, so the
/// tail of a long comment can say nothing — and a cap bounds the scanning these
/// patterns do over text somebody else wrote.
const PREVIEW_LIMIT = 4000;

/// One line of a comment body as plain text.
///
/// The preview is plain text in a truncating span, so the markup that would
/// have been rendered has to come off: a heading's `#` marks say nothing at one
/// line long, and a link's `(https://…)` half is usually longer than the words
/// around it and is not clickable here anyway. Bots write HTML as often as
/// markdown — a Greptile comment opens `<h2><a href="…">` — and a tag drawn
/// literally spends the whole row saying nothing.
function plain(line: string): string {
  return (
    line
      // A tag becomes a space, or the words either side of it run together.
      .replace(TAG, " ")
      .replace(/&(amp|lt|gt|quot|#39|nbsp);/g, (_, name: string) => ENTITIES[name])
      .replace(/\s+/g, " ")
      .trim()
      .replace(/^#{1,6}\s+/, "")
      .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
      .replace(/[*_`]/g, "")
      .trim()
  );
}

/// The first line worth showing, for a collapsed comment's preview.
///
/// A line that is nothing but links is skipped: bots open with a logo or a
/// "re-run" button, and its words ("Greptile") name the author the row already
/// names rather than saying what the comment found. Link text inside a sentence
/// stays, since there the words are the sentence. A body that is *only* links
/// falls back to them, a name being better than a blank row.
export function firstLine(body: string): string {
  const head = body.slice(0, PREVIEW_LIMIT);
  // Links are blanked where they stand, newlines kept, rather than each line
  // being searched on its own — an anchor wrapped across lines would otherwise
  // leave its text on a line of its own looking like prose.
  const blanked = head.replace(LINKS, (m) => m.replace(/[^\n]/g, " ")).split("\n");
  const lines = head.split("\n").map((line, i) => ({
    text: plain(line),
    prose: plain(blanked[i]),
  }));
  return (
    lines.find((l) => l.prose.length > 0)?.text ?? lines.find((l) => l.text.length > 0)?.text ?? ""
  );
}

/// What an inline thread's row calls the place it hangs — the filename and the
/// line, out of a path that carries both.
///
/// The directory goes: the pane is half a window wide and a deep path spends
/// the whole row saying where in the tree a file sits, which is the half a
/// reader who is looking at this PR already knows. The full path rides the
/// row's `title`, which is what that attribute is for here — text the app is
/// truncating rather than a fact it is hiding.
export function threadLabel(path: string): string {
  return basename(path);
}

/// Bodies as bots write them, minus the machinery they hide their state in.
///
/// Vercel opens every comment with a base64 blob on a `[vc]: #…` line and
/// several reviewers bracket their badges in HTML comments. Both are addressed
/// to GitHub rather than to a reader, and both survive into the rendered
/// markdown as a stray line of noise at the top of the card.
export function stripBotMarkers(body: string): string {
  return body
    .replace(/^\[[a-z-]+\]: #[^\n]*\n?/gim, "")
    .replace(/<!--[\s\S]*?-->/g, "")
    .trim();
}
