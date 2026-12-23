import Foundation

// byoBoat.ts, cloudAccount.ts and SandboxesSettings.tsx, restated as Android's
// Sandboxes.kt (#2076) did: the reader's own sandbox accounts (#1861), their
// sign-ins and each project's base. Every call goes to a paired server, never a
// machine it shares: a task's sandbox holds no key.

// MARK: Wire

/// What a server holds of its key for one account. Never the key.
struct BoatAccount: Decodable, Hashable {
    let connected: Bool
    var login: String?
    /// The org the key acts in, where the provider names one.
    var org: String?
    var error: String?
}

/// One account a server holds a key for, as `sandbox_accounts` lists it.
struct SandboxAccount: Decodable, Hashable {
    let id: String
    var account: BoatAccount
}

struct BaseApp: Codable, Hashable {
    var name: String
    var path: String
    var enabled: Bool
    var build: String
    var test: String
}

/// A base's saved setup. Env values never come with it; `boat_base_reveal` reads them.
struct BaseSetup: Decodable, Hashable {
    var branch: String?
    var runtime: String?
    var install: String?
    var workspace: String?
    var apps: [BaseApp]?
    var env: [String]?
}

/// One step of a build: `waiting`, `running`, `done` or `failed`.
struct BuildStep: Decodable, Hashable {
    let name: String
    var detail: String?
    let state: String
}

/// When a base rebuilds on its own: `daily` or `weekly`, `day` Monday 0 to Sunday 6, `minute` of the day. UTC on the wire.
struct AutoRebuild: Codable, Hashable {
    var every: String
    var day: Int
    var minute: Int
}

/// An app whose build failed in a base's last build, with its last lines.
struct AppFailure: Decodable, Hashable {
    let path: String
    let error: String
}

/// A project's base, as `boat_bases` answers it.
struct BoatBase: Decodable, Hashable {
    let repo: String
    /// `setup`, `building`, `ready` or `failed`.
    var status = "setup"
    var setup: BaseSetup?
    var steps: [BuildStep]?
    var builtAt: String?
    var error: String?
    var snapshot: String?
    var kept: String?
    var dray: String?
    /// What runs while building: `build`, `auto` or `updateDray`. A string, so a new job costs nothing.
    var job: String?
    var auto: AutoRebuild?
    var failedApps: [AppFailure]?

    /// A saved base task machines start from.
    var ready: Bool { snapshot != nil || kept != nil }
    var building: Bool { status == "building" }
    /// Kept through a job on a built base: a save drops the old snapshot before the new one lands.
    var built: Bool { ready || (building && builtAt != nil) }
}

struct BoatSize: Decodable, Hashable {
    let id: String
    var name: String?
    var vcpu: Int?
    var memoryGb: Int?

    /// "4 CPU · 8 GB", the desktop's spec label.
    var label: String { (vcpu ?? 0) > 0 ? "\(vcpu!) CPU · \(memoryGb ?? 0) GB" : (name ?? id) }
}

struct BoatSizes: Decodable, Hashable {
    var sizes: [BoatSize]
    var picked: String
}

/// An agent signed in on the provider's sign-ins sandbox, as its own CLI says.
struct SignedIn: Decodable, Hashable {
    var who: String?
    var plan: String?
}

struct SignIns: Decodable, Hashable {
    var claude: SignedIn?
    var codex: SignedIn?
    var github: SignedIn?
    var grok: SignedIn?
    var fx: SignedIn?
    var pi: SignedIn?
    var opencode: SignedIn?
    var antigravity: SignedIn?
    /// Agents beyond Claude, Codex and GitHub the reader added, in the order added.
    var added: [String]?

    /// By `login.sh`'s name for the agent; `gh` is GitHub.
    func of(_ agent: String) -> SignedIn? {
        switch agent {
        case "claude": claude
        case "codex": codex
        case "gh": github
        case "grok": grok
        case "fx": fx
        case "pi": pi
        case "opencode": opencode
        case "antigravity": antigravity
        default: nil
        }
    }
}

/// One sign-in as its sheet draws it. `state`: `working`, `waiting`, `checking`, `done` or `failed`.
struct SignInProgress: Decodable, Hashable {
    let agent: String
    var step: String
    var state: String
    var url: String?
    var code: String?
    /// The page gives back a code to paste here.
    var paste: Bool?
    var error: String?
}

