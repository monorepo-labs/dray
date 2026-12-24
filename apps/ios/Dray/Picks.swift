import Foundation


// MARK: Wire

struct Project: Codable, Hashable {
    let path: String
    let name: String
    var lastSelected: String
    /// The repository this checkout is of; `nil` from a server too old to say,
    /// or where it has no shared remote.
    var remote: String? = nil
    /// The space the reader filed it in, if any.
    var space: String? = nil
}

struct AgentAvailability: Decodable, Hashable {
    let harness: String
    let available: Bool
    let label: String
    let reason: String
}

struct Model: Decodable, Hashable {
    let id: String
    let label: String
    let efforts: [String]
    let defaultEffort: String?
    let supportsFast: Bool
    /// Off the shortlist by default: a pinned older generation, reachable but not offered.
    let secondary: Bool?
}

struct BranchList: Decodable {
    let current: String?
    let branches: [String]
    /// On a remote with no local copy; absent from an older server's list.
    var remoteBranches: [String]? = nil
    let defaultBase: String?
    let dirty: Int

    /// `defaultBase` by its own name: `main`, not `origin/main`.
    var defaultBranch: String? { defaultBase.flatMap { $0.split(separator: "/", maxSplits: 1).last.map(String.init) } }

    /// A repo with no remote and one branch has nothing to pick a worktree's start from.
    var offersWorktreeBase: Bool { defaultBase != nil || branches.count + (remoteBranches?.count ?? 0) > 1 }

    /// `worktreeBranchOptions`: the default branch pulled out to sit first, then local and
    /// remote-only branches. A query keeps the names holding it, those starting with it first.
    func worktreeOptions(_ query: String) -> (defaultBranch: String?, local: [String], remote: [String]) {
        let q = query.trimmingCharacters(in: .whitespaces).lowercased()
        func keep(_ b: String) -> Bool { q.isEmpty || b.lowercased().contains(q) }
        func rank(_ names: [String]) -> [String] {
            let kept = names.filter { $0 != defaultBranch && keep($0) }
            return kept.filter { $0.lowercased().hasPrefix(q) } + kept.filter { !$0.lowercased().hasPrefix(q) }
        }
        return (defaultBranch.flatMap { keep($0) ? $0 : nil }, rank(branches), rank(remoteBranches ?? []))
    }
}

struct GithubRepo: Decodable, Hashable {
    let slug: String
    let description: String?
    let path: String?
}

struct CloneProgress: Decodable {
    let slug: String
    let line: String
}

/// An agent and one of its models, picked for a bot.
struct AgentPick: Hashable {
    let harness: String
    let model: String
}

// MARK: Rules

/// The desktop composer's rules, restated since neither side can call the
/// other: `permission.ts`, `fastMode.ts` and `model.ts`. A new session runs no
/// turn yet, so nothing in `liveControls.ts` locks here.
enum Picks {
    /// `DEFAULT_MODEL_FOR`. Empty is "let the harness decide", which pi and fx
    /// answer from their own settings.
    static let defaultModel = [
        "claude_code": "opus", "codex": "gpt-6.2-sol", "pi": "", "omp": "", "fx": "", "grok": "grok-4.7",
        "opencode": "", "antigravity": "gemini-4-hydrogen",
    ]
    static let defaultEffort = "high"
    /// `AGENT_LABELS`.
    static let agentLabels = [
        "claude_code": "Claude Code", "codex": "Codex", "pi": "pi", "omp": "omp", "fx": "fx", "grok": "Grok",
        "opencode": "OpenCode", "antigravity": "Antigravity",
    ]
    /// An agent added on the server (`acp:<id>`) is named by its id here; the
    /// server's own label rides `agent_availability`.
    static func label(_ harness: String) -> String {
        agentLabels[harness] ?? (harness.hasPrefix("acp:") ? String(harness.dropFirst(4)) : harness)
    }
    static let effortLabels = ["low": "Low", "medium": "Medium", "high": "High", "xhigh": "Extra High", "max": "Max", "ultra": "Ultra"]
    static let stances = [("bypassPermissions", "Bypass permissions"), ("manual", "Ask every time"), ("plan", "Plan"), ("auto", "Auto")]

