import SwiftUI
import ThinkingOrbs
import UIKit

// MARK: New task

extension SessionKey {
    /// The new task's draft: one for the app, so a closed dock keeps what was
    /// said and dictation has a draft to land in.
    static let newSession = SessionKey(server: UUID(uuid: (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)), id: "new")
}

/// The voice dock's picks and the send that starts a task on them: the desktop
/// composer's rules (`Picks`), cut to what the dock offers — agent and model,
/// effort, project, machine, worktree and stance. The last picks are the
/// defaults next time.
@MainActor @Observable
final class NewTask {
    private let store: Store
    /// A project by name, so one repo checked out on two machines is one pick.
    var projectName: String? = UserDefaults.standard.string(forKey: "new.project") {
        didSet { UserDefaults.standard.set(projectName, forKey: "new.project") }
    }
    /// One of two same-named projects on a machine, by path; `nil` where the name is enough.
    var projectPath: String?
    /// The machine picked; `nil` or one not connected takes the first holding the last project.
    var pickedServer: UUID? = UserDefaults.standard.string(forKey: "new.server").flatMap(UUID.init(uuidString:)) {
        didSet { UserDefaults.standard.set(pickedServer?.uuidString, forKey: "new.server") }
    }
    var harness = UserDefaults.standard.string(forKey: "new.harness") ?? "claude_code" {
        didSet { UserDefaults.standard.set(harness, forKey: "new.harness") }
    }
    var stance = UserDefaults.standard.string(forKey: "new.stance") ?? "auto" {
        didSet { UserDefaults.standard.set(stance, forKey: "new.stance") }
    }
    var fast = UserDefaults.standard.bool(forKey: "new.fast") {
        didSet { UserDefaults.standard.set(fast, forKey: "new.fast") }
    }
    var worktree = UserDefaults.standard.bool(forKey: "new.worktree") {
        didSet { UserDefaults.standard.set(worktree, forKey: "new.worktree") }
    }
    /// The branch a worktree starts on, held with the checkout it was picked in so it
    /// never follows the reader to another project; `nil` is the default branch.
    private var basePick: (place: String, branch: String)?
    var worktreeBase: String? {
        get { basePick?.place == place ? basePick?.branch : nil }
        set { basePick = newValue.map { (place, $0) } }
    }
    /// The sandbox account each project's new tasks go to, by project name; none is the machine picked.
    /// Saved as `Sandbox.pick`; one from before several accounts names a provider alone.
    private var sandboxPicks = Prefs.map("sandboxes")
    /// Where a sandbox placement is while Start waits on it.
    private(set) var placing: Sandboxes.Step?
    let sandboxes: Sandboxes
    private var modelPicks = Prefs.map("models")
    private var effortPicks = Prefs.map("efforts")
    private(set) var modelId = ""
    private var agents: [UUID: [AgentAvailability]] = [:]
    private var models: [String: [Model]] = [:]
    /// Lists that failed to read: not cached, so asking again retries, and no
    /// longer holding Start, since an empty list lets the pick stand.
    private var modelsFailed: Set<String> = []
    /// Machines whose agents could not be read; not cached, so the next load asks again.
    private var agentsFailed: Set<UUID> = []
    private(set) var sending = false
    /// True while a send clones the project onto a machine without it.
    private(set) var cloning = false
    /// What each machine's `gh` last said about a repo, by `server|slug`: `ok`, `no_cli`,
    /// `not_authenticated`, `no_access` or `unknown`. A sign-in there moves it unannounced, so it goes stale.
    private var access: [String: (kind: String, at: Date)] = [:]
    /// The last start while nothing has said it landed: a retry of the same words on the same picks asks
    /// first, or a lost reply runs the task twice.
    private var unsure: (key: SessionKey, text: String, files: [UUID], picks: String)?
    /// The draft being saved, on one id across retries, which the server saves over.
    private var saving: (id: String, text: String)?
    /// Why the last start or save failed, said under the orb.
    var failure: String?
    /// The draft this text came from, removed once it starts or is saved again.
    var draftId: (server: UUID, id: String)?

    init(store: Store) {
        self.store = store
        sandboxes = Sandboxes(store: store)
    }