/// The sign-ins sandbox's Dray: every new base starts as a fork of it.
struct BoatHome: Decodable, Hashable {
    var dray: String?
    var exists: Bool?
    var updating: Bool?
    var error: String?
}

/// What `detect_cloud_setup` reads off a checkout, or `detect_cloud_setup_github` off GitHub.
struct DetectedSetup: Decodable, Hashable {
    struct App: Decodable, Hashable {
        let name: String
        let path: String
        var build: String?
        var test: String?
    }
    var runtime: String?
    var install: String?
    var workspace: String?
    var apps: [App]?
    /// Absent from a server older than it.
    var env: [String]?
}

/// One env var on the setup page: a nil `value` keeps what is saved.
struct EnvEdit: Hashable {
    var name: String
    var value: String?
}

/// The setup page's working copy, saved as `boat_base_save_setup`'s `setup`.
struct SetupEdit: Hashable {
    var branch = ""
    var runtime = ""
    var install = ""
    var workspace: String?
    var apps: [BaseApp] = []
    var env: [EnvEdit] = []
}

// MARK: Rules

enum Sandbox {
    /// Every provider, in the order the desktop draws them. Boat's calls name none, as every client before the others did.
    static let providers = ["boat", "instabox", "agent37", "e2b"]

    /// A provider's name, or an account's provider's.
    static func label(_ p: String) -> String {
        ["boat": "Boat", "instabox": "Instabox", "agent37": "Agent37", "e2b": "E2B"][provider(of: p)] ?? p
    }

    /// Whether `id` names an account: the provider's own for its first, as every key from before
    /// several were kept is, else `boat-1a2b3c4d`, which the server picks.
    static func isAccount(_ id: String) -> Bool { id.wholeMatch(of: /(boat|instabox|agent37|e2b)(-[0-9a-f]{8})?/) != nil }

    static func provider(of id: String) -> String { id.split(separator: "-").first.map(String.init) ?? id }

    /// Boat's first, then each provider's first account before its others, as the desktop orders them.
    static func rank(_ id: String) -> Int { (providers.firstIndex(of: provider(of: id)) ?? providers.count) * 2 + (id.contains("-") ? 1 : 0) }

    /// What each account is called: its org, else who the key is, else its provider; a second answering the same is numbered.
    static func names(_ accounts: [(KeyAt, BoatAccount)]) -> [KeyAt: String] {
        var seen: [String: Int] = [:]
        var out: [KeyAt: String] = [:]
        for (at, account) in accounts {
            let base = account.org ?? account.login ?? label(at.provider)
            let n = (seen[at.provider + "\u{0}" + base] ?? 0) + 1
            seen[at.provider + "\u{0}" + base] = n
            out[at] = n == 1 ? base : "\(base) \(n)"
        }
        return out
    }

    /// How New task names account `at`: its provider, with the account's own name only where two share it ("Boat · Dray 2").
    static func label(_ at: KeyAt, among accounts: [(KeyAt, BoatAccount)]) -> String {
        guard accounts.filter({ $0.0.provider == at.provider }).count > 1 else { return label(at.provider) }
        return "\(label(at.provider)) · \(names(accounts)[at] ?? label(at.provider))"
    }

    /// A Sandbox pick as saved: the server and the account, since ids are each server's own.
    static func pick(_ at: KeyAt) -> String { "\(at.server.uuidString)|\(at.account)" }

    /// The account a saved pick names among `choices`. One from before several accounts names a
    /// provider alone, its first account's id, on whichever server holds it.
    static func picked(_ saved: String, in choices: [KeyAt]) -> KeyAt? {
        let parts = saved.split(separator: "|", maxSplits: 1).map(String.init)
        guard parts.count == 2 else { return choices.first { $0.account == saved } }
        return choices.first { $0.server.uuidString == parts[0] && $0.account == parts[1] }
    }

    /// Where each provider makes an API key: Connect's Open row.
    static let keyPages = [
        "boat": "https://boat.dev/dashboard?tab=api-keys",
        "instabox": "https://dashboard.instabox.sh/api-keys",
        "agent37": "https://www.agent37.com/dashboard",
        "e2b": "https://e2b.dev/dashboard?tab=keys",
    ]

