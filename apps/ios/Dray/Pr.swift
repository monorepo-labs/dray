import Foundation

/// `github.rs`'s `PullRequest`. Words GitHub chooses — state, check state,
/// comment kind — stay strings, so a new one reads as unknown rather than
/// failing the list.
struct PullRequest: Decodable, Identifiable {
    let number: Int
    let title: String
    let url: String
    let state: String
    let isDraft: Bool
    let author: String
    let baseRefName: String
    var headRefName: String? = nil
    let mergeable: String
    let mergeStateStatus: String
    let reviewDecision: String?
    let checks: [PrCheck]
    let comments: [PrComment]
    let additions: Int
    let deletions: Int
    let changedFiles: Int
    var updatedAt: String? = nil

    var id: Int { number }
    var verdict: MergeVerdict {
        mergeVerdict(state: state, isDraft: isDraft, mergeable: mergeable, mergeStateStatus: mergeStateStatus)
    }
    /// Something GitHub is still working out, which sets how often an open sheet re-reads.
    var settling: Bool {
        state == "OPEN" && (mergeable == "UNKNOWN" || checks.contains { $0.state == "pending" })
    }
    var failingChecks: Int { checks.filter { $0.state == "failure" }.count }
    /// Checks running or failing on a PR that could otherwise merge: the merge button stays shut.
    var checksHold: Bool {
        state == "OPEN" && !isDraft && verdict != .conflict
            && (failingChecks > 0 || checks.contains { $0.state == "pending" })
    }
}

/// `pr_detail`'s answer, `github.rs`'s `PrDetail`: what a PR's own page shows
/// past `PullRequest`. Its own read, once per page, since adding it to the
/// polled one costs GitHub a point more each time.
struct PrDetail: Decodable {
    let body: String
    let createdAt: String
    var authorAvatar: String? = nil
    /// `color` is `rrggbb`, which `Color(trackerHex:)` reads.
    let labels: [IssueLabel]
    /// One entry per person or team, a re-request already over its old verdict.
    let reviewers: [PrReviewer]
}

/// A tracker or PR label. Here rather than in Issues.swift because Dray Island
/// compiles this file and not that one.
struct IssueLabel: Codable, Hashable {
    let name: String
    let color: String
}

struct PrReviewer: Decodable, Hashable {
    let name: String
    let avatar: String?
    /// `requested`, `approved`, `changes_requested` or `commented`; a new word reads as itself.
    let state: String
}