    /// `HONOURED`: absent means every stance applies.
    private static let honoured: [String: [String]] = [
        "codex": ["bypassPermissions", "manual", "auto"],
        "pi": [],
        "omp": ["manual", "auto", "plan", "bypassPermissions"],
        "fx": ["manual", "auto", "bypassPermissions"],
        "grok": ["manual", "auto", "bypassPermissions"],
        "opencode": ["manual", "auto", "plan", "bypassPermissions"],
        "antigravity": ["manual", "auto", "plan", "bypassPermissions"],
    ]

    static func honours(_ harness: String, _ mode: String) -> Bool {
        honoured[harness]?.contains(mode) ?? true
    }

    /// One honoured stance is not a menu, and pi honours none.
    static func offersStances(_ harness: String) -> Bool {
        stances.filter { honours(harness, $0.0) }.count > 1
    }

    /// `stanceFor`: what the session will actually run, which is what the index records.
    static func stanceFor(_ harness: String, _ mode: String) -> String {
        if honours(harness, mode) { return mode }
        switch harness {
        case "fx", "codex": return mode == "plan" ? "manual" : "auto"
        case "grok": return mode == "plan" ? "manual" : "bypassPermissions"
        // `dontAsk` is the only stance either misses, and the server runs it as Auto.
        case "opencode", "antigravity": return "auto"
        default: return "bypassPermissions"
        }
    }

    /// `taskStance`: a send to a task that exists. A pi task recorded `plan` keeps it, since it got
    /// there by moving from a `plan` task, which must not come out able to write.
    static func taskStance(_ harness: String, _ mode: String) -> String {
        harness == "pi" && mode == "plan" ? "plan" : stanceFor(harness, mode)
    }

    /// `liveControls.ts`'s table: what each harness carries onto a prompt sent while a turn runs.
    /// Stated a third time beside the desktop and `send_msg`'s gate; change all three together.
    private static let live: [String: Set<String>] = [
        "claude_code": ["model", "stance", "fast"], "grok": ["model", "effort", "fast"],
        "pi": ["model", "effort"], "omp": ["model", "effort"], "fx": ["model", "effort", "stance", "fast"], "codex": [],
        "opencode": ["model", "effort"], "antigravity": ["model", "effort"],
    ]

    static func lockedMidTurn(_ harness: String, _ control: String, _ busy: Bool) -> Bool {
        busy && !(live[harness]?.contains(control) ?? false)
    }

    /// `offersFast` and `fastFor` for a new session: the harness needs a route
    /// to one (pi has none) and the model a faster tier. fx alone stands with no
    /// model picked, since it decides per model itself.
    static func offersFast(_ harness: String, _ model: Model?) -> Bool {
        guard ["claude_code", "codex", "fx", "grok"].contains(harness) else { return false }
        return model?.supportsFast ?? (harness == "fx")
    }

    /// `forksIntoWorktree`: OpenCode and added agents keep a conversation in the
    /// folder it started in, so the server refuses the fork.
    static func forksIntoWorktree(_ harness: String) -> Bool {
        harness != "opencode" && !harness.hasPrefix("acp:")
    }

    /// `usableModel`: a pick this list cannot run falls to the harness's
    /// default, never to the head of the list.
    static func usableModel(_ models: [Model], _ picked: String, _ harness: String) -> String {
        if models.isEmpty || models.contains(where: { $0.id == picked }) { return picked }
        let fallback = defaultModel[harness] ?? ""
        if fallback.isEmpty { return "" }
        return models.contains { $0.id == fallback } ? fallback : models[0].id
    }

    /// `usableEffort`: the pick, else the model's default, else the app's, else the top rung.
    static func usableEffort(_ model: Model, _ remembered: String?) -> String? {
        guard !model.efforts.isEmpty else { return nil }
        for wanted in [remembered, model.defaultEffort, defaultEffort] {
            if let wanted, model.efforts.contains(wanted) { return wanted }
        }
        return model.efforts.last
    }
}

/// The last model per harness and effort per model, which `@AppStorage` cannot hold.
enum Prefs {
    static func map(_ key: String) -> [String: String] {
        UserDefaults.standard.dictionary(forKey: "new." + key) as? [String: String] ?? [:]
    }
    static func set(_ value: [String: String], _ key: String) { UserDefaults.standard.set(value, forKey: "new." + key) }
}