    /// The agents a base can be signed in to, as the desktop lists them: the three first, then Add agent's.
    static let baseAgents = ["claude", "codex", "gh"]
    static let moreAgents = ["pi", "fx", "grok", "opencode", "antigravity"]

    static func agentLabel(_ a: String) -> String {
        ["claude": "Claude", "codex": "Codex", "gh": "GitHub", "pi": "pi", "fx": "fx", "grok": "Grok",
         "opencode": "OpenCode", "antigravity": "Antigravity"][a] ?? a
    }

    /// The harness whose mark an agent's row draws; GitHub has none.
    static func agentHarness(_ a: String) -> String? {
        switch a {
        case "claude": "claude_code"
        case "gh": nil
        default: a
        }
    }

    private static let plans = ["prolite": "Pro Lite", "promax": "Pro Max", "edu_plus": "Edu Plus", "edu_pro": "Edu Pro"]

    /// A sign-in row's detail, "Plus · a@b.dev", or nil where none is signed in.
    static func signedInDetail(_ s: SignedIn?) -> String? {
        guard let s else { return nil }
        let plan = s.plan.map { p in plans[p] ?? (p.prefix(1).uppercased() + p.dropFirst()).replacingOccurrences(of: "_", with: " ") }
        let line = [plan, s.who].compactMap { $0 }.joined(separator: " · ")
        return line.isEmpty ? "Signed in" : line
    }

    /// Whether a base can be set up: GitHub and at least one agent signed in.
    static func basesReady(_ s: SignIns?) -> Bool {
        guard let s, s.github != nil else { return false }
        return [s.claude, s.codex, s.grok, s.fx, s.pi, s.opencode, s.antigravity].contains { $0 != nil }
    }

    /// A project's `owner/name` where its remote is GitHub, as cloud.ts's `githubSlug`.
    static func slug(_ remote: String?) -> String? {
        guard let remote, let m = remote.wholeMatch(of: /(?:www\.|ssh\.)?github\.com\/([^\/]+\/[^\/]+)/) else { return nil }
        return String(m.1)
    }

    static func same(_ a: String, _ b: String) -> Bool { a.caseInsensitiveCompare(b) == .orderedSame }

    static func repoName(_ repo: String) -> String { repo.split(separator: "/").last.map(String.init) ?? repo }

    /// The arguments a `boat_*` call adds for account `id`: the first Boat account's none, so a server from before the others reads them as it always did.
    static func args(_ id: String) -> [String: JSON] { id == "boat" ? [:] : ["provider": .string(id)] }

    /// The CLI release the other providers came in: an older server ignores `provider` and acts on Boat.
    static let since = "0.30.0"
    /// The release several accounts on one provider came in: `sandbox_accounts`, `sandbox_add`, an account id in `provider`.
    static let accountsSince = "0.30.2"
    /// The release Update Dray and auto rebuilds came in (#1959).
    static let upkeepSince = "0.27.0"

    /// Whether a server on `release` predates `since`. None said (the Mac app, a dev build) never does.
    static func older(_ release: String?, than since: String) -> Bool {
        guard let release else { return false }
        let base = release.split(separator: "-").first.map(String.init) ?? release
        return base.compare(since, options: .numeric) == .orderedAscending
    }

    /// Whether a server on `release` can't act on account `id`: it would take another provider for Boat, or refuse a second account.
    static func tooOld(_ id: String, _ release: String?) -> Bool {
        id == "boat" ? false : older(release, than: id.contains("-") ? accountsSince : since)
    }

    /// Whether a sandbox's Dray is older than `latest`. One that says none predates saying, so is behind anything out.
    static func behind(_ have: String?, _ latest: String?) -> Bool {
        guard let latest else { return false }
        guard let have else { return true }
        return Releases.behind(have, latest)
    }

    /// The checkout `clone_github_repo` made for `slug`: by remote, else by folder name.
    static func cloned(_ list: [Project], _ slug: String) -> Project? {
        let folder = "/" + repoName(slug)
        return list.first { Self.slug($0.remote).map { same($0, slug) } == true }
            ?? list.first { p in
                var path = p.path
                while path.hasSuffix("/") { path.removeLast() }
                return path.hasSuffix(folder)
            }
    }