    var text: String {
        get { store.drafts[.newSession] ?? "" }
        set { store.drafts[.newSession] = newValue.isEmpty ? nil : newValue }
    }
    var hasText: Bool { !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    /// Something to start on: words, or what is attached alone.
    var hasWork: Bool { hasText || !Attachments.shared.items(.newSession).isEmpty }
    /// Where attachments go as they are picked; a sandbox task's machine is not made until Start. Nor
    /// to one standing in while the picked one is away, which only Start says to use.
    var uploadServer: UUID? {
        let standIn = bot == nil && server != pickedServer && store.live.contains { $0.id == pickedServer }
        return sandbox == nil && !standIn ? server : nil
    }

    var connected: [Server] { store.live.filter { store.serverState[$0.id] == .connected } }

    /// The server comes first and the project is picked from what it holds, so a
    /// machine with nothing attached yet is still a place to start: it attaches one.
    var server: UUID? {
        // A bot's folder is on its own machine: down, there is nowhere to send, never another machine.
        if let bot { return connected.contains { $0.id == bot.server } ? bot.server : nil }
        return connected.first { $0.id == pickedServer }?.id
            ?? connected.first { s in (store.projects[s.id] ?? []).contains { $0.name == projectName } }?.id
            ?? connected.first?.id
    }
    /// The picked server's projects by name, newest pick first.
    var projectNames: [String] {
        var seen = Set<String>()
        return held.sorted { $0.lastSelected > $1.lastSelected }.map(\.name).filter { seen.insert($0).inserted }
    }
    private var held: [Project] { server.flatMap { store.projects[$0] } ?? [] }
    /// The picked project where this server has it or can clone it, else the one picked last here.
    var project: String? {
        bot?.bot.name ?? (attachRemote != nil ? projectName : nil)
            ?? projectName.flatMap { projectNames.contains($0) ? $0 : nil } ?? projectNames.first
    }

    /// The picked project's `github.com/owner/name` where the picked machine lacks it:
    /// a send clones it there first, the desktop's attach pick (#2251).
    var attachRemote: String? {
        guard bot == nil, let server, let projectName, !projectNames.contains(projectName), own(server) else { return nil }
        return githubRemote(projectName)
    }
    var attachSlug: String? { Sandbox.slug(attachRemote) }
    /// The stand-in path a draft saved on an attach pick carries; the server clones it on start.
    private var attachPath: String? { attachRemote.map { "/:attach/" + $0 } }

    /// Whether `server` would take the shown project as an attach pick, for the machine menu.
    func lacksProject(_ server: UUID) -> Bool {
        guard bot == nil, let name = project, own(server), githubRemote(name) != nil else { return false }
        return !(store.projects[server] ?? []).contains { $0.name == name }
    }

    /// A machine paired here, not one reached through another server, as the desktop lists them.
    private func own(_ server: UUID) -> Bool { connected.contains { $0.id == server && $0.via == nil } }

    /// The GitHub remote of the project named `name`, read off any machine holding it.
    private func githubRemote(_ name: String) -> String? {
        store.live.lazy.compactMap { s in
            (self.store.projects[s.id] ?? []).first { $0.name == name && Sandbox.slug($0.remote) != nil }?.remote
        }.first
    }
    var cwd: String? {
        if let bot { return bot.bot.path }
        let named = held.filter { $0.name == project }
        return named.first { $0.path == projectPath }?.path ?? named.first?.path
    }
    /// The checkout the picks speak for.
    var place: String { "\(server?.uuidString ?? "")|\(cwd ?? "")" }

    /// The picked project's GitHub repo: a sandbox clones it, so a project with none gets no sandbox.
    var slug: String? { bot != nil ? nil : Sandbox.slug(held.first { $0.path == cwd }?.remote) ?? attachSlug }
    /// Accounts a task here could start on: a GitHub project, and a key on some paired server.
    var sandboxChoices: [KeyAt] { slug == nil ? [] : sandboxes.connected }
    /// The account this project's next task starts on, or nil for the picked machine.
    var sandbox: KeyAt? { project.flatMap { sandboxPicks[$0] }.flatMap { Sandbox.picked($0, in: sandboxChoices) } }

    func pickSandbox(_ at: KeyAt?) {
        guard let project else { return }
        sandboxPicks[project] = at.map(Sandbox.pick)
        Prefs.set(sandboxPicks, "sandboxes")
    }

    /// The project menu: a name per repo, split by folder where the server holds two of that name.
    var projectChoices: [ProjectChoice] {
        (attachRemote != nil ? projectName.map { [ProjectChoice(name: $0, path: nil)] } ?? [] : []) + projectNames.flatMap { name -> [ProjectChoice] in
            let paths = held.filter { $0.name == name }.map(\.path)
            return paths.count > 1 ? paths.map { ProjectChoice(name: name, path: $0) } : [ProjectChoice(name: name, path: nil)]
        }
    }
    var projectChoice: ProjectChoice? {
        projectChoices.first { $0.name == project && $0.path == cwd } ?? projectChoices.first { $0.name == project && $0.path == nil }
    }

    /// A new server keeps the project by name where it has one, as the old pick did across machines.
    /// A bot with no chat yet: the send goes to its folder, which is what starts
    /// the chat, the desktop's empty composer aimed at a bot. Any other pick leaves it.
    var bot: (server: UUID, bot: Bot)?

    func aim(at bot: Bot, on server: UUID) {
        self.bot = (server, bot)
    }

    func pick(server: UUID?) {
        // A machine the menu marked as lacking the shown project takes that project, even one
        // only shown as the old machine's first; any other switch keeps the reader's own pick.
        if let server, lacksProject(server), let shown = project { projectName = shown }
        bot = nil
        pickedServer = server
        projectPath = nil
    }

    func pick(_ choice: ProjectChoice?) {
        guard let choice else { return }
        // The menu lists the bot's machine's projects, so leaving the bot stays on that machine.
        if let bot { pickedServer = bot.server }
        bot = nil
        projectName = choice.name
        projectPath = choice.path
    }

    /// Opens a saved draft with the picks it was saved on, so starting it or saving it again keeps them.
    func open(_ draft: DraftItem, on server: UUID) {
        // Each draft's own files, never the last one's.
        if let draftId { Attachments.shared.move(.newSession, to: Self.tray(draftId)) }
        Attachments.shared.move(Self.tray((server, draft.id)), to: .newSession)
        bot = nil
        text = draft.prompt
        draftId = (server, draft.id)
        if let name = draft.project { projectName = name }
        projectPath = draft.projectPath
        pickedServer = server
        if let h = draft.harness { harness = h }
        if let m = draft.model {
            pickModel(m)
            if let e = draft.effort { pickEffort(e) }
        }
        if let p = draft.permissionMode { stance = p }
        if let f = draft.fast { fast = f }
        if let w = draft.useWorktree { worktree = w }
        // Held with the draft's own folder, not whatever `cwd` resolves to before the server's projects land.
        basePick = draft.base.map { ("\(server.uuidString)|\(draft.projectPath ?? cwd ?? "")", $0) }
    }

    private var modelsKey: String { "\(server?.uuidString ?? "")|\(harness)" }
    var list: [Model] { models[modelsKey] ?? [] }
    var model: Model? { list.first { $0.id == modelId } }
    var effort: String? { model.map { Picks.usableEffort($0, effortPicks[modelId]) } ?? effortPicks[modelId] }
    var available: [AgentAvailability] { server.flatMap { agents[$0] } ?? [] }
    private var agent: AgentAvailability? { available.first { $0.harness == harness } }
    var stanceLabel: String { Picks.stances.first { $0.0 == Picks.stanceFor(harness, stance) }?.1 ?? "Auto" }

    var ready: Bool {
        // An unread availability lets Start stand: `send_msg` refuses a missing agent itself, in words.
        !sending && hasWork && Attachments.shared.ready(.newSession, on: uploadServer) && (cwd != nil || attachRemote != nil) && !attachBlocked && (agent?.available == true || server.map(agentsFailed.contains) == true)
            && (models[modelsKey] != nil || modelsFailed.contains(modelsKey))
    }

    // MARK: Repo access

    /// Whether an answer means a clone there can't work. `unknown`, or a server too old to ask, sends and lets the clone say why.
    static func blocks(_ kind: String?) -> Bool { ["no_cli", "not_authenticated", "no_access"].contains(kind ?? "") }

    /// What the picked machine's `gh` last said about the attach pick's repo; nil until asked.
    var attachAccess: String? {
        guard let server, let slug = attachSlug else { return nil }
        return access[accessKey(server, slug)]?.kind
    }
    /// A sandbox clones on a machine of its own, so only the picked machine's own clone is held.
    var attachBlocked: Bool { sandbox == nil && Self.blocks(attachAccess) }

    private func accessKey(_ server: UUID, _ slug: String) -> String { "\(server.uuidString)|\(slug.lowercased())" }

    /// Asks `server` whether its `gh` reaches `slug`: one `gh api` there, about 300ms, kept 30s.
    @discardableResult
    func checkAccess(_ server: UUID, _ slug: String, force: Bool = false) async -> String {
        let key = accessKey(server, slug)
        if !force, let held = access[key], Date().timeIntervalSince(held.at) < 30 { return held.kind }
        let kind = (try? await store.call(server, "github_repo_access", ["slug": .string(slug)], as: RepoAccess.self))?.kind ?? "unknown"
        access[key] = (kind, Date())
        return kind
    }

    /// Asked ahead for every machine the shown project isn't on, so a pick has its answer at once.
    func checkAhead() async {
        guard let name = project, let slug = Sandbox.slug(githubRemote(name)) else { return }
        await withTaskGroup(of: Void.self) { group in
            for s in connected where lacksProject(s.id) {
                group.addTask { await self.checkAccess(s.id, slug) }
            }
        }
    }

    func pickModel(_ id: String) {
        modelId = id
        modelPicks[harness] = id
        Prefs.set(modelPicks, "models")
    }

    func pickEffort(_ level: String) {
        effortPicks[modelId] = level
        Prefs.set(effortPicks, "efforts")
    }

    /// What the picks need from the machine they point at: its agents and
    /// this agent's models. Read once per machine and agent.
    func load() async {
        guard let server else { return }
        if agents[server] == nil {
            if let read: [AgentAvailability] = try? await store.call(server, "agent_availability") {
                agents[server] = read
                agentsFailed.remove(server)
            } else {
                agentsFailed.insert(server)
            }
        }
        // A machine without the remembered agent starts on one it has; with only one, no picker shows to fix it.
        // Only while that machine is still the pick: a late answer for another must not move this one's agent.
        if server == self.server, let held = agents[server], !held.contains(where: { $0.harness == harness && $0.available }),
           let first = held.first(where: \.available) {
            harness = first.harness
        }
        // Taken before the read: the picks can move to another machine while it is out.
        let harness = harness
        let key = "\(server.uuidString)|\(harness)"
        if models[key] == nil {
            do {
                models[key] = try await store.call(server, "list_models", ["harness": .string(harness)])
                modelsFailed.remove(key)
            } catch {
                modelsFailed.insert(key)
            }
        }
        // At once on the list landing: the old agent's model must never go out under the new agent's name.
        if key == modelsKey { modelId = Picks.usableModel(list, modelPicks[harness] ?? Picks.defaultModel[harness] ?? "", harness) }
        await sandboxes.readUnread()
    }

    /// A task with `prompt` in `cwd` on `server`, on the dock's agent and stance, the desktop's
    /// `startBaseFix`. Its model and effort only where the dock points at that server; the dock's own words stay.
    func start(on server: UUID, cwd: String, prompt: String) async throws -> SessionKey {
        let same = server == self.server
        let id = UUID().uuidString.lowercased()
        let outcome: SendOutcome = try await store.call(server, "send_msg", [
            "sessionId": .string(id),
            "prompt": .string(prompt),
            "attachmentPaths": [],
            "harness": .string(harness),
            "model": JSON(same && !modelId.isEmpty ? modelId : nil),
            "effort": JSON(same ? effort : nil),
            "permissionMode": .string(Picks.stanceFor(harness, stance)),
            "fast": false,
            "cwd": .string(cwd),
            "branch": nil,
            "useWorktree": .bool(worktree),
            "worktreeName": nil,
            "baseRef": nil,
            "isNewSession": true,
            "device": .string(sendingDevice),
            "sentAt": sentAt(),
        ])
        if let item = outcome.snapshot { store.created(server, item) }
        return SessionKey(server: server, id: id)
    }

    /// The desktop's `carryAgent`: an added agent goes onto the task's fresh machine, whose server checks it is the same one.
    private func carryAgent(_ harness: String, from: UUID, to: UUID) async throws {
        guard harness.hasPrefix("acp:"), from != to else { return }
        let id = String(harness.dropFirst(4))
        let list: [JSON] = try await store.call(from, "acp_agents")
        guard let agent = list.first(where: { $0["id"]?.string == id }) else { return }
        _ = try await store.call(to, "acp_agent_adopt", ["agent": agent], as: JSON.self)
    }

    /// The argument set `useSessions.ts` sends for a new session, with the
    /// stance and fast mode narrowed to what this agent and model honour.
    func start() async -> SessionKey? {
        // An attach pick has no folder yet: its clone below names it.
        guard var server, ready, var cwd = cwd ?? attachRemote else { return nil }
        sending = true
        failure = nil
        defer { sending = false }
        let opened = draftId
        let id = UUID().uuidString.lowercased()
        let sent = text
        let files = Attachments.shared.items(.newSession), ids = files.map(\.id)
        let base = basePick, aimed = bot?.bot.id
        let sandbox = sandbox, slug = slug
        let attach = sandbox == nil ? attachSlug : nil
        // By repo where there is one: a clone the first try made moves the folder.
        let picks = "\(server)|\(slug ?? cwd)|\(harness)|\(sandbox.map(Sandbox.pick) ?? "")"
        do {
            if let last = unsure, last.text == sent, last.files == ids, last.picks == picks, store.serverState[last.key.server] == .connected,
               let made = try await store.landed(last.key) {
                return await started(last.key, made, sent, files: ids, base: base, draft: opened, aimed: aimed)
            }
            // A sandbox task runs on a machine of its own, made and cloned first: the desktop's `placeTask`.
            if let sandbox, let slug {
                let origin = server
                defer { placing = nil }
                (server, cwd) = try await sandboxes.place(sandbox, slug) { placing = $0 }
                try await carryAgent(harness, from: origin, to: server)
            } else if let attach {
                cwd = try await clone(attach, on: server)
            }
            // A sandbox task always gets a worktree, as on the desktop.
            let worktree = (worktree || sandbox != nil) && bot == nil
            let key = SessionKey(server: server, id: id)
            let paths = try await Attachments.shared.paths(files, on: server, store)
            unsure = (key, sent, ids, picks)
            let outcome: SendOutcome = try await store.call(server, "send_msg", [
                "sessionId": .string(id),
                "prompt": .string(sent),
                "attachmentPaths": .array(paths.map { .string($0) }),
                "harness": .string(harness),
                "model": .string(modelId),
                "effort": JSON(effort),
                "permissionMode": .string(Picks.stanceFor(harness, stance)),
                "fast": .bool(fast && Picks.offersFast(harness, model)),
                "cwd": .string(cwd),
                "branch": nil,
                "useWorktree": .bool(worktree),
                "worktreeName": nil,
                // The server resolves it as `dray session new --base` does.
                "baseRef": JSON(worktree && sandbox == nil ? worktreeBase : nil),
                "isNewSession": true,
                "device": .string(sendingDevice),
                "sentAt": sentAt(),
            ])
            return await started(key, outcome.snapshot, sent, files: ids, base: base, draft: opened, aimed: aimed)
        } catch {
            // This start's own refusal, never one of the reads before it, which say nothing of the last.
            if unsure?.key.id == id, (error as? DrayError)?.answered == true { unsure = nil }
            failure = error.localizedDescription
            Haptic.error()
            return nil
        }
    }

    private func started(_ key: SessionKey, _ item: SessionItem?, _ sent: String, files: [UUID], base: (place: String, branch: String)?,
                         draft: (server: UUID, id: String)?, aimed: String?) async -> SessionKey {
        unsure = nil
        if let item { store.created(key.server, item) }
        // Still on the bot's page: one left meanwhile is a new task's words again.
        let onBot = aimed != nil && bot?.bot.id == aimed
        bot = nil
        // Only the pick this start used: another may have been made while it was out.
        if basePick?.place == base?.place && basePick?.branch == base?.branch { basePick = nil }
        await dropDraft(draft)
        // Words added while the start was out were never sent, so they stay.
        if text == sent { text = "" }
        Attachments.shared.remove(.newSession, Set(files))
        if onBot { handOver(to: key, past: sent) }
        Haptic.success()
        return key
    }

    /// What was added to a bot's first message while it went out is for the chat opening in its place.
    private func handOver(to key: SessionKey, past sent: String) {
        let rest = (text.hasPrefix(sent) ? String(text.dropFirst(sent.count)) : text).trimmingCharacters(in: .whitespacesAndNewlines)
        text = ""
        if !rest.isEmpty { store.drafts[key] = [rest, store.drafts[key] ?? ""].filter { !$0.isEmpty }.joined(separator: "\n") }
        if !Attachments.shared.items(.newSession).isEmpty { Attachments.shared.move(.newSession, to: key) }
    }

    /// The desktop's send on an attach pick: `server` clones the repo through its own `gh` and
    /// attaches it, and the task runs in the clone.
    private func clone(_ slug: String, on server: UUID) async throws -> String {
        cloning = true
        defer { cloning = false }
        if Self.blocks(await checkAccess(server, slug)) {
            throw DrayError("\(store.name(of: server))'s GitHub can't reach \(slug).")
        }
        // A clone runs as long as the repository is big, as Attach's does.
        let list: [Project] = try await store.call(server, "clone_github_repo", ["slug": .string(slug)], timeout: .seconds(1800))
        store.attached(server, list)
        guard let made = list.first(where: { Sandbox.slug($0.remote).map { Sandbox.same($0, slug) } == true }) else {
            throw DrayError("\(slug) was cloned on \(store.name(of: server)) but is not listed there.")
        }
        if server == self.server { projectPath = made.path }
        return made.path
    }

    /// Saves the text as a draft in Dray's sidebar, on these picks, and clears it.
    func saveDraft() async -> Bool {
        guard !sending else { return false }
        guard let server, let cwd = cwd ?? attachPath, hasText else {
            failure = "Pick a project first."
            return false
        }
        sending = true
        defer { sending = false }
        let saved = text
        let opened = draftId
        let id = saving.flatMap { $0.text == saved ? $0.id : nil } ?? UUID().uuidString.lowercased()
        saving = (id, saved)
        let draft: [String: JSON] = [
            "id": .string(id),
            "prompt": .string(saved),
            "created": .string(Date().formatted(.iso8601)),
            "projectPath": .string(cwd),
            "harness": .string(harness),
            "model": .string(modelId),
            "effort": JSON(effort),
            "permissionMode": .string(Picks.stanceFor(harness, stance)),
            "fast": .bool(fast && Picks.offersFast(harness, model)),
            "useWorktree": .bool(worktree),
            "base": JSON(worktree ? worktreeBase : nil),
        ]
        do {
            let _: JSON = try await store.call(server, "create_draft", ["draft": .object(draft)])
        } catch {
            failure = error.localizedDescription
            return false
        }
        saving = nil
        await dropDraft(opened)
        if text == saved {
            text = ""
            Attachments.shared.move(.newSession, to: Self.tray((server, id)))
        }
        return true
    }

    /// Where a saved draft's files wait: its words are on the server, they are on this phone alone.
    private static func tray(_ draft: (server: UUID, id: String)) -> SessionKey { SessionKey(server: draft.server, id: "draft:" + draft.id) }

    /// Lets go of the text without saving it.
    func discard() {
        text = ""
        Attachments.shared.clear(.newSession)
        draftId = nil
        failure = nil
    }

    /// The draft a start or save began from goes once its text has gone somewhere else —
    /// that one, taken before the request, never whichever is open by the time it answers.
    private func dropDraft(_ d: (server: UUID, id: String)?) async {
        guard let d else { return }
        if draftId?.server == d.server && draftId?.id == d.id { draftId = nil }
        _ = try? await store.call(d.server, "delete_draft", ["id": .string(d.id)], as: JSON.self)
        store.draftsRevision += 1
    }
}

/// `github_repo_access`'s answer: its kind is all the line needs.
struct RepoAccess: Decodable {
    let kind: String
}

/// One entry in the dock's project menu.
struct ProjectChoice: Hashable {
    let name: String
    /// Set only where the server holds two projects of this name.
    let path: String?