/// A PR description as markdown the app draws: an HTML `<img>` becomes an image
/// line of its own, since GitHub's drag-in screenshots arrive as tags, then
/// `commentText` drops the rest of the HTML and bot markers.
func prBody(_ body: String) -> String {
    let img = try! NSRegularExpression(pattern: #"<img\b[^>]*?\bsrc\s*=\s*["']([^"']+)["'][^>]*>"#, options: .caseInsensitive)
    let swapped = img.stringByReplacingMatches(in: body, range: NSRange(body.startIndex..., in: body), withTemplate: "\n![]($1)\n")
    return commentText(swapped)
}

struct PrCheck: Decodable, Hashable {
    let name: String
    let state: String
    let url: String?
}

struct PrComment: Decodable, Hashable, Identifiable {
    let author: String
    let avatar: String?
    let body: String
    let createdAt: String
    let url: String
    let kind: String
    let path: String?
    let resolved: Bool
    let replies: [PrComment]

    /// Stable across polls, so a new reply or an edit keeps an open thread
    /// open. Not the url alone: every review carries the PR's own.
    var id: String { "\(url)|\(createdAt)|\(author)" }
}

/// Why the server could not ask GitHub: `{"kind":…,"detail":…}`.
struct PrUnavailable: Decodable, Equatable {
    let kind: String
    let detail: String?

    /// The ones the reader can install or log their way out of, which keep the button.
    var keepsButton: Bool { ["no_cli", "not_authenticated", "no_glab", "glab_not_authenticated"].contains(kind) }

    /// The desktop panel's words; `other` carries `gh`'s own sentence.
    var sentence: String {
        switch kind {
        case "no_cli": "GitHub CLI (gh) is not installed on this server. Run `dray setup` there to install it."
        case "not_authenticated": "GitHub CLI is not logged in on this server. Run `gh auth login` there to see pull requests here."
        case "no_remote": "This directory has no GitHub remote."
        case "no_glab": "GitLab CLI (glab) is not installed on this server. Install it there to see merge requests here."
        case "glab_not_authenticated": "GitLab CLI is not logged in to \(detail ?? "GitLab") on this server. Run `glab auth login` there to see merge requests here."
        default: detail ?? kind
        }
    }
}

/// `work_status`'s answer, read for the branch a checkout is on.
struct WorkStatus: Decodable {
    let branch: String?
    /// Uncommitted paths: whether the Changes screen offers Uncommitted.
    var dirty: Int? = nil
}

/// The branch a session's work lands on; `sessionBranch` in `pr.ts`, whose
/// comment carries the why. HEAD wins while the session has a checkout of its
/// own, a relocated session's shared checkout never answers, and the rest is
/// the branch recorded at creation — a pull request's head for a tree made on
/// one — with `worktree-<name>` only where nothing was recorded. A tree still
/// on its own branch loses to a record naming the branch it pushed to (#1838).
func sessionBranch(branch: String?, worktreeName: String?, worktreeRemoved: Bool, observed: String?) -> String? {
    if worktreeRemoved { return branch }
    let own = worktreeName.map { "worktree-\($0)" }
    if let observed, !observed.isEmpty, !(observed == own && branch != nil) { return observed }
    return branch ?? own
}

enum MergeVerdict: Equatable {
    case merged, closed, conflict, unknown, draft, behind, blocked, unstable, ready
}

/// Why a pull request can or cannot land; `mergeVerdict` in `pr.ts`. The order
/// is the whole logic: a closed PR's merge state is stale, a conflict outranks
/// everything open, a draft is stored where the statuses below it are what
/// GitHub recomputes while it says `UNKNOWN`.
func mergeVerdict(state: String, isDraft: Bool, mergeable: String, mergeStateStatus: String) -> MergeVerdict {
    if state == "MERGED" { return .merged }
    if state == "CLOSED" { return .closed }
    if mergeable == "CONFLICTING" || mergeStateStatus == "DIRTY" { return .conflict }
    if isDraft { return .draft }
    if mergeable == "UNKNOWN" { return .unknown }
    switch mergeStateStatus {
    case "BEHIND": return .behind
    case "BLOCKED": return .blocked
    case "UNSTABLE": return .unstable
    case "UNKNOWN": return .unknown
    // `CLEAN` and `HAS_HOOKS`.
    default: return .ready
    }
}

/// The verdict in the reader's words: a label, and a line of why where one helps.
/// Checks speak before the merge state, since `BLOCKED` is usually them.
func readiness(_ pr: PullRequest) -> (label: String, detail: String?) {
    if pr.checksHold {
        let n = pr.failingChecks
        return n > 0 ? ("Checks not passing", n == 1 ? "1 check failed." : "\(n) checks failed.")
            : ("Waiting on checks", "Merge opens once they pass.")
    }
    return switch pr.verdict {
    case .merged: ("Merged", nil)
    case .closed: ("Closed without merging", nil)
    case .conflict: ("Conflicts with base", "Resolve against \(pr.baseRefName) before merging.")
    case .unknown: ("Checking mergeability…", nil)
    case .draft: ("Draft", "Mark ready to request review and merge.")
    case .behind: ("Behind \(pr.baseRefName)", "Update the branch before merging.")
    case .blocked: ("Blocked", pr.reviewDecision == "CHANGES_REQUESTED" ? "Changes were requested."
        : pr.reviewDecision == "REVIEW_REQUIRED" ? "A review is required."
        : "A required check or rule is not satisfied.")
    case .unstable: ("Checks not passing", "Merging is allowed, but something is red.")
    case .ready: ("Ready to merge", nil)
    }
}

/// A comment body as plain-ish text for markdown: bots hide state in `[vc]: #…`
/// lines and HTML comments, and write HTML as often as markdown.
func commentText(_ body: String) -> String {
    // Marker lines go whole, backticks and all, before code is split out —
    // but not inside a fence, where one is an example.
    var fenced = false
    let text = body.split(separator: "\n", omittingEmptySubsequences: false).filter { line in
        if line.hasPrefix("```") { fenced.toggle() }
        return fenced || line.range(of: #"^\[[a-z-]+\]: #"#, options: [.regularExpression, .caseInsensitive]) == nil
    }.joined(separator: "\n")
    // Code and HTML comments in one pass, whichever opens first winning, as
    // markdown reads them: code keeps its text whole (`Array<T>` is no tag),
    // and a comment goes whole even when it holds backticks.
    let spans = try! NSRegularExpression(pattern: "```[\\s\\S]*?(```|$)|<!--[\\s\\S]*?-->|`[^`\\n]*`")
    let ns = text as NSString
    var out = "", last = 0
    for m in spans.matches(in: text, range: NSRange(location: 0, length: ns.length)) {
        out += prose(ns.substring(with: NSRange(location: last, length: m.range.location - last)))
        let span = ns.substring(with: m.range)
        if !span.hasPrefix("<!--") { out += span }
        last = m.range.location + m.range.length
    }
    return (out + prose(ns.substring(from: last))).trimmingCharacters(in: .whitespacesAndNewlines)
}

private func prose(_ text: String) -> String {
    var s = text.replacingOccurrences(of: #"<[a-zA-Z/!][^>]*>"#, with: "", options: .regularExpression)
    // `&amp;` last, or `&amp;lt;` would decode twice.
    for (entity, char) in [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&nbsp;", " "), ("&amp;", "&")] {
        s = s.replacingOccurrences(of: entity, with: char)
    }
    return s
}