    /// The repos a provider's page lists: every project's GitHub repo and every base, GitHub's casing kept, by name.
    static func repos(_ remotes: [String?], _ bases: [BoatBase]) -> [String] {
        var out: [String] = []
        for s in remotes.map(slug) + bases.map(\.repo) {
            if let s, !out.contains(where: { same($0, s) }) { out.append(s) }
        }
        return out.sorted { repoName($0).lowercased() < repoName($1).lowercased() }
    }

    /// The setup page's starting point, cloudAccount.ts's `withDetected`: what is saved, with what the
    /// checkout says filling what nothing saved yet, and which fields that filled.
    static func withDetected(_ saved: BaseSetup?, _ found: DetectedSetup?) -> (SetupEdit, Set<String>) {
        var detected = Set<String>()
        func pick(_ key: String, _ mine: String?, _ theirs: String?) -> String {
            if let mine, !mine.isEmpty { return mine }
            if let theirs, !theirs.isEmpty { detected.insert(key) }
            return theirs ?? ""
        }
        var apps = saved?.apps ?? []
        for app in found?.apps ?? [] {
            if let at = apps.firstIndex(where: { $0.path == app.path }) {
                apps[at].build = pick("\(app.path):build", apps[at].build, app.build)
                apps[at].test = pick("\(app.path):test", apps[at].test, app.test)
            } else {
                let build = app.build ?? "", test = app.test ?? ""
                if !build.isEmpty { detected.insert("\(app.path):build") }
                if !test.isEmpty { detected.insert("\(app.path):test") }
                apps.append(BaseApp(name: app.name, path: app.path, enabled: !build.isEmpty || !test.isEmpty, build: build, test: test))
            }
        }
        var env = (saved?.env ?? []).map { EnvEdit(name: $0, value: nil) }
        // A name the repo's env example lists and nothing saved yet, its value left to fill.
        for name in found?.env ?? [] where !env.contains(where: { $0.name == name }) { env.append(EnvEdit(name: name, value: "")) }
        let setup = SetupEdit(branch: saved?.branch ?? "", runtime: pick("runtime", saved?.runtime, found?.runtime),
                              install: pick("install", saved?.install, found?.install),
                              workspace: saved?.workspace ?? found?.workspace, apps: apps, env: env)
        return (setup, detected)
    }

    /// A pasted `.env`'s variables, a later line winning and quotes stripped, as cloudAccount.ts's `parseDotenv`.
    static func parseDotenv(_ text: String) -> [EnvEdit] {
        var names: [String] = []
        var values: [String: String] = [:]
        for raw in text.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline) {
            var line = raw.trimmingCharacters(in: .whitespaces)
            if line.hasPrefix("export ") { line = String(line.dropFirst(7)).trimmingCharacters(in: .whitespaces) }
            guard !line.isEmpty, !line.hasPrefix("#"), let eq = line.firstIndex(of: "="), eq != line.startIndex else { continue }
            let name = line[..<eq].trimmingCharacters(in: .whitespaces)
            guard name.wholeMatch(of: /[A-Za-z_][A-Za-z0-9_]*/) != nil else { continue }
            var value = line[line.index(after: eq)...].trimmingCharacters(in: .whitespaces)
            if let q = value.first, q == "\"" || q == "'", value.count > 1, value.last == q {
                value = String(value.dropFirst().dropLast())
            } else {
                value = value.replacing(/\s+#.*$/, with: "")
            }
            if values[name] == nil { names.append(name) }
            values[name] = value
        }
        return names.map { EnvEdit(name: $0, value: values[$0]) }
    }

    /// A new schedule starts at 03:00 on a Monday, the quiet end of the week.
    static let autoStart = AutoRebuild(every: "daily", day: 0, minute: 3 * 60)
    static let weekdays = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"]

    static func clock(_ minute: Int) -> String { String(format: "%02d:%02d", minute / 60, minute % 60) }

    /// A local schedule as a base row says it: "Daily 03:00", "Mon 03:00".
    static func autoLabel(_ a: AutoRebuild) -> String {
        "\(a.every == "daily" ? "Daily" : String(weekdays[a.day].prefix(3))) \(clock(a.minute))"
    }