    var label: String { path.map { "\(name) — \((($0 as NSString).deletingLastPathComponent as NSString).lastPathComponent)" } ?? name }
}

// MARK: Attach

/// A GitHub repo cloned into `~/dray` on that server, or a folder already
/// there; ATTACH-PLAN.md. A repo already on the server attaches straight away.
struct AttachProjectView: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    let server: UUID
    let projects: [Project]
    let onAttached: ([Project]) -> Void

    @State private var repos: [GithubRepo]?
    /// `no_cli`, `not_authenticated`, or a sentence for anything else.
    @State private var unavailable: (kind: String, detail: String?)?
    @State private var loading = false
    @State private var stillMissing = false
    @State private var query = ""
    /// A repo not yet on the server, waiting on the reader to confirm the clone.
    @State private var confirming: GithubRepo?
    @State private var cloning: String?
    @State private var failure: String?
    @State private var typing = false
    @State private var path = ""

    private var place: String { store.name(of: server) }
    private var attached: Set<String> { Set(projects.map(\.path)) }
    private var shown: [GithubRepo] {
        let needle = query.trimmingCharacters(in: .whitespaces).lowercased()
        return (repos ?? []).filter {
            needle.isEmpty || $0.slug.lowercased().contains(needle) || ($0.description?.lowercased().contains(needle) ?? false)
        }
    }