    /// Moves a schedule between zones on this week's dates, so a time crossing midnight moves its day.
    private static func shift(_ s: AutoRebuild, from: TimeZone, to: TimeZone, today: Date) -> AutoRebuild {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = from
        let start = cal.startOfDay(for: today)
        let monday = cal.date(byAdding: .day, value: -((cal.component(.weekday, from: start) + 5) % 7) + s.day, to: start)!
        var parts = cal.dateComponents([.year, .month, .day], from: monday)
        parts.hour = s.minute / 60
        parts.minute = s.minute % 60
        let at = cal.date(from: parts)!
        cal.timeZone = to
        let wd = cal.component(.weekday, from: at)
        return AutoRebuild(every: s.every, day: (wd + 5) % 7, minute: cal.component(.hour, from: at) * 60 + cal.component(.minute, from: at))
    }

    /// The reader's local day and time as the server's UTC schedule.
    static func toUtc(_ local: AutoRebuild, zone: TimeZone = .current, today: Date = .now) -> AutoRebuild {
        shift(local, from: zone, to: TimeZone(identifier: "UTC")!, today: today)
    }

    /// The server's UTC schedule as the reader's local day and time.
    static func toLocal(_ utc: AutoRebuild, zone: TimeZone = .current, today: Date = .now) -> AutoRebuild {
        shift(utc, from: TimeZone(identifier: "UTC")!, to: zone, today: today)
    }

    /// Fix's brief for a failed app (#2015), baseFix.ts's `baseFixPrompt`: mend the base with `dray sandbox`.
    static func fixPrompt(repo: String, app: BaseApp, error: String) -> String {
        let sandbox = "dray sandbox"
        return [
            "\(app.name) (\(app.path == "." ? "the repo's root" : app.path)) failed to build in the Boat sandbox base for \(repo).",
            "",
            "Its build command: `\(app.build)`",
            "",
            "The error from the base build:",
            "```",
            error.trimmingCharacters(in: .whitespacesAndNewlines),
            "```",
            "",
            "Work out what the base is missing, a system package, a setup step or a wrong command, and fix the base's setup with `\(sandbox) base set \(repo) …`; `\(sandbox) base show \(repo)` shows it. A system package goes in --install, before the project's own install. Then rebuild with `\(sandbox) base build \(repo) --no-wait` and follow it with `\(sandbox) base wait \(repo) --max-minutes 1` until it ends, again until \(app.name) builds. Change the project's own code only where the build itself is broken, and say so.",
        ].joined(separator: "\n")
    }
}

// MARK: Store

/// One sandbox account on one paired server: where its key, bases and sizes live.
struct KeyAt: Hashable {
    let server: UUID
    let account: String
    var provider: String { Sandbox.provider(of: account) }
}

/// byoBoat.ts for the phone: every sandbox account on the paired servers, several on
/// one provider included (#2116), the server holding each key, and that key's bases,
/// sizes, sign-ins and sign-ins sandbox.
@MainActor @Observable
final class Sandboxes {
    private let store: Store
    var accounts: [KeyAt: BoatAccount] = [:]
    var bases: [KeyAt: [BoatBase]] = [:]
    var sizes: [KeyAt: BoatSizes] = [:]
    var signIns: [KeyAt: SignIns] = [:]
    var home: [KeyAt: BoatHome] = [:]
    /// Providers a server is too old to tell apart from Boat.
    var tooOld: Set<KeyAt> = []
    /// Servers asked for every account they hold, so New task asks each once.
    private var asked: Set<UUID> = []
    /// The build a Build base started, watched on its provider's page.
    var watching: Watch?

    struct Watch: Equatable {
        let at: KeyAt
        let repo: String
    }

    init(store: Store) { self.store = store }

    /// Paired servers up now, the only ones a key can be on.
    var servers: [UUID] { store.live.filter { $0.via == nil && store.serverState[$0.id] == .connected }.map(\.id) }

    /// Whether account `at` holds a key on a server up now.
    func holds(_ at: KeyAt) -> Bool { servers.contains(at.server) && accounts[at]?.connected == true }

    /// Accounts with a key on some paired server, in the desktop's order, then the servers'.
    /// Ids are each server's own, so two servers can each hold a `boat`.
    var connected: [KeyAt] {
        let order = servers
        return accounts.keys.filter(holds).sorted {
            (Sandbox.rank($0.account), $0.account, order.firstIndex(of: $0.server) ?? 0)
                < (Sandbox.rank($1.account), $1.account, order.firstIndex(of: $1.server) ?? 0)
        }
    }

    /// Each connected account with what its server says of it: what names it.
    var named: [(KeyAt, BoatAccount)] { connected.compactMap { at in accounts[at].map { (at, $0) } } }

    /// Servers `provider`'s Add can keep a key on: one that takes a new account, or an older one
    /// whose single key for it is free, connected the way it always was.
    func addable(_ provider: String) -> [UUID] {
        servers.filter {
            !Sandbox.older(release($0), than: Sandbox.accountsSince)
                || (!Sandbox.tooOld(provider, release($0)) && accounts[KeyAt(server: $0, account: provider)]?.connected != true)
        }
    }

    /// Whether every paired server up now has been asked, so a page can tell none from not yet.
    var read: Bool { servers.allSatisfy(asked.contains) }

    /// How New task names account `at`.
    func label(_ at: KeyAt) -> String { Sandbox.label(at, among: named) }

    /// The CLI release a server's welcome named; the Mac app's server names its app version instead.
    func release(_ server: UUID) -> String? {
        guard let w = store.connection(server)?.welcome, !w.isApp else { return nil }
        return w.release
    }

    /// The checkout of `repo` a server holds, by its GitHub remote.
    func checkout(of repo: String, on server: UUID) -> Project? {
        (store.projects[server] ?? []).first { Sandbox.slug($0.remote).map { Sandbox.same($0, repo) } == true }
    }

    private func call<T: Decodable>(_ at: KeyAt, _ cmd: String, _ args: [String: JSON] = [:], as: T.Type = T.self,
                                    timeout: Duration = .seconds(60)) async throws -> T {
        try await store.call(at.server, cmd, args.merging(Sandbox.args(at.account)) { a, _ in a }, timeout: timeout)
    }

    /// One account on one server: its connection, and with a key, its bases and sizes.
    func read(_ at: KeyAt) async {
        if Sandbox.tooOld(at.account, release(at.server)) {
            tooOld.insert(at)
            accounts[at] = nil
            return
        }
        tooOld.remove(at)
        // A server from before sandboxes answers `unknown command`: no key there.
        accounts[at] = (try? await call(at, "boat_account", as: BoatAccount.self)) ?? BoatAccount(connected: false)
        await readKeyed(at)
    }

    private func readKeyed(_ at: KeyAt) async {
        guard accounts[at]?.connected == true else {
            bases[at] = nil
            sizes[at] = nil
            return
        }
        await readBases(at)
        if let s = try? await call(at, "boat_sizes", as: BoatSizes.self) { sizes[at] = s }
    }

    /// Everything a provider's page draws: the account and bases, its sign-ins and sign-ins sandbox.
    func readPage(_ at: KeyAt) async {
        await read(at)
        guard accounts[at]?.connected == true else { return }
        await readSignIns(at)
        await readHome(at)
    }

    /// Every account `server` holds, through `sandbox_accounts`. A server from before several
    /// accounts is asked for each provider's one, as before.
    func readServer(_ server: UUID) async {
        let listed: [SandboxAccount]? = Sandbox.older(release(server), than: Sandbox.accountsSince) ? nil
            : try? await store.call(server, "sandbox_accounts")
        if let listed {
            let held = listed.filter { Sandbox.isAccount($0.id) }
            // One removed elsewhere leaves the list.
            for at in accounts.keys where at.server == server && !held.contains(where: { $0.id == at.account }) {
                accounts[at] = nil
                bases[at] = nil
                sizes[at] = nil
            }
            tooOld = tooOld.filter { $0.server != server }
            await withTaskGroup(of: Void.self) { g in
                for a in held {
                    let at = KeyAt(server: server, account: a.id)
                    accounts[at] = a.account
                    g.addTask { await self.readKeyed(at) }
                }
            }
        } else {
            await withTaskGroup(of: Void.self) { g in
                for p in Sandbox.providers { g.addTask { await self.read(KeyAt(server: server, account: p)) } }
            }
        }
        asked.insert(server)
    }

    /// Every account on every paired server, at once.
    func readAll() async {
        await withTaskGroup(of: Void.self) { g in
            for s in servers { g.addTask { await self.readServer(s) } }
        }
    }

    /// Only the servers not read yet: what New task needs to offer a sandbox, without asking again on every open.
    func readUnread() async {
        await withTaskGroup(of: Void.self) { g in
            for s in servers where !asked.contains(s) { g.addTask { await self.readServer(s) } }
        }
    }