    var body: some View {
        List {
            if let u = unavailable, u.kind == "no_cli" || u.kind == "not_authenticated" {
                missingCli(u.kind)
            } else if let u = unavailable {
                Text(sentence(u.detail ?? "Couldn't read repositories.")).foregroundStyle(Theme.destructive)
            } else if repos == nil {
                Label { Text("Reading your repositories…") } icon: { Orb(.loading) }
                    .foregroundStyle(Theme.secondary)
            } else if shown.isEmpty {
                Text(repos!.isEmpty ? "No repositories." : "No repository matches.").foregroundStyle(Theme.secondary)
            } else {
                Section {
                    ForEach(shown, id: \.slug) { row($0) }
                } footer: {
                    Text("Repositories not on \(place) yet clone into ~/dray there.")
                        .font(Theme.Font.footnote).foregroundStyle(Theme.tertiary)
                }
            }
            if let failure {
                Text(sentence(failure)).foregroundStyle(Theme.destructive)
            }
        }
        .themedList()
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search repositories")
        .navigationTitle("Attach project")
        .toolbar {
            ToolbarItem(placement: .bottomBar) {
                Button("Enter path") { typing = true }.disabled(cloning != nil)
            }
        }
        // A question rather than a toolbar Attach: an active search hides the
        // navigation bar, and with it any button there.
        .confirmationDialog("Clone \(confirming?.slug ?? "")?", isPresented: Binding(
            get: { confirming != nil }, set: { if !$0 { confirming = nil } }
        ), titleVisibility: .visible, presenting: confirming) { r in
            Button("Clone into ~/dray") { Task { await clone(r) } }
        } message: { _ in
            Text("It clones on \(place), with gh.")
        }
        .alert("Folder on \(place)", isPresented: $typing) {
            TextField("~/code/project", text: $path)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
            Button("Cancel", role: .cancel) {}
            Button("Attach") { Task { await attach("add_project", ["path": .string(path.trimmingCharacters(in: .whitespaces))]) } }
        }
        .task { await read() }
    }