    func readBases(_ at: KeyAt) async {
        if let list = try? await call(at, "boat_bases", as: [BoatBase].self) { bases[at] = list }
    }

    func readSignIns(_ at: KeyAt) async {
        if let s = try? await call(at, "boat_sign_ins", as: SignIns.self) { signIns[at] = s }
    }

    func readHome(_ at: KeyAt) async {
        if let h = try? await call(at, "boat_home", as: BoatHome.self) { home[at] = h }
    }

    /// Replaces account `at`'s key, or connects a provider's first account as before several.
    func connect(_ at: KeyAt, key: String) async throws {
        _ = try await call(at, "boat_connect", ["key": .string(key)], as: JSON.self)
        await readServer(at.server)
    }

    /// Keeps `key` on `server` as a new account of `provider`'s. The server picks the id, since only it
    /// knows every account it holds; one from before several takes it as the provider's single key.
    func add(_ server: UUID, provider: String, key: String) async throws {
        if Sandbox.older(release(server), than: Sandbox.accountsSince) {
            return try await connect(KeyAt(server: server, account: provider), key: key)
        }
        let _: SandboxAccount = try await store.call(server, "sandbox_add", ["key": .string(key), "provider": .string(provider)])
        await readServer(server)
    }

    func disconnect(_ at: KeyAt) async throws {
        _ = try await call(at, "boat_disconnect", as: JSON.self)
        await readServer(at.server)
    }

    /// Starts a build from the saved setup: on the base there is, else fresh from the sign-ins.
    func build(_ at: KeyAt, _ repo: String, current: Bool) async throws {
        keep(at, try await call(at, "boat_base_build", ["repo": .string(repo), "current": .bool(current)]))
    }

    func cancel(_ at: KeyAt, _ repo: String) async throws {
        keep(at, try await call(at, "boat_base_cancel", ["repo": .string(repo)]))
    }

    func updateDray(_ at: KeyAt, _ repo: String, latest: String) async throws {
        keep(at, try await call(at, "boat_base_update_dray", ["repo": .string(repo), "channel": "stable", "atLeast": .string(latest)]))
    }

    /// `auto` is UTC, as the server keeps it; nil turns it off.
    func setAuto(_ at: KeyAt, _ repo: String, _ auto: AutoRebuild?) async throws {
        let sent: JSON = auto.map { .object(["every": .string($0.every), "day": JSON($0.day), "minute": JSON($0.minute)]) } ?? .null
        keep(at, try await call(at, "boat_base_set_auto", ["repo": .string(repo), "auto": sent]))
    }

    /// Saves the setup page's copy; a nil env value keeps the saved one.
    func saveSetup(_ at: KeyAt, _ repo: String, _ s: SetupEdit) async throws {
        let apps: [JSON] = s.apps.map {
            .object(["name": .string($0.name), "path": .string($0.path), "enabled": .bool($0.enabled), "build": .string($0.build), "test": .string($0.test)])
        }
        let env: [JSON] = s.env.filter { !$0.name.trimmingCharacters(in: .whitespaces).isEmpty }.map {
            .object(["name": .string($0.name.trimmingCharacters(in: .whitespaces)), "value": JSON($0.value)])
        }
        let setup: JSON = .object([
            "branch": .string(s.branch.trimmingCharacters(in: .whitespaces)), "runtime": .string(s.runtime),
            "install": .string(s.install), "workspace": JSON(s.workspace), "apps": .array(apps), "env": .array(env),
        ])
        keep(at, try await call(at, "boat_base_save_setup", ["repo": .string(repo), "setup": setup]))
    }

    /// Every saved env value of `repo`'s base, by name, read only when the reader asks to see one.
    func reveal(_ at: KeyAt, _ repo: String) async throws -> [String: String] {
        try await call(at, "boat_base_reveal", ["repo": .string(repo)])
    }

    /// The repos the sign-ins sandbox's GitHub login reaches.
    func githubRepos(_ at: KeyAt) async throws -> [GithubRepo] {
        try await call(at, "boat_github_repos", timeout: .seconds(120))
    }

    /// A repo's setup read off a checkout on the key's server where it has one, else off GitHub there.
    func detect(_ at: KeyAt, _ repo: String) async throws -> DetectedSetup {
        if let c = checkout(of: repo, on: at.server) {
            return try await store.call(at.server, "detect_cloud_setup", ["path": .string(c.path)])
        }
        return try await store.call(at.server, "detect_cloud_setup_github", ["repo": .string(repo)], timeout: .seconds(120))
    }

    func updateHomeDray(_ at: KeyAt, latest: String) async throws {
        home[at] = try await call(at, "boat_home_update_dray", ["channel": "stable", "atLeast": .string(latest)], as: BoatHome.self)
    }

    func signInStart(_ at: KeyAt, _ agent: String) async throws -> SignInProgress {
        try await call(at, "boat_sign_in_start", ["agent": .string(agent)], timeout: .seconds(600))
    }

    func signInProgress(_ at: KeyAt) async throws -> SignInProgress? { try await call(at, "boat_sign_in_progress") }

    func signInCode(_ at: KeyAt, _ code: String) async throws { _ = try await call(at, "boat_sign_in_code", ["code": .string(code)], as: JSON.self) }

    func signInCancel(_ at: KeyAt) async { _ = try? await call(at, "boat_sign_in_cancel", as: JSON.self) }

    /// The size new tasks get, kept by the key's server so the desktop and its bots get it too.
    func pickSize(_ at: KeyAt, _ size: String) async throws {
        sizes[at]?.picked = size
        do {
            _ = try await call(at, "boat_set_size", ["size": .string(size)], as: JSON.self)
        } catch {
            await read(at)
            throw error
        }
    }

    /// A build's answer replaces its base's row, or adds one for a repo set up just now.
    private func keep(_ at: KeyAt, _ base: BoatBase?) {
        guard let base else { return }
        var list = bases[at] ?? []
        if let i = list.firstIndex(where: { Sandbox.same($0.repo, base.repo) }) { list[i] = base } else { list.append(base) }
        bases[at] = list
    }

    /// Where a placement is, for the dock: starting the machine, then cloning onto it.
    enum Step { case starting, cloning }

    /// `slug`'s checkout on `server`, cloned there where it has none: where Fix's task runs.
    func checkout(_ server: UUID, _ slug: String) async throws -> String {
        if let c = checkout(of: slug, on: server) { return c.path }
        let list: [Project] = try await store.call(server, "clone_github_repo", ["slug": .string(slug)], timeout: .seconds(600))
        store.attached(server, list)
        guard let made = Sandbox.cloned(list, slug) else { throw DrayError("The clone of \(slug) didn't list") }
        return made.path
    }

    /// A fresh sandbox on account `at` for one task in `slug`, the project cloned there: the server holding
    /// the key makes it and shares it here, as it does for the desktop (#1957). Answers the machine's
    /// server and the clone's path. A machine that fails to clone is dropped.
    func place(_ at: KeyAt, _ slug: String, step: (Step) -> Void) async throws -> (server: UUID, path: String) {
        let label = self.label(at)
        guard holds(at) else { throw DrayError("No \(label) key on a connected server") }
        let key = at.server
        step(.starting)
        let machine: String
        do {
            // Minutes from a cold image; the server deletes a machine that never answers, so a retry starts clean.
            let size = sizes[at]?.picked
            machine = try await call(at, "boat_start_machine", ["repo": .string(slug), "size": JSON(size?.isEmpty == false ? size : nil)],
                                     timeout: .seconds(900))
        } catch {
            // A refused size moves the saved one.
            if let s = try? await call(at, "boat_sizes", as: BoatSizes.self) { sizes[at] = s }
            throw DrayError("Couldn't start the \(label) machine: \(error.localizedDescription)")
        }
        step(.cloning)
        do {
            let server = try await store.awaitShared(parent: key, machine: machine)
            let list: [Project] = try await store.call(server, "clone_github_repo", ["slug": .string(slug)], timeout: .seconds(600))
            store.attached(server, list)
            guard let made = Sandbox.cloned(list, slug) else { throw DrayError("the machine didn't list it afterwards") }
            return (server, made.path)
        } catch {
            _ = try? await store.call(key, "boat_drop", ["id": .string(machine)], as: JSON.self)
            throw DrayError("Couldn't clone \(slug) onto its \(label) machine: \(error.localizedDescription)")
        }
    }
}