    private func row(_ r: GithubRepo) -> some View {
        let here = r.path.map { attached.contains($0) } ?? false
        let mark = r.path == nil ? nil : here ? "Attached" : "Cloned"
        // One already on the server attaches at once; anything else asks first,
        // since a clone is too big to start on a stray tap.
        return Button {
            if let path = r.path { Task { await attach("add_project", ["path": .string(path)]) } } else { confirming = r }
        } label: {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    HStack {
                        Text(r.slug).foregroundStyle(.primary)
                        Spacer()
                        if let mark { Text(mark).font(Theme.Font.footnote).foregroundStyle(.secondary) }
                    }
                    if cloning == r.slug {
                        Text(store.cloneProgress[server]?[r.slug] ?? "Cloning…")
                            .font(Theme.Font.footnote).foregroundStyle(.secondary).lineLimit(1)
                    } else if let d = r.description {
                        Text(d).font(Theme.Font.footnote).foregroundStyle(.secondary).lineLimit(2)
                    }
                }
                if cloning == r.slug { ProgressView() }
            }
        }
        // Already a project here: nothing for Attach to do.
        .disabled(cloning != nil || here)
    }

    /// The PR panel's `MissingCli`, with a server's commands: the phone is never the machine.
    private func missingCli(_ kind: String) -> some View {
        let command = kind == "no_cli" ? "dray setup" : "gh auth login"
        return Section {
            Text(kind == "no_cli"
                 ? "Dray lists your repositories through GitHub's CLI, which is not on \(place). Run this there:"
                 : "GitHub's CLI on \(place) is not logged in. Run this there:")
            Button {
                UIPasteboard.general.string = command
            } label: {
                Label(command, systemImage: "doc.on.doc").font(Theme.Font.body)
            }
            Button(loading ? "Looking…" : "Recheck") { Task { await recheck(kind) } }
                .disabled(loading)
            if stillMissing {
                Text("Still no gh — Dray looks where your login shell looks.").foregroundStyle(.secondary)
            }
        }
    }

    private func read() async {
        loading = true
        defer { loading = false }
        unavailable = nil
        do {
            repos = try await store.call(server, "github_repos")
        } catch {
            // A typed reason from gh arrives as `{"kind":…,"detail":…}`.
            let reason = (error as? DrayError).flatMap {
                try? JSONDecoder().decode([String: String].self, from: Data($0.message.utf8))
            }
            unavailable = (reason?["kind"] ?? "other", reason?["detail"] ?? error.localizedDescription)
        }
    }

    /// Logging in changes nothing about where `gh` is, so that half only asks GitHub again.
    private func recheck(_ kind: String) async {
        stillMissing = false
        guard kind == "no_cli" else { return await read() }
        let found = (try? await store.call(server, "recheck_gh", as: Bool.self)) ?? false
        if found { await read() } else { stillMissing = true }
    }

    private func clone(_ repo: GithubRepo) async {
        cloning = repo.slug
        store.cloneProgress[server]?[repo.slug] = nil
        await attach("clone_github_repo", ["slug": .string(repo.slug)])
        cloning = nil
    }

    private func attach(_ cmd: String, _ args: [String: JSON]) async {
        failure = nil
        do {
            // A clone runs as long as the repository is big; progress arrives meanwhile.
            let list: [Project] = try await store.call(server, cmd, args, timeout: .seconds(1800))
            onAttached(list)
            dismiss()
        } catch {
            failure = error.localizedDescription
        }
    }
}

// MARK: Attach on send

/// Why the picked machine can't clone the project, with what fixes it there: the desktop's `AttachLine`.
struct AttachBlockedLine: View {
    @Environment(Store.self) private var store
    let task: NewTask
    @State private var signingIn = false
    @State private var installing = false
    @State private var installFailed = false

    var body: some View {
        if let server = task.server, let slug = task.attachSlug, task.attachBlocked {
            let machine = store.name(of: server)
            let noCli = task.attachAccess == "no_cli"
            HStack(spacing: Theme.Space.s) {
                Text(installFailed ? "Couldn't install GitHub CLI on \(machine)"
                     : noCli ? "\(machine) has no GitHub CLI"
                     : task.attachAccess == "not_authenticated" ? "GitHub isn't signed in on \(machine)"
                     : "\(machine)'s GitHub can't reach \(slug)")
                    .foregroundStyle(Theme.secondary)
                    .lineLimit(1)
                Button(noCli ? (installing ? "Installing…" : "Install GitHub CLI") : "Sign in to GitHub") {
                    if noCli { Task { await install(server, slug) } } else { signingIn = true }
                }
                .foregroundStyle(Theme.text)
                .disabled(installing)
                .fixedSize()
            }
            .font(Theme.Font.footnote)
            .sheet(isPresented: $signingIn, onDismiss: { Task { await task.checkAccess(server, slug, force: true) } }) {
                GitHubSignInSheet(server: server)
            }
        }
    }

    private func install(_ server: UUID, _ slug: String) async {
        installing = true
        installFailed = false
        installFailed = !((try? await store.call(server, "install_gh", as: Bool.self, timeout: .seconds(600))) ?? false)
        installing = false
        await task.checkAccess(server, slug, force: true)
    }
}

/// `gh`'s device sign-in run on `server`, the desktop's `AgentSignIn` for gh: its page, its code, then a wait.
struct GitHubSignInSheet: View {
    let server: UUID
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var start: LoginStart?
    @State private var error: String?
    @State private var done = false
    @State private var copied = false
    @State private var attempt = 0

    struct LoginStart: Decodable {
        let url: String
        let code: String?
    }

    var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: Theme.Space.l) {
                if let start, let url = URL(string: start.url) {
                    Button { openURL(url) } label: {
                        HStack(spacing: Theme.Space.s) { Text("Open sign-in page"); Image(systemName: "arrow.up.right") }
                    }
                    .buttonStyle(CapsuleButtonStyle())
                    if let code = start.code {
                        RowGroup(radius: Theme.Radius.group) {
                            HStack {
                                Text(code).font(Theme.Font.headline).tracking(2).frame(maxWidth: .infinity)
                                Button {
                                    UIPasteboard.general.string = code
                                    copied = true
                                    Haptic.tap()
                                } label: { Image(systemName: copied ? "checkmark" : "doc.on.doc") }
                                    .buttonStyle(IconButtonStyle())
                                    .accessibilityLabel("Copy code")
                            }
                            .padding(.leading, Theme.Space.l)
                            .padding(.trailing, Theme.Space.s)
                            .frame(minHeight: 52)
                        }
                    }
                    StepLine(state: done ? "done" : "running", label: done ? "Signed in" : "Waiting for GitHub", dim: !done)
                } else if error == nil {
                    StepLine(state: "running", label: "Starting sign-in")
                }
                if let error {
                    ErrorLine(error)
                    Button("Try again") { attempt += 1 }.buttonStyle(CapsuleButtonStyle())
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 20)
            .padding(.top, 12)
            .background(Theme.card.ignoresSafeArea())
            .navigationTitle("GitHub on \(store.name(of: server))")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } } }
        }
        .presentationDetents([.medium])
        .task(id: attempt) { await run() }
        // A sign-in left open keeps gh waiting on that machine.
        .onDisappear { if !done { Task { _ = try? await store.call(server, "agent_login_cancel", as: JSON.self) } } }
    }

    private func run() async {
        start = nil
        error = nil
        copied = false
        do {
            start = try await store.call(server, "agent_login_start", ["agent": "gh"])
            // Each wait answers within 20s: true once the code is entered, false while it still waits.
            while !Task.isCancelled {
                if try await store.call(server, "agent_login_wait", as: Bool.self) {
                    done = true
                    Haptic.success()
                    try? await Task.sleep(for: .milliseconds(600))
                    dismiss()
                    return
                }
            }
        } catch {
            if !Task.isCancelled { self.error = error.localizedDescription }
        }
    }
}
