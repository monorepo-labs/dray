import CryptoKit
import Foundation
import Network
import Observation
import Security

struct Server: Codable, Identifiable, Hashable {
    let id: UUID
    var name: String
    var url: String
    /// The phone's own switch: off, it neither connects nor shows the server's tasks. Never sent.
    var on = true
    /// Set on a machine reached through a paired server that shares its list
    /// (#847). Never saved: it comes and goes with that server's answer.
    var via: Via?
}

/// A relayed server's way in: the paired server it goes through, whose token
/// it uses, and its id in that server's list.
struct Via: Codable, Hashable {
    let parent: UUID
    let machine: String
}

extension Server {
    /// Lenient on `on`, since every server saved before it existed has none.
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(UUID.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        url = try c.decode(String.self, forKey: .url)
        on = try c.decodeIfPresent(Bool.self, forKey: .on) ?? true
    }
}

/// A relayed machine's id, the same on every launch so its transcripts and
/// Settings row survive a reconnect: hashed from the server it goes through.
private func relayedId(_ parent: UUID, _ machine: String) -> UUID {
    let digest = Array(SHA256.hash(data: Data("\(parent.uuidString)/\(machine)".utf8)))
    return UUID(uuid: digest.withUnsafeBytes { $0.load(as: uuid_t.self) })
}

/// What a server's welcome names it by, from the token the phone holds for it:
/// `server_id` in serve.rs, which must hash it the same way.
func serverId(token: String) -> String {
    SHA256.hash(data: Data("dray-server\0\(token)".utf8)).prefix(8).map { String(format: "%02x", $0) }.joined()
}

/// A session is named by its server and its id; nothing on the wire carries
/// the server, so the connection a frame arrived on is the answer.
struct SessionKey: Hashable {
    let server: UUID
    let id: String
}

/// One address however it was typed: `http`, a missing scheme, case or a trailing slash.
private func address(_ url: String) -> String {
    (socketURL(url)?.absoluteString ?? url).lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "/"))
}

/// One folder however it was written: a bot's path and its chat's cwd differ by a trailing slash at most.
func samePath(_ a: String, _ b: String) -> Bool {
    a.trimmingCharacters(in: CharacterSet(charactersIn: "/")) == b.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
}

/// Every server's sessions, merged, and what the phone holds about each.
@MainActor @Observable
final class Store {
    private(set) var servers: [Server] = []
    private(set) var serverState: [UUID: Connection.State] = [:]
    private(set) var items: [SessionKey: SessionItem] = [:] { didSet { keepList() } }
    private(set) var transcripts: [SessionKey: Transcript] = [:]
    private(set) var asks: [SessionKey: [AgentEvent]] = [:] { didSet { asksChanged() } }
    private(set) var queued: [SessionKey: [Queued]] = [:]
    /// Counts the phone's own sends per session: a send brings its chat back to the bottom.
    private(set) var sends: [SessionKey: Int] = [:]
    private(set) var boatAlerts: [BoatAlert] = [] { didSet { boatChanged() } }
    private(set) var projects: [UUID: [Project]] = [:] { didSet { keepList() } }
    /// Each repo's PR marks by branch, as `pr_marks` last answered.
    private(set) var marks: [ProjectKey: [String: PrMark]] = [:]
    /// A draft sent or emptied takes its kept dictation recording with it.
    /// iOS alone: Dray Island compiles this file without `Dictation.swift`.
    var drafts: [SessionKey: String] = [:] {
        didSet {
            #if os(iOS)
            Dictations.shared.release(drafts)
            #endif
        }
    }
    /// What each dock replies to, sent with its next message (#1937). Not kept past a launch.
    var replies: [SessionKey: ReplyRef] = [:]
    /// Each session's open questions (#1937), as its server last said: nothing merges.
    private(set) var questions: [SessionKey: [OpenQuestion]] = [:]
    /// Each session's suggested next prompt, the reply dock's ghost. The server's `Live`
    /// keeps the same map under the same rule: the session going `in_progress` retires it.
    private(set) var suggestions: [SessionKey: String] = [:]
    /// A bot chat's agent and model for its next message, picked in its sheet: the desktop's
    /// `unsentPicks`. Another agent moves the chat to a new session on that send.
    var unsent: [SessionKey: AgentPick] = [:]
    /// The session an agent switch from a chat goes to, minted once and kept until it lands.
    private var switches: [SessionKey: SessionKey] = [:]
    /// gh's latest progress line per clone, by server and slug.
    var cloneProgress: [UUID: [String: String]] = [:]
    /// Moves when any client saves a draft (`drafts_changed`) or this one removes one: the list re-reads.
    var draftsRevision = 0
    /// Bumped by `routines_changed`, which a bot's routines section re-reads on.
    var routinesRevision = 0
    /// Bumped by `library_changed`, which a bot's Library re-reads on.
    var libraryRevision = 0
    /// Bumped by `secrets_changed`, which Settings › Secrets re-reads on.
    var secretsRevision = 0
    /// Each server's vault as it last said (#2284). Absent from one too old to have a vault.
    private(set) var vaults: [UUID: VaultStatus] = [:]
    /// Per server, moves on each `boat_bases_changed`: a build started or moved on, from any client or an auto rebuild.
    var basesRevision: [UUID: Int] = [:]
    /// Open secret and Unlock vault cards (#1578), apart from `asks`: logged and closed only by
    /// their own answer, so no turn ending or task draining may strand them. Not
    /// in `asks` either because the Island, which shares this store, has no card for them.
    private(set) var secretAsks: [SessionKey: [AgentEvent]] = [:]
    /// A failure being offline explains is dropped: the offline line says it already.
    var lastError: String? {
        didSet { if !online, let e = lastError, offlineFailure(e) { lastError = nil } }
    }
    /// False while the device reaches no network, which every server shares.
    private(set) var online = true {
        didSet { if !online, let e = lastError, offlineFailure(e) { lastError = nil } }
    }
    /// A server that connected and then failed to read its sessions, by server.
    private(set) var loadErrors: [UUID: String] = [:]
    /// A transcript that could not be read with nothing of it held yet.
    private(set) var transcriptErrors: [SessionKey: String] = [:]
    /// Transcripts the server has answered for since they were held, not just the cache.
    private(set) var serverRead: Set<SessionKey> = []
    /// An older page that could not be read; the newer turns stay on screen.
    private(set) var olderErrors: [SessionKey: String] = [:]
    private(set) var tasks: [SessionKey: [BackgroundTask]] = [:]
    /// The ports a session serves where servers are all its background work
    /// is (`session_serving`). Said of one task set, so a new set drops it.
    private(set) var serving: [SessionKey: [Int]] = [:]
    /// Each server's "Waiting on you" cards by bot id, where it judges them
    /// (#1259). A server absent here is too old to, and the phone judges its bots.
    private(set) var stallCards: [UUID: [String: BotStalls]] = [:] {
        didSet {
            let next = Dictionary(stallCards.values.flatMap(\.values).flatMap(\.lastKnown).map { ($0.sessionId, $0) },
                                  uniquingKeysWith: { _, last in last })
            if next != lastKnown { lastKnown = next }
        }
    }
    /// Every card's `BotStalls.lastKnown`, by session id.
    private(set) var lastKnown: [String: LastKnown] = [:]
    /// Flags each server holds for sessions on machines that are down, by session id
    /// (`HeldFlag`). The desktop draws This Mac's over every row (`overlayHeld`), and a
    /// sandbox deleted after its PR merged never takes the write, so without them a task
    /// the desktop settled long ago stays on the phone's list for good.
    private(set) var held: [UUID: [String: HeldFlag]] = [:]
    /// Each server's bots: any server can hold them (#887).
    private(set) var bots: [UUID: [Bot]] = [:] { didSet { keepList() } }
    /// Servers whose index was read since this launch: before that, an empty list
    /// is one not read yet, never "No tasks yet".
    private(set) var listed: Set<UUID> = []
    /// Servers whose `list_bots` came back since this launch, answered or refused.
    private(set) var botsRead: Set<UUID> = []
    /// Servers whose list this launch drew from the cache before any read.
    private(set) var cached: Set<UUID> = []

    /// Paired servers that have not said what they share this launch, bar one whose cache says it
    /// shared nothing: shared machines are not in `servers` until they do, so nothing on them is counted yet.
    private(set) var awaitingShares: Set<UUID> = []

    /// Both of a server's reads are back, the index and its bots.
    func read(_ id: UUID) -> Bool { listed.contains(id) && botsRead.contains(id) }
    /// The list can tell a server's bot chats from its tasks: read, or drawn from the cache.
    func known(_ id: UUID) -> Bool { cached.contains(id) || read(id) }
    /// Servers down long enough to say so (`lostAfter`), or refused outright.
    /// A quick drop — the app back from the background, a blip — says nothing.
    private(set) var lost: Set<UUID> = []
    /// Servers whose word on what is running still stands: their list was read this launch and they
    /// are not `lost` since. A cached or dropped row can say `in_progress` for good (#2885).
    private(set) var vouched: Set<UUID> = []
    /// Direct servers whose shared copy is on screen in their place, its twin being down:
    /// what they still hold from before is left out of the list, or it draws twice (#1466).
    private(set) var covered: Set<UUID> = []

    /// For a client that reacts beside drawing: the Island chimes and counts a new card on its pill.
    @ObservationIgnored var asksChanged: () -> Void = {}
    /// The Island's: its own server came up, or Dray's window came or went, so
    /// the machines it follows may have moved.
    @ObservationIgnored var linksMayHaveMoved: () -> Void = {}
    /// The Island's This Mac; the phone has none.
    @ObservationIgnored private var home: UUID?
    @ObservationIgnored var boatChanged: () -> Void = {}
    /// Every live agent event, after the store has taken it; the island's voice listens here.
    @ObservationIgnored var onAgentEvent: (SessionKey, AgentEvent) -> Void = { _, _ in }
    /// The phone's: a server came up, so it can be handed this phone's push handle.
    @ObservationIgnored var onConnected: [(UUID) -> Void] = []
    /// The phone's: a server is about to be removed, so it stops alerting this phone.
    @ObservationIgnored var onRemoving: (Server) -> Void = { _ in }
    @ObservationIgnored private let path = NWPathMonitor()
    @ObservationIgnored private var routed = true
    @ObservationIgnored private var pathSeen = false
    @ObservationIgnored private var checking: Task<Void, Never>?
    @ObservationIgnored private var upAt = Date.distantPast
    @ObservationIgnored private var reading: Set<UUID> = []
    /// Sessions this phone deleted. A read or event already on its way when the delete
    /// landed still names one, and must not draw it back as a row nothing can open.
    // ponytail: never cleared; ids are unique and a launch deletes a handful.
    @ObservationIgnored private var deleted: Set<SessionKey> = []
    @ObservationIgnored private var statuses: [SessionKey: StatusEvent] = [:]
    /// Index events heard so far, and the newest that brought each session's whole entry, title, status or queue:
    /// one heard after a read was asked for is newer than what that read brings back.
    @ObservationIgnored private var newsHeard = 0
    @ObservationIgnored private var entryNews: [SessionKey: Int] = [:]
    @ObservationIgnored private var titleNews: [SessionKey: (at: Int, title: String)] = [:]
    @ObservationIgnored private var statusNews: [SessionKey: Int] = [:]
    @ObservationIgnored private var queueNews: [SessionKey: Int] = [:]
    /// Servers connected whose list is not read back yet, their rows from before, with the cards each session
    /// held as its last background task ended: the list says whether a turn still waits on them.
    @ObservationIgnored private var unlisted: [UUID: [SessionKey: Set<String>]] = [:]
    /// The last send in each chat while nothing has said it landed, with the messages held before it.
    @ObservationIgnored private var unsure: [SessionKey: (text: String, files: [String], held: Set<String>)] = [:]
    /// Queued prompts taken back whose answers were lost with the socket, with the messages held before.
    @ObservationIgnored private var takenBack: [SessionKey: [(prompt: Queued, held: Set<String>)]] = [:]
    /// Live events of a chat whose first read is still out, with how many reads are: nothing else holds them yet.
    @ObservationIgnored private var early: [SessionKey: (reads: Int, events: [AgentEvent])] = [:]
    /// The newest event each chat held as its server last connected, until a read: past it, some may be missing.
    @ObservationIgnored private var seams: [SessionKey: String] = [:]
    @ObservationIgnored private var connections: [UUID: Connection] = [:]
    /// Each paired server's last `share_machines` answer, so a copy held back returns without asking again.
    @ObservationIgnored private var shared: [UUID: [Sharing.Machine]] = [:]
    /// Each shared machine's welcome `identity`, kept across launches so a copy of a server
    /// this phone pairs directly is held back before it ever connects (#1404).
    @ObservationIgnored private var identities: [Via: String] = Store.savedIdentities()
    @ObservationIgnored private var resharing = false
    @ObservationIgnored private var marksAt: [ProjectKey: Date] = [:]
    @ObservationIgnored private var marking: Set<ProjectKey> = []
    /// `dropTranscripts` calls so far, and the session the last one kept, so a read out across a drop knows.
    @ObservationIgnored private var drops = 0
    @ObservationIgnored private var kept: SessionKey?
    /// The chat on screen, which a connect reads first.
    @ObservationIgnored var viewing: SessionKey?
    @ObservationIgnored private var downSince: [UUID: Date] = [:]
    /// Transcripts opened while their server was down, read once it connects.
    @ObservationIgnored private var waiting: Set<SessionKey> = []
    @ObservationIgnored private var listSaving = false
    /// Each Cloud machine's way to be woken, from its last welcome (`WakeRoute`).
    @ObservationIgnored private var wakeRoutes: [UUID: WakeRoute] = Store.savedWakeRoutes()

    init() {
        if let data = UserDefaults.standard.data(forKey: "servers"),
           let saved = try? JSONDecoder().decode([Server].self, from: data) {
            servers = saved
            dedupe()
        }
        for s in servers where s.on { start(s) }
        watchNetwork()
    }

    /// One server, read through `read` at every connect rather than the
    /// Keychain — the Island's This Mac, whose port and token are files.
    init(local s: Server, read: @escaping () -> (url: String, token: String)?) {
        servers = [s]
        home = s.id
        start(s, read: read, client: "island")
        watchNetwork()
    }

    /// The network coming back retries every server at once, rather than each
    /// sitting out the rest of its backoff.
    private func watchNetwork() {
        #if DEBUG
        // The UI test's way to draw offline: the simulator only follows the Mac's network.
        if ProcessInfo.processInfo.arguments.contains("-offline") { return online = false }
        #endif
        path.pathUpdateHandler = { [weak self] p in
            Task { @MainActor in
                guard let self else { return }
                self.routed = p.status == .satisfied
                // Starting reports the path already there; only a later one is news.
                self.check(fresh: self.pathSeen)
                self.pathSeen = true
            }
        }
        path.start(queue: .main)
    }

    /// Probes now, and while that fails keeps probing until it passes (#1715): a
    /// captive portal or a link carrying nothing still reads as a path. `fresh` is
    /// the path moving: it skips the 30s a good probe is trusted for, restarts one
    /// under way, and wakes every server once the network answers, since a move
    /// can leave a socket dead under a good network.
    private func check(fresh: Bool) {
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("-offline") { return }
        #endif
        if !fresh, checking != nil || online && upAt.timeIntervalSinceNow > -30 { return }
        checking?.cancel()
        checking = Task {
            var wake = fresh
            while true {
                let up = routed ? await Self.probe() : false
                if Task.isCancelled { return }
                if up { upAt = .now }
                let was = online
                online = up
                if up && (wake || !was) { resume(now: true) }
                // With no path at all, the system's next word is what to wait for.
                if up || !routed { break }
                wake = false
                // Not backed off: a portal signed into moves no path, and this is all that notices.
                // Only runs in the foreground, while a path is up and carries nothing.
                try? await Task.sleep(for: .seconds(2))
            }
            checking = nil
        }
    }

    /// Over HTTPS, so a portal's own page fails the certificate rather than passing
    /// for an answer. Two hosts, so one down is not the network down.
    private nonisolated static var probes: [URL] {
        #if DEBUG
        // The simulator shares the Mac's network, so a test points this at a host it can cut.
        if let url = UserDefaults.standard.string(forKey: "probe").flatMap(URL.init(string:)) { return [url] }
        #endif
        return [URL(string: "https://drayhq.com/")!, URL(string: "https://github.com/")!]
    }

    private nonisolated static let probing: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest = 3
        c.timeoutIntervalForResource = 3
        return URLSession(configuration: c)
    }()

    /// Any answer from any host is a network.
    private nonisolated static func probe() async -> Bool {
        await withTaskGroup(of: Bool.self) { group in
            for url in probes {
                group.addTask {
                    var r = URLRequest(url: url)
                    r.httpMethod = "HEAD"
                    return (try? await probing.data(for: r)) != nil
                }
            }
            for await up in group where up {
                group.cancelAll()
                return true
            }
            return false
        }
    }

    // MARK: Servers

    /// Adds a server, or where it is already saved, takes the new address and token and turns it on.
    func addServer(name: String, url: String, token: String) {
        if let held = saved(url: url, token: token) {
            guard address(held.url) != address(url) else {
                if Keychain.get(held.id.uuidString) != token { updateToken(held.id, token) }
                return setServerOn(held.id, true)
            }
            // A tunnel that restarted keeps its token and moves: reconnect, same id, at the new address.
            drop(held.id)
            guard let i = servers.firstIndex(where: { $0.id == held.id }) else { return }
            servers[i].url = url
            servers[i].on = true
            Keychain.set(token, for: held.id.uuidString)
            save()
            return start(servers[i])
        }
        let s = Server(id: UUID(), name: name, url: url)
        Keychain.set(token, for: s.id.uuidString)
        servers.append(s)
        save()
        start(s)
    }

    /// The saved server this address or token names. A token is the server's own, so
    /// either matching is the same machine, however it was reached or named.
    func saved(url: String, token: String) -> Server? {
        servers.first { $0.via == nil && (address($0.url) == address(url) || Keychain.get($0.id.uuidString) == token) }
    }

    /// Folds the copies an older build let in into the first, on the newest copy's address and token.
    /// Every address and token a kept entry has taken in stays a match, or a copy naming one it moved off survives.
    private func dedupe() {
        var kept: [Server] = []
        var names: [Set<String>] = []
        for s in servers {
            let token = Keychain.get(s.id.uuidString)
            let own = Set([address(s.url)] + [token].compactMap { $0 })
            guard let i = names.firstIndex(where: { !$0.isDisjoint(with: own) }) else {
                kept.append(s)
                names.append(own)
                continue
            }
            names[i].formUnion(own)
            kept[i].on = kept[i].on || s.on
            kept[i].url = s.url
            if let token { Keychain.set(token, for: kept[i].id.uuidString) }
            Keychain.delete(s.id.uuidString)
            try? FileManager.default.removeItem(at: Cache.folder(s.id))
        }
        guard kept.count < servers.count else { return }
        servers = kept
        save()
    }

    func removeServer(_ s: Server) {
        for gone in [s] + servers.filter({ $0.via?.parent == s.id }) { onRemoving(gone) }
        forget(s.id)
        Keychain.delete(s.id.uuidString)
        save()
        identities = identities.filter { $0.key.parent != s.id }
        saveIdentities()
        // A copy held back for it comes back.
        reshare()
    }

    /// The servers that are on, which is every one the list, Run with and banners reason about.
    var live: [Server] { servers.filter(\.on) }

    /// Off drops the connection and all held of it, so its tasks, cards and banners go;
    /// on connects afresh and reads everything again.
    func setServerOn(_ id: UUID, _ on: Bool) {
        guard let i = servers.firstIndex(where: { $0.id == id }), servers[i].on != on else { return }
        servers[i].on = on
        save()
        if on { start(servers[i]) } else { drop(id) }
        reshare()
    }

    private func forget(_ id: UUID) {
        let gone = Set([id] + servers.filter { $0.via?.parent == id }.map(\.id))
        drop(id)
        shared[id] = nil
        for key in transcripts.keys where gone.contains(key.server) { transcripts[key] = nil }
        serverRead = serverRead.filter { !gone.contains($0.server) }
        servers.removeAll { $0.id == id }
        for server in gone { try? FileManager.default.removeItem(at: Cache.folder(server)) }
        keepWakeRoute(id, nil)
    }

    /// Transcripts stay: a session left open across off and on is reloaded by `connected`,
    /// which finds it only through them, and its view never asks again.
    private func drop(_ id: UUID) {
        // Off, not forgotten: transcripts stay for `connected` to reload once
        // the paired server shares them again under the same ids.
        for s in servers where s.via?.parent == id {
            drop(s.id)
            servers.removeAll { $0.id == s.id }
        }
        connections.removeValue(forKey: id)?.stop()
        serverState[id] = nil
        for key in items.keys where key.server == id { items[key] = nil }
        for key in asks.keys where key.server == id { asks[key] = nil }
        for key in secretAsks.keys where key.server == id { secretAsks[key] = nil }
        vaults[id] = nil
        for key in marks.keys where key.server == id { marks[key] = nil }
        held[id] = nil
        stallCards[id] = nil
        // Or a reconnect inside the poll's gap skips the read that would bring them back.
        for key in marksAt.keys where key.server == id { marksAt[key] = nil }
        for key in tasks.keys where key.server == id { tasks[key] = nil }
        for key in serving.keys where key.server == id { serving[key] = nil }
        for key in queued.keys where key.server == id { queued[key] = nil }
        projects[id] = nil
        bots[id] = nil
        loadErrors[id] = nil
        listed.remove(id)
        vouched.remove(id)
        botsRead.remove(id)
        cached.remove(id)
        awaitingShares.remove(id)
        lost.remove(id)
        downSince[id] = nil
    }

    /// The Island's machines beyond This Mac, as Dray's window last listed them:
    /// nothing saved, since the window is the list. A login that moved its port
    /// or token reconnects and keeps what is held.
    func follow(_ links: [(server: Server, url: String, token: String)]) {
        for s in servers where s.id != home && !links.contains(where: { $0.server.id == s.id }) { forget(s.id) }
        for link in links {
            let s = link.server
            if let i = servers.firstIndex(where: { $0.id == s.id }) { servers[i].name = s.name } else { servers.append(s) }
            if let held = connections[s.id], held.url == link.url, held.token == link.token { continue }
            connections[s.id]?.stop()
            start(s, read: { (link.url, link.token) })
        }
    }

    /// The name a remote machine goes by beside a title. This Mac has none, which is what says local.
    func machine(_ server: UUID) -> String? {
        server == home ? nil : name(of: server)
    }

    func renameServer(_ id: UUID, to name: String) {
        guard let i = servers.firstIndex(where: { $0.id == id }) else { return }
        servers[i].name = name
        save()
    }

    /// A new token for a server whose old one was refused, tried at once.
    func updateToken(_ id: UUID, _ token: String) {
        Keychain.set(token, for: id.uuidString)
        connections[id]?.update(token: token)
        for s in servers where s.via?.parent == id { connections[s.id]?.update(token: token) }
        reshare()
    }

    func connection(_ server: UUID) -> Connection? { connections[server] }

    func name(of server: UUID) -> String {
        servers.first { $0.id == server }?.name ?? "Server"
    }

    /// iOS drops sockets once the app leaves the screen; coming back reconnects,
    /// and pings one still reading connected, which may be dead without knowing it.
    /// `now` also asks servers that stopped, as a Retry does.
    func resume(now: Bool = false) {
        // Back from the background every socket is down; each gets a fresh grace
        // to come up before anything says it is lost.
        for (id, state) in serverState where state != .connected {
            if case .failed = state { continue }
            lost.remove(id)
            downSince[id] = nil
            track(id, state)
        }
        for c in connections.values { now ? c.retryNow() : c.resume() }
    }

    /// How long a server may stay down before a session on it says so.
    private static let lostAfter: Duration = .seconds(10)

    private func track(_ id: UUID, _ state: Connection.State) {
        switch state {
        case .connected:
            downSince[id] = nil
            lost.remove(id)
            reshare()
        case .failed:
            // Waiting cannot fix a refused token or a version apart.
            losing(id)
        case .connecting, .waiting:
            guard downSince[id] == nil else { return }
            let since = Date()
            downSince[id] = since
            Task {
                try? await Task.sleep(for: Self.lostAfter)
                if downSince[id] == since { losing(id) }
            }
        }
    }

    /// Down long enough to say so: a chat opened on it with nothing held says so too.
    private func losing(_ id: UUID) {
        lost.insert(id)
        vouched.remove(id)
        for key in waiting where key.server == id { unheld(key) }
        reshare()
    }

    /// One server's Retry: reconnect where it is down, re-read where it is up.
    func retry(_ server: UUID) async {
        if serverState[server] == .connected {
            await loadIndex(server)
        } else {
            connections[server]?.retryNow()
        }
    }

    func refresh() async {
        for s in servers where serverState[s.id] == .connected {
            await loadShared(s.id)
            await loadIndex(s.id)
            await loadProjects(s.id)
            await loadMarks(s.id, force: true)
        }
    }

    /// A command on one server, for a screen reading what the store does not hold.
    func call<T: Decodable>(_ server: UUID, _ cmd: String, _ args: [String: JSON] = [:], as: T.Type = T.self,
                            timeout: Duration = .seconds(60)) async throws -> T {
        guard let c = connections[server] else { throw DrayError("Not connected") }
        if exposesPassphrase(c.url, args["passphrase"]) {
            throw DrayError("\(name(of: server)) is reached over an unencrypted address, so its vault passphrase can't be sent. "
                + "Connect over Tailscale or Remote access.")
        }
        return try await c.call(cmd, args, timeout: timeout)
    }

    /// A session this phone just created, from the entry `send_msg` answered with.
    func created(_ server: UUID, _ item: SessionItem) {
        // Written as it was made, so anything heard of it since is newer.
        store(SessionKey(server: server, id: item.sessionId), item, asked: 0)
        Task { await loadMarks(server, force: false, only: [item.projectPath]) }
    }

    /// The session a start whose reply was lost made, where its words landed there. Its entry alone proves
    /// nothing, written before the agent starts: only its log does.
    func landed(_ key: SessionKey) async throws -> SessionItem? {
        let args: [String: JSON] = ["sessionId": .string(key.id), "turns": 0]
        guard let made = try await call(key.server, "get_session_by_id", args, as: SessionItem?.self) else { return nil }
        let log = try await call(key.server, "get_session_by_id", args.merging(["turns": 1]) { $1 }, as: Snapshot?.self)
        if log?.events.contains(where: { $0.payload.prompt != nil }) == true { return made }
        if made.busy { throw DrayError("The task is still starting. Try again in a moment.") }
        return nil
    }

    private func save() {
        UserDefaults.standard.set(try? JSONEncoder().encode(servers.filter { $0.via == nil }), forKey: "servers")
    }

    /// Brings `parent`'s relayed servers in line with what it shares. The Island
    /// follows the app's links instead, which already name these machines.
    func share(_ parent: UUID, _ machines: [Sharing.Machine]) {
        // An off server's list is kept for when it comes back, and draws nothing meanwhile (#2177).
        guard home == nil, let p = servers.first(where: { $0.id == parent }), p.via == nil, p.on else { return }
        shared[parent] = machines
        let twins = directTwins()
        for s in servers where s.via?.parent == parent && !machines.contains(where: { $0.id == s.via?.machine }) { forget(s.id) }
        for m in machines {
            let via = Via(parent: parent, machine: m.id)
            let id = relayedId(parent, m.id)
            if let i = servers.firstIndex(where: { $0.id == id }) {
                if twinUp(via, twins) { forget(id) } else { servers[i].name = m.name }
                continue
            }
            guard !holdBack(via, twins) else { continue }
            let s = Server(id: id, name: m.name, url: p.url, via: Via(parent: parent, machine: m.id))
            // Listed under the server it goes through.
            let after = servers.lastIndex { $0.id == parent || $0.via?.parent == parent } ?? servers.count - 1
            servers.insert(s, at: after + 1)
            start(s)
        }
        cover()
    }

    /// `covered` from the copies on screen now. Also run after every reshare: switching a server
    /// off drops its copies with no `share` of its own, which would leave their twins hidden.
    private func cover() {
        let twins = directTwins()
        let copies = Set(servers.compactMap { $0.via.flatMap { identities[$0] }.flatMap { twins[$0] } })
        if copies != covered { covered = copies }
    }

    /// The servers this phone pairs directly, on or off, by the `identity` their welcome carries:
    /// one turned off stays a twin, so its copy through another server stays away too (#2177).
    private func directTwins() -> [String: UUID] {
        var twins: [String: UUID] = [:]
        for s in servers where s.via == nil {
            if let token = Keychain.get(s.id.uuidString) { twins[serverId(token: token)] = s.id }
        }
        return twins
    }

    /// A shared machine this phone also pairs directly draws once, the direct way, while that
    /// way works (#1404). A copy on screen goes only once its twin is connected, so a
    /// reconnect never takes away a chat the reader is in. A twin switched off takes its copy with it.
    private func twinUp(_ via: Via, _ twins: [String: UUID]) -> Bool {
        guard let twin = identities[via].flatMap({ twins[$0] }) else { return false }
        return serverState[twin] == .connected || servers.first { $0.id == twin }?.on == false
    }

    /// A copy not on screen stays off while its twin is still coming up, or the sharer is
    /// down too and the copy could do no better: so a launch draws no duplicate, even for a moment.
    /// A twin switched off is never lost, so its copy stays off as long as it does.
    private func holdBack(_ via: Via, _ twins: [String: UUID]) -> Bool {
        guard let twin = identities[via].flatMap({ twins[$0] }) else { return false }
        return !lost.contains(twin) || lost.contains(via.parent)
    }

    /// Runs `share` again on every list held, once per main-actor turn: called from
    /// connection state changes, which `forget` itself sets off.
    private func reshare() {
        guard !resharing else { return }
        resharing = true
        Task {
            resharing = false
            for (parent, machines) in shared { share(parent, machines) }
            cover()
        }
    }

    /// The server an alert tagged `id` reaches: a shared machine's copy held back
    /// is answered by its direct twin, which the server may not have heard of yet.
    func reachable(_ id: UUID) -> UUID {
        guard !servers.contains(where: { $0.id == id }),
              let via = identities.keys.first(where: { relayedId($0.parent, $0.machine) == id }),
              let twin = identities[via].flatMap({ directTwins()[$0] }) else { return id }
        return twin
    }

    /// Machine `machine` of paired server `parent`, once it is shared here and connected: a sandbox
    /// that server just made for a task. Its `machines_shared` usually lands first; the share list
    /// is read again every few seconds in case that was missed.
    func awaitShared(parent: UUID, machine: String, timeout: Duration = .seconds(90)) async throws -> UUID {
        let id = relayedId(parent, machine)
        let end = ContinuousClock.now + timeout
        var asked = ContinuousClock.now - .seconds(10)
        while ContinuousClock.now < end {
            let at = reachable(id)
            if serverState[at] == .connected { return at }
            if ContinuousClock.now - asked > .seconds(5) {
                asked = .now
                await loadShared(parent)
            }
            try await Task.sleep(for: .milliseconds(300))
        }
        throw DrayError("its machine never answered here")
    }

    private static func savedIdentities() -> [Via: String] {
        UserDefaults.standard.data(forKey: "sharedIdentities").flatMap { try? JSONDecoder().decode([Via: String].self, from: $0) } ?? [:]
    }

    private func saveIdentities() {
        UserDefaults.standard.set(try? JSONEncoder().encode(identities), forKey: "sharedIdentities")
    }

    private func loadShared(_ server: UUID) async {
        guard home == nil, servers.first(where: { $0.id == server })?.via == nil else { return }
        // A server from before sharing answers `unknown command`, and shares nothing.
        let sharing: Sharing? = try? await connections[server]?.call("share_machines")
        if let sharing { share(server, sharing.machines) }
        awaitingShares.remove(server)
    }

    private func start(_ s: Server, read: (() -> (url: String, token: String)?)? = nil, client: String? = nil) {
        // No token saved connects anyway: the server refuses it, which draws as
        // a refused token, and that state is where a new one is pasted.
        let token = read?()?.token ?? Keychain.get((s.via?.parent ?? s.id).uuidString) ?? ""
        let c = Connection(serverId: s.id, url: s.url, token: token)
        c.refresh = read
        c.client = client
        c.via = s.via?.machine
        c.onState = { [weak self] state in
            guard let self else { return }
            serverState[s.id] = state
            track(s.id, state)
            // A server not answering may be the network not answering.
            switch state { case .connecting, .waiting: check(fresh: false); default: break }
            if state == .connected {
                unlisted[s.id] = [:]
                for (key, t) in transcripts where key.server == s.id && seams[key] == nil { seams[key] = t.events.last?.id }
                Task { await self.connected(s.id) }
            }
        }
        c.onEvent = { [weak self] name, data in self?.handle(s.id, name, data) }
        connections[s.id] = c
        if s.via == nil { awaitingShares.insert(s.id) }
        restoreList(s.id)
        c.resume()
    }

    // MARK: Cache

    /// What the list last held of a server, so a cold open draws it before any socket is up.
    private struct CachedList: Codable {
        var items: [SessionItem]
        var projects: [Project]
        var bots: [Bot]
        var previews: [String: BotPreview]?
        /// It shared machines, which the next launch waits to hear about before trusting the rest.
        var shares: Bool?
    }

    /// The phone's alone: the Island reads This Mac, which answers before a cache would.
    private func restoreList(_ id: UUID) {
        guard home == nil, !items.keys.contains(where: { $0.server == id }),
              let data = try? Data(contentsOf: Cache.list(id)),
              let held = try? JSONDecoder().decode(CachedList.self, from: data) else { return }
        for item in held.items { items[SessionKey(server: id, id: item.sessionId)] = item }
        projects[id] = held.projects
        bots[id] = held.bots
        for (sid, p) in held.previews ?? [:] { previews[SessionKey(server: id, id: sid)] = p }
        cached.insert(id)
        // Absent from a cache older than the field, which says nothing either way.
        if held.shares == false { awaitingShares.remove(id) }
    }

    /// Writes every live server's list a moment after the last change, off the main thread.
    private func keepList() {
        guard home == nil, !listSaving else { return }
        listSaving = true
        Task {
            try? await Task.sleep(for: .seconds(2))
            listSaving = false
            for s in live {
                // Only what both reads answered: a server not reached yet keeps its file as it was,
                // and a launch trusts this file to say which rows are bots.
                guard read(s.id) else { continue }
                let held = CachedList(items: items.filter { $0.key.server == s.id && $0.value.archived != true }.map(\.value),
                                      projects: projects[s.id] ?? [], bots: bots[s.id] ?? [],
                                      previews: Dictionary(uniqueKeysWithValues: previews.filter { $0.key.server == s.id }.map { ($0.key.id, $0.value) }),
                                      shares: servers.contains { $0.via?.parent == s.id })
                Cache.write(Cache.list(s.id)) { try JSONEncoder().encode(held) }
            }
        }
    }

    /// A transcript as its last read left it, decoded off the main thread.
    private func cachedSnapshot(_ key: SessionKey) async -> Snapshot? {
        guard home == nil else { return nil }
        let url = Cache.transcript(key)
        return await Task.detached(priority: .userInitiated) {
            guard let data = try? Data(contentsOf: url) else { return nil }
            return (try? JSONDecoder().decode(Reply<Snapshot?>.self, from: data))?.ok ?? nil
        }.value
    }

    /// A fresh connection re-reads the index and the tail of every open
    /// transcript, so nothing that happened while it was down is missed.
    private func connected(_ server: UUID) async {
        if let via = servers.first(where: { $0.id == server })?.via, let identity = connections[server]?.welcome?.identity {
            if identities[via] != identity {
                identities[via] = identity
                saveIdentities()
                reshare()
            }
            // Before `onConnected`, so a copy going at once never takes the push handle from its twin.
            if twinUp(via, directTwins()) {
                forget(server)
                return reshare()
            }
        }
        guard servers.contains(where: { $0.id == server }) else { return }
        if server == home { linksMayHaveMoved() }
        // A welcome without one forgets nothing: a server too old to name it says nothing either way.
        if let wake = connections[server]?.welcome?.wake { keepWakeRoute(server, wake) }
        for heard in onConnected { heard(server) }
        let front = viewing.flatMap { readsFirst($0, on: server) ? $0 : nil }
        if let front { waiting.remove(front) }
        let first = front.map { key in Task { await reload(key) } }
        Task { await flushHeld(server) }
        Task { await loadBots(server) }
        Task { await loadHeld(server) }
        // Its own task: a sandbox's sessions need not wait on this server's.
        Task { await loadShared(server) }
        // Heard on the old socket, so older than the read below — and a read
        // never moves `modified`, so a stale `completed` would win the tie.
        for key in statuses.keys where key.server == server { statuses[key] = nil }
        await loadIndex(server)
        Task { await loadPreviews(server) }
        // A failed first read holds no transcript, so its error is what remembers it.
        let opened = waiting.filter { $0.server == server }
        waiting.subtract(opened)
        await first?.value
        for key in Set(transcripts.keys).union(transcriptErrors.keys).union(opened) where key.server == server && key != front { await reload(key) }
        // After the transcripts: a mark costs a `gh` call per repo, missed messages must not wait on it.
        await loadProjects(server)
        await loadMarks(server, force: false)
        await keepBotChats(server)
    }

    /// Whether a connect reads the chat on screen beside the list, not after it and every other chat.
    /// Only one a read is due on, and whose row and bots are known: `readAs` needs both.
    func readsFirst(_ key: SessionKey, on server: UUID) -> Bool {
        key.server == server && items[key] != nil && bots[server] != nil
            && (transcripts[key] != nil || transcriptErrors[key] != nil || waiting.contains(key))
    }

    // MARK: A sleeping Cloud machine

    /// Saves a welcome's wake route; nil forgets it, with the server.
    private func keepWakeRoute(_ server: UUID, _ route: WakeRoute?) {
        guard home == nil, wakeRoutes[server] != route else { return }
        wakeRoutes[server] = route
        let saved = Dictionary(uniqueKeysWithValues: wakeRoutes.map { ($0.key.uuidString, $0.value) })
        UserDefaults.standard.set(try? JSONEncoder().encode(saved), forKey: "wakeRoutes")
    }

    private static func savedWakeRoutes() -> [UUID: WakeRoute] {
        guard let data = UserDefaults.standard.data(forKey: "wakeRoutes"),
              let saved = try? JSONDecoder().decode([String: WakeRoute].self, from: data) else { return [:] }
        return Dictionary(uniqueKeysWithValues: saved.compactMap { k, v in UUID(uuidString: k).map { ($0, v) } })
    }

    /// Writes each bot chat's newest turns to the cache without opening it, so a chat never
    /// opened on this phone still draws once its machine is asleep. Held chats keep themselves.
    private func keepBotChats(_ server: UUID) async {
        guard home == nil else { return }
        for bot in bots[server] ?? [] {
            guard let key = botChat(server, bot).last, transcripts[key] == nil else { continue }
            await keepChat(key)
        }
    }

    private func keepChat(_ key: SessionKey) async {
        guard home == nil, let c = connections[key.server],
              let raw = try? await c.callRaw("get_session_by_id", ["sessionId": .string(key.id), "turns": 8, "bot": true]),
              let _ = try? await decodeReply(raw, as: Snapshot?.self) else { return }
        Cache.write(Cache.transcript(key)) { raw }
    }

    /// Whether a send to `server` while it is down can wake it first.
    func canWake(_ server: UUID) -> Bool {
        wakeRoutes[server] != nil && servers.contains { $0.id == server && $0.via == nil }
    }

    /// Wakes `server`'s machine where its welcome said how, and waits for it to answer: a
    /// message to a paused Cloud machine goes once it is up. False where it can't be woken
    /// or never answered.
    func wake(_ server: UUID) async -> Bool {
        if serverState[server] == .connected { return true }
        guard canWake(server), let route = wakeRoutes[server], let url = URL(string: route.url),
              let token = Keychain.get(server.uuidString) else { return false }
        var request = URLRequest(url: url, timeoutInterval: 30)
        request.httpMethod = "POST"
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try? JSONEncoder().encode(["machine": route.machine, "sandbox": route.sandbox])
        guard let answer = try? await URLSession.shared.data(for: request),
              let http = answer.1 as? HTTPURLResponse, (200..<300).contains(http.statusCode) else { return false }
        let until = Date().addingTimeInterval(120)
        while Date() < until {
            if serverState[server] == .connected { return true }
            // Not the backoff's schedule, which grows to 30s: the machine is known to be coming up.
            // An attempt under way is left to finish.
            if case .connecting? = serverState[server] {} else { connections[server]?.retryNow() }
            try? await Task.sleep(for: .seconds(1))
        }
        return serverState[server] == .connected
    }

    private func loadHeld(_ server: UUID) async {
        // A server from before #1050 answers `unknown command`, and holds nothing.
        guard let list: [HeldFlag] = try? await connections[server]?.call("held_session_flags") else { return }
        keepHeld(server, list)
    }

    private func keepHeld(_ server: UUID, _ list: [HeldFlag]) {
        let next = Dictionary(list.map { ($0.sessionId, $0) }, uniquingKeysWith: { _, last in last })
        if held[server] ?? [:] != next { held[server] = next.isEmpty ? nil : next }
    }

    /// `item` as every list files it. What its machine last said goes on only until that machine's own
    /// list is read. A held flag goes over all, as a change on its way there, the desktop's `overlayHeld`:
    /// any server's, keyed by session id alone, since the server holding one is never the row's.
    func overlaid(_ key: SessionKey, _ item: SessionItem) -> SessionItem {
        var item = vouched.contains(key.server) ? item : overlayLastKnown(item, lastKnown[item.sessionId])
        guard let h = held.values.lazy.compactMap({ $0[item.sessionId] }).first else { return item }
        item.aside = h.aside ?? item.aside
        item.pinned = h.pinned ?? item.pinned
        item.archived = h.archived ?? item.archived
        // Bringing one back restarts its three-day clock, which its server does once the flag lands.
        if h.aside == false, let at = h.at, let held = parseDate(at), parseDate(item.modified).map({ held > $0 }) ?? true { item.modified = at }
        return item
    }

    /// The row a bot's Tasks list draws for `key`, held flags over it.
    func task(_ key: SessionKey) -> SessionItem? { items[key].map { overlaid(key, $0) } }

    /// Every row as the lists file it.
    func overlaidItems() -> [SessionKey: SessionItem] {
        guard !held.isEmpty || !lastKnown.isEmpty else { return items }
        return Dictionary(uniqueKeysWithValues: items.map { ($0.key, overlaid($0.key, $0.value)) })
    }

    /// Whether to draw a session as working: mid-turn, by a server whose word still stands.
    func working(_ key: SessionKey) -> Bool { vouched.contains(key.server) && items[key]?.busy == true }

    /// What a session left running past its turn, by the same rule.
    func running(_ key: SessionKey) -> [BackgroundTask] { vouched.contains(key.server) ? tasks[key] ?? [] : [] }

    func loadBots(_ server: UUID) async {
        // A server from before bots answers `unknown command`, and holds none.
        guard let c = connections[server] else { return }
        let list: [Bot]? = try? await c.call("list_bots")
        if c.ended { return }
        botsRead.insert(server)
        guard let list else { return }
        bots[server] = list
        await loadPreviews(server)
    }

    /// Set once the strip under merge cards should stop asking: turned on once, or dismissed.
    static let autoMergeHintKey = "dray.autoMergeHintHidden"

    /// Lets a bot merge pull requests itself, or takes that back: a permission its server writes into its agent's settings.
    func setAutoMerge(_ server: UUID, _ bot: Bot, _ on: Bool) async throws {
        _ = try await call(server, "set_bot_auto_merge", ["id": .string(bot.id), "on": .bool(on)], as: JSON.self)
        // Turned on once, the strip under merge cards has said its piece.
        if on { UserDefaults.standard.set(true, forKey: Self.autoMergeHintKey) }
        await loadBots(server)
    }

    /// `delete_bot`, which settles the bot's open chat itself.
    func deleteBot(_ server: UUID, _ bot: Bot) async -> Bool {
        do {
            _ = try await call(server, "delete_bot", ["id": .string(bot.id)], as: JSON.self)
        } catch {
            lastError = error.localizedDescription
            return false
        }
        await loadBots(server)
        return true
    }

    /// The bot whose chat this session is: one running in its folder.
    func bot(_ key: SessionKey) -> Bot? {
        guard let cwd = items[key]?.cwd else { return nil }
        return bots[key.server]?.first { samePath($0.path, cwd) }
    }

    /// Every live server's bots in the order the desktop set (#1670); unplaced ones
    /// after, each server's in its own order, servers in the list's.
    var allBots: [(server: UUID, bot: Bot)] {
        Self.placed(live.filter { !covered.contains($0.id) }.flatMap { s in (bots[s.id] ?? []).map { (s.id, $0) } })
    }

    /// Sorts on `order`, ties and unplaced bots kept where they were, since Swift's sort isn't stable.
    static func placed(_ rows: [(server: UUID, bot: Bot)]) -> [(server: UUID, bot: Bot)] {
        rows.enumerated()
            .sorted { ($0.element.bot.order ?? .max, $0.offset) < ($1.element.bot.order ?? .max, $1.offset) }
            .map(\.element)
    }

    /// A bot's chat: every unsettled session in its folder, oldest first. The
    /// newest is the one a reply goes to; an agent switch leaves the older ones (`botChat`).
    func botChat(_ server: UUID, _ bot: Bot) -> [SessionKey] {
        items.filter {
            $0.key.server == server && $0.value.archived != true && $0.value.routineRun == nil && samePath($0.value.cwd, bot.path)
        }
            .sorted { ($0.value.created ?? $0.value.modified) < ($1.value.created ?? $1.value.modified) }
            .map(\.key)
    }

    /// Every unsettled task a session started, one copy per id, keyed by the id of the session
    /// it hangs under: its parent while that is live, else the one that adopted it (`treeParent`).
    /// Newest created first. Every live server's, since `--machine` puts a task on another one,
    /// which still names its parent; ids are UUIDs, so they join across servers.
    func taskTree() -> [String: [(key: SessionKey, item: SessionItem)]] {
        // One copy per id: a machine paired directly and shared too lists a task twice,
        // and the one to open is the one whose connection is up.
        var copies: [String: (key: SessionKey, item: SessionItem)] = [:]
        let shown = overlaidItems()
        // A routine's run is the bot's own scheduled work, never a task to list.
        for (key, item) in shown
        where item.archived != true && item.routineRun == nil && item.parentSessionId.map({ $0 != item.sessionId }) == true {
            if let kept = copies[item.sessionId], serverState[kept.key.server] == .connected { continue }
            copies[item.sessionId] = (key, item)
        }
        let live = Set(shown.filter { $0.value.archived != true }.map(\.key.id))
        var kids: [String: [(key: SessionKey, item: SessionItem)]] = [:]
        for copy in copies.values {
            if let p = copy.item.parentSessionId.flatMap({ live.contains($0) ? $0 : nil }) ?? copy.item.adoptedBy {
                kids[p, default: []].append(copy)
            }
        }
        return kids.mapValues { $0.sorted { ($0.item.created ?? $0.item.modified) > ($1.item.created ?? $1.item.modified) } }
    }

    /// A bot's tasks at any depth under any of its chat's sessions (`crewRows`).
    func botTasks(_ chat: [SessionKey]) -> [SessionKey] {
        let kids = taskTree()
        var out: [SessionKey] = []
        var seen = Set(chat.map(\.id))
        func walk(_ ids: [String]) {
            let level = ids.flatMap { kids[$0] ?? [] }.sorted { ($0.item.created ?? $0.item.modified) > ($1.item.created ?? $1.item.modified) }
            for kid in level where seen.insert(kid.item.sessionId).inserted {
                out.append(kid.key)
                walk([kid.item.sessionId])
            }
        }
        walk(chat.reversed().map(\.id))
        return out
    }

    /// Whether a subtask of `id` is mid-turn and not stopped on a card (`kidsByParent`'s
    /// `working`). `hiddenOnly` for the list, which nests the rest under their parent itself.
    func subtaskWorking(_ id: String, hiddenOnly: Bool = false) -> Bool {
        items.contains { key, item in
            working(key) && (item.parentSessionId == id || item.adoptedBy == id) && item.parentSessionId != item.sessionId
                && item.routineRun == nil && (!hiddenOnly || item.hidden == true) && overlaid(key, item).archived != true && !isAsking(key)
        }
    }

    /// The first card each hidden one of `tasks` is stopped on. A hidden task has no
    /// row of its own, so its card is drawn in the chat that started it, the desktop's crew.
    func hiddenAsks(_ tasks: [SessionKey]) -> [(key: SessionKey, event: AgentEvent)] {
        tasks.compactMap { k in items[k]?.hidden == true ? cards(k).first.map { (k, $0) } : nil }
    }

    /// Every card a session is stopped on: permission and question cards, then secret ones.
    func cards(_ key: SessionKey) -> [AgentEvent] { (asks[key] ?? []) + (secretAsks[key] ?? []) }

    /// Each bot chat's newest reply and unread count, read off the log's end by its server.
    private(set) var previews: [SessionKey: BotPreview] = [:] { didSet { keepList() } }

    func loadPreviews(_ server: UUID) async {
        let chats = (bots[server] ?? []).compactMap { botChat(server, $0).last }
        guard !chats.isEmpty,
              let read: [String: BotPreview] = try? await call(server, "bot_previews", ["sessionIds": .array(chats.map { .string($0.id) })])
        else { return }
        for (id, p) in read { previews[SessionKey(server: server, id: id)] = p }
    }

    /// Reads a repo's PR marks if none are held, for a merge card on a repo no row lists.
    func ensureMarks(_ server: UUID, _ path: String) async {
        await loadMarks(server, force: false, only: [path])
    }

    /// Reads a repo's PR marks now, after the PR sheet moved one, so rows don't wait for the next poll.
    func refreshMarks(_ server: UUID, _ path: String) async {
        await loadMarks(server, force: true, only: [path])
    }

    /// Whether a repo's marks have been read at all: a PR missing from them then is one GitHub no longer lists.
    func marksRead(_ server: UUID, _ path: String) -> Bool { marks[ProjectKey(server: server, path: path)] != nil }

    /// Lands a bot task's PR. The server settles the task and removes its
    /// worktree once it lands (`settle`), wherever the task runs: a task on
    /// another machine is one this phone may hold no row for.
    func mergeTask(_ server: UUID, taskId: String, cwd: String, number: Int, branch: String, method: String) async -> Bool {
        let settling: JSON
        do {
            settling = try await call(server, "merge_pr", ["cwd": .string(cwd), "number": JSON(number), "method": .string(method),
                                                           "settle": .string(taskId)],
                                      timeout: .seconds(120))
        } catch {
            lastError = error.localizedDescription
            return false
        }
        await loadMarks(server, force: true, only: [cwd])
        // A server from before `settle` answers null: settle a task it holds from
        // here, off the tree's own HEAD, and remove the tree only where it is clean.
        let key = SessionKey(server: server, id: taskId)
        guard settling != .bool(true), let item = items[key], item.archived != true, !item.busy else { return true }
        let removed = item.worktreeRemoved ?? false
        let observed = removed ? nil : (try? await call(server, "work_status", ["cwd": .string(item.cwd)]) as WorkStatus)?.branch
        guard removed || observed != nil,
              sessionBranch(branch: item.branch, worktreeName: item.worktreeName, worktreeRemoved: removed, observed: observed) == branch
        else { return true }
        _ = try? await call(server, "set_session_flags", ["sessionId": .string(taskId), "archived": true], as: JSON.self)
        if item.worktreeName != nil, !removed,
           let d: WorktreeDisposition = try? await call(server, "worktree_disposition", ["sessionId": .string(taskId)]),
           !d.exists || (d.changedFiles == 0 && d.unpushedCommits == 0) {
            _ = try? await call(server, "remove_session_worktree", ["sessionId": .string(taskId)], as: JSON.self)
        }
        return true
    }

    private struct WorktreeDisposition: Decodable {
        let exists: Bool
        let changedFiles: Int
        let unpushedCommits: Int
    }

    /// A project list a command answered with, such as `add_project`'s.
    func attached(_ server: UUID, _ list: [Project]) { projects[server] = list }

    private func loadProjects(_ server: UUID) async {
        if let list: [Project] = try? await connections[server]?.call("list_projects", [:]) { projects[server] = list }
    }

    // MARK: PR marks

    /// The repos the list draws sessions from on one server.
    private func repos(_ server: UUID) -> Set<String> {
        Set(items.filter { $0.key.server == server && $0.value.hidden != true && $0.value.archived != true }.map(\.value.projectPath))
    }

    /// One `pr_marks` per repo, the desktop's `usePrMarks`: fresh for two
    /// minutes unless forced. A failed read changes nothing — no `gh`, no
    /// GitHub remote, logged out — and the last good marks stay on screen.
    private func loadMarks(_ server: UUID, force: Bool, only: Set<String>? = nil) async {
        guard let c = connections[server] else { return }
        for path in only ?? repos(server) {
            let key = ProjectKey(server: server, path: path)
            // ponytail: a forced read landing on one in flight is dropped, not queued
            // behind it as the desktop does; the next poll or turn end catches up.
            if marking.contains(key) { continue }
            if !force, let at = marksAt[key], Date().timeIntervalSince(at) < 120 { continue }
            marking.insert(key)
            defer { marking.remove(key) }
            guard let list: [PrMark] = try? await c.call("pr_marks", ["cwd": .string(path)]) else { continue }
            marks[key] = Dictionary(grouping: list, by: \.headRefName).compactMapValues(pickMark)
            marksAt[key] = Date()
        }
    }

    /// Re-reads every repo holding an open PR — the only mark that changes on
    /// its own, as checks report or someone merges. Called every 30s while the
    /// app is on screen, and once on coming back.
    func pollMarks() async {
        for s in servers where serverState[s.id] == .connected {
            // Every repo whose marks are held, not the list's alone: a bot's tasks are hidden,
            // and their merge cards read marks the list never asks for (`ensureMarks`).
            let open = Set(marks.keys.filter { $0.server == s.id }.map(\.path)).filter { path in
                let key = ProjectKey(server: s.id, path: path)
                return marks[key]?.values.contains { $0.state == "OPEN" } == true
                    && Date().timeIntervalSince(marksAt[key] ?? .distantPast) >= 30
            }
            if !open.isEmpty { await loadMarks(s.id, force: true, only: open) }
        }
    }

    func prMark(_ key: SessionKey, _ item: SessionItem) -> PrMark? {
        // The sidebar's guess: no observed HEAD, which would cost a spawn per row.
        sessionBranch(branch: item.branch, worktreeName: item.worktreeName, worktreeRemoved: item.worktreeRemoved ?? false, observed: nil)
            .flatMap { marks[ProjectKey(server: key.server, path: item.projectPath)]?[$0] }
    }

    private func loadIndex(_ server: UUID) async {
        guard let c = connections[server] else { return }
        let asked = newsHeard
        do {
            let list: [SessionItem] = try await c.call("list_session_index_items", ["archived": false])
            // Settled rows are the settled view's to replace; this read never holds them.
            // Built apart and written once, so the list redraws once rather than per row.
            var next = items.filter { $0.key.server != server || $0.value.archived == true || entryNews[$0.key, default: 0] > asked }
            for item in list {
                let key = SessionKey(server: server, id: item.sessionId)
                if !deleted.contains(key) { next[key] = merged(key, item, asked: asked) }
            }
            items = next
            loadErrors[server] = nil
            listed.insert(server)
            vouched.insert(server)
            for (key, cards) in unlisted.removeValue(forKey: server) ?? [:] where items[key]?.busy == false { drop(cards, key) }
        } catch {
            // The rows already listed stay; the list says this read failed beside them.
            if !c.ended { loadErrors[server] = error.localizedDescription }
        }
    }

    /// Settled sessions, read only when the settled view asks: the live read
    /// leaves them out, and its next pass clears them again.
    func loadSettled() async {
        for s in servers where serverState[s.id] == .connected {
            // Rows held before the read; one the reply leaves out was deleted, unless an event
            // moved it meanwhile. Unsettling leaves `modified` alone, so `archived` is read again too.
            let held = items.filter { $0.key.server == s.id && $0.value.archived == true }.mapValues(\.modified)
            let asked = newsHeard
            guard let list: [SessionItem] = try? await call(s.id, "list_session_index_items", ["archived": true]) else { continue }
            let listed = Set(list.map(\.sessionId))
            for (key, modified) in held where !listed.contains(key.id) {
                if let now = items[key], now.archived == true, now.modified == modified { items[key] = nil }
            }
            for item in list { store(SessionKey(server: s.id, id: item.sessionId), item, asked: asked) }
        }
    }

    /// Writes an entry read off the index. An event that arrived while the read
    /// was out is newer than it, so it wins. `asked` is `newsHeard` when the read went out.
    private func store(_ key: SessionKey, _ read: SessionItem, asked: Int) {
        if !deleted.contains(key) { items[key] = merged(key, read, asked: asked) }
    }

    private func merged(_ key: SessionKey, _ read: SessionItem, asked: Int) -> SessionItem {
        if entryNews[key, default: 0] > asked, let held = items[key] { return held }
        dropStalePick(key, read)
        var item = read
        if let t = titleNews[key], t.at > asked { item.title = t.title }
        if let s = statuses[key] {
            if let m = s.modified {
                if m >= item.modified { (item.status, item.modified) = (s.status, m) }
            } else if statusNews[key, default: 0] > asked {
                // Marked read, which moves no `modified`.
                item.status = s.status
            }
        }
        return item
    }

    // MARK: Sessions

    /// What the list draws, in the desktop sidebar's runs: the live sessions,
    /// or the settled ones, narrowed to one project by name when one is picked —
    /// by name, so a repo checked out on two machines is one project.
    func runs(project: String?, settled: Bool = false) -> [(stage: Stage, rows: [ListRow])] {
        // A bot's chat is its row in the Bots section, never a task row.
        let chats = Dictionary(uniqueKeysWithValues: bots.map { ($0.key, $0.value.map(\.path)) })
        // A row on a machine that is down files as other servers say of it, the desktop's `draw_held`.
        let shown = overlaidItems()
        let list = shown.filter { key, item in
            item.hidden != true && (item.archived == true) == settled
                && (project.map { $0 == item.project } ?? true)
                && !(settled == false && (chats[key.server] ?? []).contains { samePath($0, item.cwd) })
                // The index lands before the bots, and a bot's chat would draw as a task row until they do.
                && (settled || known(key.server))
                && !covered.contains(key.server)
        }.map { (key: $0.key, item: $0.value) }
        return stageRuns(list, pins: !settled) { stage($0.key, $0.item) }
    }

    /// The desktop's `sessionState`: a merged PR holds its session whatever
    /// the turn says, and running checks outrank the PR being open.
    private func stage(_ key: SessionKey, _ item: SessionItem) -> Stage {
        if isAsking(key) { return .asking }
        let mark = prMark(key, item)
        let open = mark?.state == "OPEN" ? mark : nil
        if open == nil && mark?.state == "MERGED" { return .merged }
        if item.status == "completed" { return open == nil ? .completed : .unreadPr }
        guard let open else { return .idle }
        return open.checksState == "RUNNING" ? .checks : .pr
    }

    /// The card's questions across `sessions`, newest first. One a harness's question card
    /// still holds waits while that card is up, since the card answers it.
    func cardQuestions(_ sessions: [SessionKey]) -> [OpenQuestion] {
        sessions.flatMap { key in
            let carded = asks[key]?.contains { if case .questionsAsked = $0.payload { true } else { false } } ?? false
            return (questions[key] ?? []).filter { $0.requestId == nil || !carded }
        }
        .sorted { $0.askedAt > $1.askedAt }
    }

    /// Takes `q` off every device's card for good, on the server that keeps it. Gone here at once.
    func dismissQuestion(_ server: UUID, _ q: OpenQuestion) async {
        let key = SessionKey(server: server, id: q.sessionId)
        let left = (questions[key] ?? []).filter { $0.id != q.id }
        questions[key] = left.isEmpty ? nil : left
        do {
            _ = try await call(server, "dismiss_question", ["sessionId": .string(q.sessionId), "id": .string(q.id)], as: JSON.self)
        } catch {
            lastError = error.localizedDescription
        }
    }

    func isAsking(_ key: SessionKey) -> Bool { !(asks[key]?.isEmpty ?? true) || !(secretAsks[key]?.isEmpty ?? true) }

    /// Background work the agent waits on: tasks, unless they are only a
    /// server left up for the reader, which waits on the reader instead.
    func inBackground(_ key: SessionKey) -> Bool {
        !running(key).isEmpty && (serving[key] ?? []).isEmpty
    }

    func open(_ key: SessionKey) async {
        await load(key)
        if items[key]?.status == "completed" {
            items[key]?.status = "idle"
            _ = try? await connections[key.server]?.call("mark_session_read", ["sessionId": .string(key.id), "read": true], as: JSON.self)
        }
    }

    // MARK: Row menu — the desktop sidebar's `RowMenu`, through the same commands

    /// Writes a row's flags. The answer replaces the row here; `session_changed` carries it to other clients.
    func setFlags(_ key: SessionKey, _ flags: [String: JSON]) async {
        let asked = newsHeard
        do {
            let item = try await call(key.server, "set_session_flags", flags.merging(["sessionId": .string(key.id)]) { $1 },
                                      as: SessionItem?.self)
            if let item { items[key] = merged(key, item, asked: asked) }
        } catch { lastError = error.localizedDescription }
    }

    /// Takes a read, finished session's unread mark back. Set here at once, ahead of the server's
    /// `session_changed`, and put back where the write failed.
    func markUnread(_ key: SessionKey) async {
        let was = items[key]?.status
        items[key]?.status = "completed"
        let marked = items[key]
        do {
            let moved = try await call(key.server, "mark_session_read", ["sessionId": .string(key.id), "read": false], as: JSON.self)
            // Running or already unread there, so `was` was wrong too: read, not put back.
            let asked = newsHeard
            if moved == .null, let now = try await call(key.server, "get_session_by_id", ["sessionId": .string(key.id), "turns": 0],
                                                        as: SessionItem?.self) { store(key, now, asked: asked) }
        } catch {
            // Only where the row is still as marked here: an event or a list read landing meanwhile is newer.
            if let was, items[key] == marked { items[key]?.status = was }
            lastError = error.localizedDescription
        }
    }

    /// Copies a session onto a new id, `worktree` giving the copy a tree of its own.
    /// Answers the fork's key; nothing spawns until its first send.
    func fork(_ key: SessionKey, worktree: Bool) async -> SessionKey? {
        do {
            // The app picks the id and the CLI adopts it, as for a new session.
            let item: SessionItem = try await call(key.server, "fork_session", [
                "sessionId": .string(key.id), "forkId": .string(UUID().uuidString.lowercased()), "worktree": .bool(worktree),
            ], timeout: .seconds(120))
            created(key.server, item)
            return SessionKey(server: key.server, id: item.sessionId)
        } catch {
            lastError = error.localizedDescription
            return nil
        }
    }

    /// Cuts a spawned session loose from its parent, so the list stops nesting it.
    func detach(_ key: SessionKey) async {
        let asked = newsHeard
        do {
            if let item = try await call(key.server, "detach_session", ["sessionId": .string(key.id)], as: SessionItem?.self) {
                items[key] = merged(key, item, asked: asked)
            }
        } catch { lastError = error.localizedDescription }
    }

    /// The bots a row can be handed to: on its own server, with a chat to hang under.
    /// None for a settled row, a bot's own chat or a task already in a bot's tree —
    /// the server refuses each, so the menu never offers it (`attach_to_bot`).
    func attachTargets(_ key: SessionKey, _ item: SessionItem) -> [Bot] {
        guard item.archived != true, !inBotTree(key) else { return [] }
        return (bots[key.server] ?? []).filter { !botChat(key.server, $0).isEmpty }
    }

    /// Whether `key` is a bot's chat or descends from one, through parents this
    /// server lists. Bounded as the server's walk is, so a cycle costs a wrong answer.
    private func inBotTree(_ key: SessionKey) -> Bool {
        var at: SessionKey? = key
        for _ in 0..<8 {
            guard let k = at, let item = items[k] else { return false }
            if bot(k) != nil { return true }
            at = (item.parentSessionId ?? item.adoptedBy).map { SessionKey(server: k.server, id: $0) }
        }
        return false
    }

    /// Hands a task to a bot, detach's reverse: it comes back hidden under the bot's chat,
    /// which takes it off the list and into the bot's Tasks.
    func attach(_ key: SessionKey, to bot: Bot) async {
        let asked = newsHeard
        do {
            let item = try await call(key.server, "attach_session", ["sessionId": .string(key.id), "bot": .string(bot.id)],
                                      as: SessionItem?.self)
            if let item { items[key] = merged(key, item, asked: asked) }
        } catch { lastError = error.localizedDescription }
    }

    /// Deletes a session for good, its hidden children with it; false where the server refused.
    /// The row goes once the server agrees; `session_deleted` tells every other client.
    func delete(_ key: SessionKey) async -> Bool {
        do {
            _ = try await call(key.server, "delete_session", ["sessionId": .string(key.id)], as: JSON.self)
        } catch {
            lastError = error.localizedDescription
            return false
        }
        forget(key)
        return true
    }

    /// Drops a deleted session's row, here or from `session_deleted`.
    private func forget(_ key: SessionKey) {
        deleted.insert(key)
        items[key] = nil
        asks[key] = nil
        secretAsks[key] = nil
    }

    /// Lets go of every transcript held but `kept`'s. The Island's close: held, each
    /// grew by every event its session sent, and a day of them stayed in memory.
    func dropTranscripts(keeping kept: SessionKey?) {
        transcripts = transcripts.filter { $0.key == kept }
        serverRead = serverRead.filter { $0 == kept }
        transcriptErrors = [:]
        olderErrors = [:]
        drops += 1
        self.kept = kept
    }

    /// Starts following a transcript without marking the session read.
    /// What was read last time draws at once, and the read lays the newest turns over it.
    func load(_ key: SessionKey) async {
        guard transcripts[key] == nil else { return }
        if let held = await cachedSnapshot(key), transcripts[key] == nil {
            var t = Transcript(olderBefore: held.olderBefore)
            for e in held.events { t.append(e) }
            transcripts[key] = t
        }
        // Down, the connect reads it: a read now only fails, and says so under what the cache drew.
        guard serverState[key.server] == .connected else {
            waiting.insert(key)
            if lost.contains(key.server) { unheld(key) }
            return
        }
        await reload(key)
    }

    /// A transcript opened on a server that stays down, with nothing cached of it: said, rather
    /// than a skeleton waiting on a read that can't start. The connect re-reads every key holding an error.
    private func unheld(_ key: SessionKey) {
        if transcripts[key] == nil, transcriptErrors[key] == nil { transcriptErrors[key] = "Not connected" }
    }

    /// Whether a transcript read is out with nothing held to show: the skeleton's cue.
    func isLoading(_ key: SessionKey) -> Bool { transcripts[key] == nil && transcriptErrors[key] == nil }

    /// A transcript's Retry. Disconnected, the error stays until the connect
    /// re-reads it, since a key with nothing held is reloaded through that error.
    func retryLoad(_ key: SessionKey) async {
        if serverState[key.server] == .connected { await reload(key) } else { connections[key.server]?.retryNow() }
    }

    /// Re-reads the newest turns and lays them over what is held: older pages
    /// the read starts inside are kept, the read's own events follow in log
    /// order, and anything that arrived live while it was out goes last.
    /// Matched on id, since a subagent restarts `seq`. An event already held
    /// keeps its held copy: a logged event never changes, and a call a row
    /// read whole stays whole under the cut copy the read brings.
    private func reload(_ key: SessionKey) async {
        guard let c = connections[key.server] else { return }
        let before = transcripts[key]?.ids ?? Set((early[key]?.events ?? []).map(\.id))
        early[key, default: (0, [])].reads += 1
        defer {
            early[key]?.reads -= 1
            if early[key]?.reads == 0 { early[key] = nil }
        }
        let drop = drops
        do {
            let args: [String: JSON] = ["sessionId": .string(key.id), "turns": 8]
            let raw = try await c.callRaw("get_session_by_id", args.merging(readAs(key)) { $1 })
            let snap = try await decodeReply(raw, as: Snapshot?.self)
            if snap != nil, home == nil { Cache.write(Cache.transcript(key)) { raw } }
            // Dropped while the read was out: writing it back would hold it, growing, until the next drop.
            guard drop == drops || key == kept else { return }
            // Deleted from another client. Said, or the transcript waits on a read that already answered.
            guard let snap else {
                transcriptErrors[key] = "Session not found."
                return
            }
            let read = Set(snap.events.map(\.id))
            let held = transcripts[key]?.events ?? early[key]?.events ?? []
            let heldById = Dictionary(held.map { ($0.id, $0) }) { a, _ in a }
            // From after the last one held then: an older page landing meanwhile is new here, not newer.
            let live = held[((held.lastIndex { before.contains($0.id) } ?? -1) + 1)...].filter { !read.contains($0.id) }
            var t = Transcript(olderBefore: snap.olderBefore)
            let seam = seams.removeValue(forKey: key).flatMap { id in held.firstIndex { $0.id == id } } ?? held.count
            if let first = snap.events.first, let i = held.firstIndex(where: { $0.id == first.id }), i <= seam {
                for e in held[..<i] { t.append(e) }
                if let was = transcripts[key] { t.olderBefore = was.olderBefore }
            }
            for e in snap.events.map({ heldById[$0.id] ?? $0 }) + live { t.append(e) }
            transcripts[key] = t
            transcriptErrors[key] = nil
            serverRead.insert(key)
            // Neither waiting nor sent: the take-back worked, and only its answer was lost.
            for (q, held) in takenBack.removeValue(forKey: key) ?? [] where queued[key]?.contains(where: { $0.id == q.id }) != true
                && !logged(q.text, q.attachmentPaths, in: t.events, since: held) { putBack(key, q) }
        } catch {
            transcriptErrors[key] = error.localizedDescription
        }
    }

    /// How a transcript is asked for, the desktop's `readAs`. A bot's chat draws
    /// the conversation and the tasks it started, so it is read as that alone,
    /// older pages included. Anything else over a network comes with its tool
    /// bodies cut, and a row that needs one asks for its call (`completeCall`).
    /// The Island's This Mac reads whole. A server older than both answers whole.
    private func readAs(_ key: SessionKey) -> [String: JSON] {
        if bot(key) != nil { return ["bot": true] }
        return key.server == home ? [:] : ["lite": true]
    }

    /// Calls asked for whole and not back yet, so a row drawn again meanwhile asks once.
    /// One whose read failed asks again the next time it needs its body.
    @ObservationIgnored private var callAsks: [SessionKey: Set<String>] = [:]
    @ObservationIgnored private var callBatch: [SessionKey: Set<String>] = [:]
    /// Calls whose last read failed: a cut row draws nothing of its own, so it says so instead.
    private(set) var callErrors: [SessionKey: Set<String>] = [:]

    func callFailed(_ key: SessionKey, _ callId: String) -> Bool { callErrors[key]?.contains(callId) == true }

    /// Reads one tool call's whole events, for a row whose body a `lite` read cut,
    /// and lays them over the cut ones by id. Asks made within a frame go out as one read.
    func completeCall(_ key: SessionKey, _ callId: String) {
        guard callAsks[key]?.contains(callId) != true else { return }
        callAsks[key, default: []].insert(callId)
        let first = callBatch.isEmpty
        callBatch[key, default: []].insert(callId)
        guard first else { return }
        Task {
            try? await Task.sleep(for: .milliseconds(16))
            let batch = callBatch
            callBatch = [:]
            for (key, ids) in batch { Task { await readCalls(key, ids) } }
        }
    }

    private func readCalls(_ key: SessionKey, _ ids: Set<String>) async {
        defer { callAsks[key]?.subtract(ids) }
        do {
            let whole: [AgentEvent] = try await call(key.server, "get_session_calls",
                                                     ["sessionId": .string(key.id), "callIds": .array(ids.map { .string($0) })])
            callErrors[key]?.subtract(ids)
            let byId = Dictionary(whole.map { ($0.id, $0) }) { a, _ in a }
            guard !byId.isEmpty, var t = transcripts[key] else { return }
            t.events = t.events.map { byId[$0.id] ?? $0 }
            transcripts[key] = t
        } catch {
            callErrors[key, default: []].formUnion(ids)
        }
    }

    /// Pages above being read: the button draws a spinner, and a second tap reads nothing.
    private(set) var olderLoading: Set<SessionKey> = []

    func loadOlder(_ key: SessionKey) async {
        guard let c = connections[key.server], let before = transcripts[key]?.olderBefore,
              !olderLoading.contains(key) else { return }
        olderLoading.insert(key)
        defer { olderLoading.remove(key) }
        olderErrors[key] = nil
        do {
            let args: [String: JSON] = ["sessionId": .string(key.id), "before": JSON(before), "turns": 16]
            let page: Snapshot = try await c.call("get_session_page", args.merging(readAs(key)) { $1 })
            // Re-read from further on meanwhile: this page would leave a hole between the two.
            guard var t = transcripts[key], t.olderBefore == before else { return }
            let older = page.events.filter { !t.ids.contains($0.id) }
            t.events.insert(contentsOf: older, at: 0)
            t.ids.formUnion(older.map(\.id))
            t.olderBefore = page.olderBefore
            transcripts[key] = t
        } catch {
            olderErrors[key] = error.localizedDescription
        }
    }

    /// Sends a prompt carrying the session's own recorded settings back, so
    /// `send_msg` finds nothing changed and respawns nothing. They are read
    /// fresh first: another client moving the model broadcasts nothing, and a
    /// held copy sent back would undo its change.
    /// `model`, `effort`, `stance` and `fast` are what the reader moved for this reply; each nil keeps
    /// the session's as just re-read, so a change another client made is never undone.
    /// Sends a reply, answering the session it went to. Another `harness` is an agent switch: in a
    /// bot chat a new session in the bot's folder, in a task the same session (`switch_agent`, #1414),
    /// the server handing the new agent the conversation so far either way.
    @discardableResult
    func send(_ key: SessionKey, _ text: String, attachments: [String] = [], harness: String? = nil,
              model: String? = nil, effort: String? = nil, stance: String? = nil, fast: Bool? = nil,
              replyTo: ReplyRef? = nil) async -> SessionKey? {
        // A paused Cloud machine is woken first, and the message goes once it answers. One that
        // can't be woken fails below as any server down does, and the dock keeps the words.
        if serverState[key.server] != .connected { _ = await wake(key.server) }
        guard let c = connections[key.server] else { return nil }
        var out = false
        do {
            var asked = newsHeard
            let fresh: SessionItem? = try await c.call("get_session_by_id", ["sessionId": .string(key.id), "turns": 0])
            guard let item = fresh else { throw DrayError("Session not found") }
            store(key, item, asked: asked)
            let moving = harness.map { $0 != item.harness } ?? false
            // The same words again after a send whose reply was lost: they may have landed all the same.
            if !moving, let last = unsure[key], last.text == text, last.files == attachments {
                let log: Snapshot? = try await c.call("get_session_by_id", ["sessionId": .string(key.id), "turns": 8].merging(readAs(key)) { $1 })
                if queued[key]?.contains(where: { $0.text == text && !last.held.contains($0.id) }) == true
                    || logged(text, attachments, in: log?.events ?? [], since: last.held) {
                    unsure[key] = nil
                    sends[key, default: 0] += 1
                    return key
                }
            }
            let agent = harness ?? item.harness
            let label = Picks.label(agent)
            // The desktop's rule: the old agent's turn would be cut off by the switch.
            if moving, item.busy { throw DrayError("Wait for this turn to finish before switching to \(label).") }
            let inBot = bot(key) != nil
            var to = key
            var isNew = false
            if moving, inBot {
                // One id per switch, kept across retries: a switch whose reply was lost already
                // made its session, and a second would stop the first and send the words twice.
                to = switches[key] ?? SessionKey(server: key.server, id: UUID().uuidString.lowercased())
                switches[key] = to
                let made: SessionItem? = (try? await c.call("get_session_by_id", ["sessionId": .string(to.id), "turns": 0])) ?? nil
                if let made {
                    created(key.server, made)
                    // The index entry lands before the agent starts, so the session alone proves
                    // nothing: the words landed only if its log holds them.
                    let log: Snapshot? = try await c.call("get_session_by_id", ["sessionId": .string(to.id), "turns": 1])
                    if log?.events.contains(where: { if case .userMessage = $0.payload { true } else { false } }) == true {
                        switches[key] = nil
                        unsent[key] = nil
                        return to
                    }
                    // Still starting: the first send may yet land, and a second session would run it twice.
                    if made.busy { throw DrayError("The switch is still starting. Try again in a moment.") }
                    // Its agent never started, and Codex cannot resume a thread it never made: a new one.
                    // ponytail: the empty session stays in the chat, drawing nothing;
                    // delete_session would tell the bot the reader deleted a task.
                    to = SessionKey(server: key.server, id: UUID().uuidString.lowercased())
                    switches[key] = to
                }
                isNew = true
            }
            let picks: [String: JSON] = [
                "harness": .string(agent),
                "model": .string(model ?? (moving ? Picks.defaultModel[agent] ?? "" : item.model)),
                "effort": JSON(moving ? effort : effort ?? item.effort),
                "permissionMode": .string((isNew ? Picks.stanceFor : Picks.taskStance)(agent, stance ?? item.permissionMode)),
                "fast": .bool(fast ?? item.fast ?? false),
            ]
            // Its own command ahead of the send, so a server from before it refuses and nothing goes out,
            // rather than the old agent answering under the new one's name.
            if moving, !inBot {
                do {
                    _ = try await c.call("switch_agent", picks.merging(["sessionId": .string(key.id)]) { $1 }, as: JSON.self)
                } catch where error.localizedDescription.contains("unknown command") {
                    throw DrayError("Update this server to switch a task to \(label).")
                }
            }
            var args: [String: JSON] = [
                "sessionId": .string(to.id),
                "prompt": .string(text),
                "attachmentPaths": .array(attachments.map { .string($0) }),
                "cwd": .string(item.cwd),
                "branch": nil,
                "useWorktree": false,
                "worktreeName": nil,
                "baseRef": nil,
                "isNewSession": .bool(isNew),
                "device": .string(sendingDevice),
                "sentAt": sentAt(),
            ]
            // Left out with none: a server from before #1937 knows no such argument.
            if let replyTo { args["replyTo"] = replyTo.json }
            if to == key {
                var ids = transcripts[key]?.ids
                // Sent before the chat loaded: its last turn is enough to tell this send from an older one.
                if ids == nil {
                    let log: Snapshot? = try await c.call("get_session_by_id", ["sessionId": .string(key.id), "turns": 1].merging(readAs(key)) { $1 })
                    ids = Set((log?.events ?? []).map(\.id))
                }
                unsure[key] = (text, attachments, (ids ?? []).union((queued[key] ?? []).map(\.id)))
            }
            asked = newsHeard
            out = true
            let outcome: SendOutcome = try await c.call("send_msg", picks.merging(args) { $1 })
            unsure[to] = nil
            // Only until the server's own `queue_changed` says it: one heard since may already
            // have this prompt sent, and adding it back would leave a row nothing clears.
            if let q = outcome.queued, queueNews[to, default: 0] <= asked { queued[to, default: []].append(q) }
            if let snapshot = outcome.snapshot { created(key.server, snapshot) }
            // The send wrote its picks to the index and announced nothing, and the dock falls back to
            // this entry once its own pick clears: held as read before the send, it showed the old model.
            asked = newsHeard
            if let now: SessionItem = (try? await c.call("get_session_by_id", ["sessionId": .string(to.id), "turns": 0])) ?? nil {
                store(to, now, asked: asked)
            }
            unsent[key] = nil
            switches[key] = nil
            sends[to, default: 0] += 1
            return to
        } catch {
            // Refused, its log may hold the words all the same: they are written before the agent takes them.
            if out, (error as? DrayError)?.answered == true { unsure[key] = nil }
            lastError = error.localizedDescription
            return nil
        }
    }

    /// The reader's emoji on a bot's message, in the session it was said in. The badge and the bot's answer come back as events.
    func react(_ key: SessionKey, _ messageId: String, _ emoji: String) async {
        do {
            _ = try await call(key.server, "react_to_message",
                               ["sessionId": .string(key.id), "messageId": .string(messageId), "emoji": .string(emoji)], as: JSON.self)
        } catch {
            lastError = error.localizedDescription
        }
    }

    func interrupt(_ key: SessionKey) async {
        do {
            _ = try await connections[key.server]?.call("interrupt_session", ["sessionId": .string(key.id)], as: JSON.self)
        } catch {
            lastError = error.localizedDescription
        }
    }

    /// Takes back the newest queued prompt and puts its words back in the reply, as the desktop's Esc does.
    func cancelQueued(_ key: SessionKey) async {
        let asked = newsHeard, newest = queued[key]?.last, held = transcripts[key]?.ids ?? []
        do {
            let cancelled = try await call(key.server, "cancel_queued", ["sessionId": .string(key.id)], as: Queued?.self)
            // Nothing to take back: the flush won, or the row outlived its queue. Either way it is drawn for nothing.
            guard let cancelled else {
                if queueNews[key, default: 0] <= asked { queued[key] = nil }
                return
            }
            queued[key]?.removeAll { $0.id == cancelled.id }
            putBack(key, cancelled)
        } catch {
            // The server refuses none, so the answer was lost; the reconnect's read says whether it let go of it.
            if let newest { takenBack[key, default: []].append((newest, held)) }
            lastError = error.localizedDescription
        }
    }

    /// Clears words just sent from the reply. Any added meanwhile were never sent, so they stay.
    func clearSent(_ key: SessionKey, _ words: String) {
        guard let draft = drafts[key] else { return }
        if draft.trimmingCharacters(in: .whitespacesAndNewlines) == words { drafts[key] = nil }
        else if draft.hasPrefix(words + "\n") { drafts[key] = String(draft.dropFirst(words.count + 1)) }
    }

    /// Whether a message with these words landed after the ones held.
    /// A file is named after the words in the logged message, a picture is not.
    private func logged(_ text: String, _ files: [String], in events: [AgentEvent], since held: Set<String>) -> Bool {
        events[((events.lastIndex { held.contains($0.id) } ?? -1) + 1)...].contains {
            guard let said = $0.payload.prompt else { return false }
            return said == text || said.hasPrefix(text) && files.contains(where: said.contains)
        }
    }

    private func putBack(_ key: SessionKey, _ q: Queued) {
        #if os(iOS)
        Attachments.shared.putBack(key, q.attachmentPaths)
        #endif
        guard !q.text.isEmpty else { return }
        let before = drafts[key] ?? ""
        drafts[key] = before.isEmpty ? q.text : before + "\n" + q.text
    }

    /// The auto-continue after a usage limit, off or back on. `session_changed` brings the row back.
    func setAutoContinue(_ key: SessionKey, on: Bool) async {
        do {
            _ = try await call(key.server, "set_auto_continue", ["sessionId": .string(key.id), "on": .bool(on)], as: JSON.self)
        } catch {
            lastError = error.localizedDescription
        }
    }

    func respond(_ key: SessionKey, requestId: String, optionId: String) async {
        do {
            try await answerCard(key, "respond_permission", [
                "sessionId": .string(key.id), "requestId": .string(requestId), "optionId": .string(optionId),
            ], [requestId])
            retire(key, requestId)
        } catch {
            lastError = error.localizedDescription
        }
    }

    /// Answers keyed by each question's own text, which is how the CLI matches them.
    func answer(_ key: SessionKey, requestId: String, answers: [String: String]) async {
        do {
            try await answerCard(key, "answer_questions", [
                "sessionId": .string(key.id), "requestId": .string(requestId),
                "answers": .object(answers.mapValues(JSON.string)),
            ], [requestId])
            retire(key, requestId)
        } catch {
            lastError = error.localizedDescription
        }
    }

    /// Answers a secret card on the session's own server, which writes the value to an
    /// owner-only file and tells the agent its path. `value` is the pasted one, nil to use a
    /// saved one (`from`) or to decline. The card closes on the `secret_answered` that follows.
    /// `passphrase` sets the vault's on its first save, or opens a locked one for this answer.
    func answerSecret(_ key: SessionKey, requestId: String, value: String?, keep: Bool,
                      useSaved: Bool, always: Bool, from: String?, passphrase: String? = nil) async throws {
        try await answerSecretCard(key, "answer_secret_request", [
            "sessionId": .string(key.id), "requestId": .string(requestId),
            "value": value.map(JSON.string) ?? .null, "keep": .bool(keep),
            "useSaved": .bool(useSaved), "always": .bool(always), "from": from.map(JSON.string) ?? .null,
            "passphrase": passphrase.map(JSON.string) ?? .null,
        ], [requestId], declined: value == nil && !useSaved)
    }

    /// Answers a grouped card whole: the server checks every field before writing any
    /// file, then tells the agent of them all in one prompt. A declined field is `{requestId}` alone.
    func answerSecrets(_ key: SessionKey, _ answers: [[String: JSON]], passphrase: String? = nil) async throws {
        let ids = answers.compactMap { a -> String? in if case .string(let id)? = a["requestId"] { id } else { nil } }
        try await answerSecretCard(key, "answer_secret_requests", [
            "sessionId": .string(key.id), "answers": .array(answers.map(JSON.object)),
            "passphrase": passphrase.map(JSON.string) ?? .null,
        ], ids, declined: answers.allSatisfy { $0.count == 1 })
    }

    /// Unlocks `server`'s vault, or sets its passphrase where it has none; empty asks a keystore again.
    /// Every Unlock vault card on it closes and the asks behind them go ahead.
    func unlockVault(_ server: UUID, passphrase: String) async throws {
        // The new state comes on `vault_changed`, which a reply can overtake.
        _ = try await call(server, "unlock_vault", ["passphrase": .string(passphrase)], as: JSON.self)
    }

    /// A card's answer given while its session's server could not be reached.
    private struct HeldAnswer {
        let id = UUID()
        let server: UUID
        let cmd: String
        let args: [String: JSON]
        let requestIds: [String]
    }

    @ObservationIgnored private var heldAnswers: [HeldAnswer] = []

    /// Answers a card on its session's server. Where that server can't be reached, the card
    /// closes here at once and the answer goes once it is back (`flushHeld`): a task gone, or a
    /// child that died with its machine, refuses it then, and it is dropped.
    private func answerCard(_ key: SessionKey, _ cmd: String, _ args: [String: JSON], _ requestIds: [String]) async throws {
        if serverState[key.server] == .connected {
            do {
                _ = try await call(key.server, cmd, args, as: JSON.self)
                return
            } catch {
                if serverState[key.server] == .connected { throw error }
            }
        }
        heldAnswers.append(HeldAnswer(server: key.server, cmd: cmd, args: args, requestIds: requestIds))
    }

    /// A decline is held like any answer, its card closed here; a value first wakes a machine
    /// this phone can wake.
    private func answerSecretCard(_ key: SessionKey, _ cmd: String, _ args: [String: JSON], _ requestIds: [String],
                                  declined: Bool) async throws {
        if declined {
            try await answerCard(key, cmd, args, requestIds)
            if answerHeld(requestIds.first) {
                secretAsks[key]?.removeAll { requestIds.contains($0.payload.secretAskId ?? "") }
            }
            return
        }
        if serverState[key.server] != .connected { _ = await wake(key.server) }
        _ = try await call(key.server, cmd, args, as: JSON.self)
    }

    /// Whether `requestId`'s card was answered here and waits: a reconnect must not draw it again.
    private func answerHeld(_ requestId: String?) -> Bool {
        guard let requestId else { return false }
        return heldAnswers.contains { $0.requestIds.contains(requestId) }
    }

    /// Sends what was held for `server`, oldest first, dropping each once answered.
    private func flushHeld(_ server: UUID) async {
        for h in heldAnswers where h.server == server {
            do {
                _ = try await call(server, h.cmd, h.args, as: JSON.self)
            } catch {
                if serverState[server] != .connected { return }
            }
            heldAnswers.removeAll { $0.id == h.id }
        }
    }

    /// The open asks the card led by `request` draws: its whole group where it is the
    /// group's first, none where another leads, and itself where it was asked alone.
    func secretCard(_ key: SessionKey, _ request: SecretRequest) -> [SecretRequest] {
        guard let group = request.group else { return [request] }
        let asks = (secretAsks[key] ?? []).compactMap { e -> SecretRequest? in
            if case .secretRequested(let r) = e.payload, r.group == group { r } else { nil }
        }
        return asks.first?.requestId == request.requestId ? asks : []
    }

    private func retire(_ key: SessionKey, _ requestId: String) {
        asks[key]?.removeAll { $0.payload.askId == requestId }
    }

    // MARK: Events

    private func handle(_ server: UUID, _ name: String, _ data: Data) {
        let decoder = JSONDecoder()
        switch name {
        case "agent_event":
            guard let e = try? decoder.decode(EventFrame<AgentEvent>.self, from: data).payload else { return }
            apply(SessionKey(server: server, id: e.sessionId), e)
        case "live_state":
            guard let live = try? decoder.decode(EventFrame<LiveState>.self, from: data).payload else { return }
            // Replaces what is held: a card answered while the socket was down goes.
            for key in asks.keys where key.server == server { asks[key] = nil }
            for key in tasks.keys where key.server == server { tasks[key] = nil }
            // A card answered here while it was down stays closed until that answer lands.
            for a in live.asks where !answerHeld(a.payload.askId) { asks[SessionKey(server: server, id: a.sessionId), default: []].append(a) }
            for key in secretAsks.keys where key.server == server { secretAsks[key] = nil }
            for s in live.secrets ?? [] {
                if let id = s.payload.secretAskId, !answerHeld(id) {
                    secretAsks[SessionKey(server: server, id: s.sessionId), default: []].append(s)
                }
            }
            vaults[server] = live.vault?.value
            for t in live.tasks {
                if case .backgroundTasks(let list) = t.payload { tasks[SessionKey(server: server, id: t.sessionId)] = list }
            }
            // This Mac's alone: its app reads the timers and answers Extend. Another
            // Mac's would name servers this one has never heard of.
            if server == home, let boat = live.boat { boatAlerts = boat }
            if let held = live.queued {
                for key in queued.keys where key.server == server { queued[key] = nil }
                for q in held where !q.queued.isEmpty { queued[SessionKey(server: server, id: q.sessionId)] = q.queued }
            }
            for key in serving.keys where key.server == server { serving[key] = nil }
            for s in live.serving ?? [] where !s.ports.isEmpty { serving[SessionKey(server: server, id: s.sessionId)] = s.ports }
            for key in questions.keys where key.server == server { questions[key] = nil }
            for q in (live.questions ?? []).compactMap(\.value) {
                questions[SessionKey(server: server, id: q.sessionId), default: []].append(q)
            }
            for key in suggestions.keys where key.server == server { suggestions[key] = nil }
            for s in live.suggestions ?? [] { suggestions[SessionKey(server: server, id: s.sessionId)] = s.text }
            stallCards[server] = live.stalls.map { list in
                Dictionary(list.compactMap(\.value).map { card in (card.botId, card) }, uniquingKeysWith: { _, last in last })
            }
        case "prompt_suggestion":
            guard let s = try? decoder.decode(EventFrame<PromptSuggestion>.self, from: data).payload else { return }
            suggestions[SessionKey(server: server, id: s.sessionId)] = s.text
        case "prompt_suggestions_changed":
            // Switched off in the desktop's Settings: what that server sent goes.
            guard let on = try? decoder.decode(EventFrame<Bool>.self, from: data).payload, !on else { return }
            for key in suggestions.keys where key.server == server { suggestions[key] = nil }
        case "questions_changed":
            guard let c = try? decoder.decode(EventFrame<QuestionsChanged>.self, from: data).payload else { return }
            let list = c.questions.compactMap(\.value)
            questions[SessionKey(server: server, id: c.sessionId)] = list.isEmpty ? nil : list
        case "held_flags_changed":
            guard let changed = try? decoder.decode(EventFrame<HeldChanged>.self, from: data).payload else { return }
            keepHeld(server, changed.held)
        case "bot_stalls_changed":
            // Only from a server that judges stalls, whose `live_state` already said so.
            guard let card = try? decoder.decode(EventFrame<BotStalls>.self, from: data).payload else { return }
            stallCards[server, default: [:]][card.botId] = card
        case "session_serving":
            guard let s = try? decoder.decode(EventFrame<ServingEvent>.self, from: data).payload else { return }
            serving[SessionKey(server: server, id: s.sessionId)] = s.ports.isEmpty ? nil : s.ports
        case "boat_alerts":
            guard server == home,
                  let frame = try? decoder.decode(EventFrame<BoatAlerts>.self, from: data).payload else { return }
            boatAlerts = frame.alerts
        case "queue_changed":
            // Every client's sends, the desktop's and the CLI's included; `send_msg` answers only its caller.
            guard let q = try? decoder.decode(EventFrame<QueueChanged>.self, from: data).payload else { return }
            let key = SessionKey(server: server, id: q.sessionId)
            newsHeard += 1
            queueNews[key] = newsHeard
            queued[key] = q.queued.isEmpty ? nil : q.queued
        case "session_status":
            guard let s = try? decoder.decode(EventFrame<StatusEvent>.self, from: data).payload else { return }
            let key = SessionKey(server: server, id: s.sessionId)
            statuses[key] = s
            newsHeard += 1
            statusNews[key] = newsHeard
            if s.status == "in_progress" {
                suggestions[key] = nil
                // Sent only on a change, so no turn was running as these were noted.
                if let cards = unlisted[server]?.removeValue(forKey: key) { drop(cards, key) }
            }
            notice(key)
            let ended = items[key]?.busy == true && s.status != "in_progress"
            // A turn ending is when a pull request appears.
            if ended, let path = items[key]?.projectPath {
                Task { await loadMarks(server, force: true, only: [path]) }
            }
            items[key]?.status = s.status
            if let m = s.modified { items[key]?.modified = m }
            if s.status != "in_progress" { strand(key) }
            // Live events reach memory alone; the turn's end re-reads it so a cold open has the reply.
            if ended, home == nil, transcripts[key] != nil { Task { await reload(key) } }
            // A bot chat not open here is kept too, so its machine pausing leaves the reply readable.
            else if ended, home == nil, bot(key) != nil { Task { await keepChat(key) } }
            // A bot's row shows its newest reply, which only its server can read.
            if s.status != "in_progress", bot(key) != nil { Task { await loadPreviews(server) } }
        case "session_title":
            guard let t = try? decoder.decode(EventFrame<TitleEvent>.self, from: data).payload else { return }
            let key = SessionKey(server: server, id: t.sessionId)
            newsHeard += 1
            titleNews[key] = (newsHeard, t.title)
            items[key]?.title = t.title
        case "session_deleted":
            guard let d = try? decoder.decode(EventFrame<DeletedEvent>.self, from: data).payload else { return }
            forget(SessionKey(server: server, id: d.sessionId))
        case "clone_progress":
            guard let p = try? decoder.decode(EventFrame<CloneProgress>.self, from: data).payload else { return }
            cloneProgress[server, default: [:]][p.slug] = p.line
        case "host_changed":
            linksMayHaveMoved()
        case "bots_changed":
            Task { await loadBots(server) }
        case "drafts_changed":
            draftsRevision += 1
        case "routines_changed":
            routinesRevision += 1
        case "library_changed":
            libraryRevision += 1
        case "secrets_changed":
            secretsRevision += 1
        case "vault_changed":
            guard let vault = try? decoder.decode(EventFrame<VaultStatus>.self, from: data).payload else { return }
            vaults[server] = vault
        case "boat_bases_changed":
            basesRevision[server, default: 0] += 1
        case "machines_shared":
            guard let sharing = try? decoder.decode(EventFrame<Sharing>.self, from: data).payload else { return }
            share(server, sharing.machines)
        case "session_created", "session_changed":
            guard let item = try? decoder.decode(EventFrame<SessionItem>.self, from: data).payload,
                  !deleted.contains(SessionKey(server: server, id: item.sessionId)) else { return }
            dropStalePick(SessionKey(server: server, id: item.sessionId), item)
            items[SessionKey(server: server, id: item.sessionId)] = item
            newsHeard += 1
            entryNews[SessionKey(server: server, id: item.sessionId)] = newsHeard
            Task { await loadMarks(server, force: false, only: [item.projectPath]) }
            // An older server sends `bots_changed` for the CLI alone, so a bot the app made is first seen as its chat.
            if name == "session_created", !(bots[server] ?? []).contains(where: { $0.path == item.cwd }) {
                Task { await loadBots(server) }
            }
        default:
            break
        }
    }

    /// An id the index does not name re-reads it, once per burst.
    /// `session_created` carries a new session's entry to every client, so this
    /// is what is left for a server from before that event.
    private func notice(_ key: SessionKey) {
        guard items[key] == nil, !reading.contains(key.server) else { return }
        reading.insert(key.server)
        Task {
            await loadIndex(key.server)
            reading.remove(key.server)
            // A repo joining the list is read once, the desktop's rule; fresh ones are skipped.
            await loadMarks(key.server, force: false)
        }
    }

    private func apply(_ key: SessionKey, _ e: AgentEvent) {
        notice(key)
        switch e.payload {
        case .permissionRequested, .questionsAsked:
            if !(asks[key]?.contains { $0.payload.askId == e.payload.askId } ?? false) {
                asks[key, default: []].append(e)
            }
        case .permissionDecided(let id):
            retire(key, id)
        // A task's ask of its bot on another machine is that chat's card, not this one's.
        case .secretRequested, .vaultUnlockRequested:
            guard e.payload.secretAskId != nil else { break }
            if !(secretAsks[key]?.contains { $0.id == e.id } ?? false) { secretAsks[key, default: []].append(e) }
        case .secretAnswered(let a):
            secretAsks[key]?.removeAll { $0.payload.secretAskId == a.requestId }
        case .backgroundTasks(let list):
            tasks[key] = list
            serving[key] = nil
            if list.isEmpty {
                // A row not read since the connect may say idle of a turn stopped on this very card.
                if unlisted[key.server] != nil { unlisted[key.server]?[key] = Set((asks[key] ?? []).compactMap(\.payload.askId)) }
                else { strand(key) }
            }
        case .userMessage(let text, _, _, _, _, _, _, _, _, _):
            queued[key]?.removeAll { $0.text == text }
        case .agentSwitched(let to):
            // A move made anywhere, even where its `session_changed` was missed: the picker follows it.
            items[key]?.harness = to
            if unsent[key]?.harness == to { unsent[key] = nil }
        default:
            break
        }
        if !e.payload.isTransient {
            if transcripts[key] != nil { transcripts[key]?.append(e) } else { early[key]?.events.append(e) }
        }
        onAgentEvent(key, e)
    }

    /// A pick naming the agent the session already runs moves nothing, and kept it would move the
    /// session back unasked once it ran elsewhere: the move that answered it was missed. A bot
    /// sheet's pick of another model on the same agent stays.
    private func dropStalePick(_ key: SessionKey, _ item: SessionItem) {
        if let p = unsent[key], p.harness == item.harness, bot(key) == nil || p.model == item.model { unsent[key] = nil }
    }

    /// Drops a session's cards once nothing could answer them: no turn
    /// running and no background task left — the server's own rule.
    private func strand(_ key: SessionKey) {
        if items[key]?.busy != true && (tasks[key] ?? []).isEmpty { asks[key] = nil }
    }

    private func drop(_ cards: Set<String>, _ key: SessionKey) { asks[key]?.removeAll { cards.contains($0.payload.askId ?? "") } }
}

/// Whether `url` carries a call in plain text across a network: `ws://` to a host that is neither this
/// device nor a Tailscale peer, whose link is encrypted. `servers.rs`'s `in_the_clear`.
func inTheClear(_ url: String) -> Bool {
    guard let socket = socketURL(url), let host = socket.host?.lowercased() else { return true }
    if socket.scheme?.lowercased() == "wss" || host == "localhost" || host.hasSuffix(".ts.net") { return false }
    if let ip = IPv4Address(host)?.rawValue { return !(ip[0] == 127 || (ip[0] == 100 && ip[1] & 0xC0 == 64)) }
    if let ip = IPv6Address(host) { return !(ip.isLoopback || ip.rawValue.starts(with: [0xFD, 0x7A, 0x11, 0x5C, 0xA1, 0xE0])) }
    return true
}

/// Whether sending `passphrase` to `url` shows it to the network. An empty one only asks a keystore again, so it goes.
func exposesPassphrase(_ url: String, _ passphrase: JSON?) -> Bool {
    guard case .string(let p)? = passphrase, !p.isEmpty else { return false }
    return inTheClear(url)
}

/// Tokens live in the Keychain, never in defaults.
enum Keychain {
    private static let service = "com.yogesh.dray.ios.servers"

    private static func query(_ account: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: service,
         kSecAttrAccount as String: account]
    }

    static func set(_ value: String, for account: String) {
        SecItemDelete(query(account) as CFDictionary)
        var add = query(account)
        add[kSecValueData as String] = Data(value.utf8)
        add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlock
        SecItemAdd(add as CFDictionary, nil)
    }

    static func get(_ account: String) -> String? {
        var q = query(account)
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: CFTypeRef?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let data = out as? Data else { return nil }
        return String(decoding: data, as: UTF8.self)
    }

    static func delete(_ account: String) {
        SecItemDelete(query(account) as CFDictionary)
    }
}

/// Each server's last list and transcripts, read again from it whenever it answers. Under
/// Application Support, not Caches, which iOS clears under pressure: a machine asleep then has
/// nothing to draw. Kept out of backups, since every server holds it again.
enum Cache {
    static let root: URL = {
        var url = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appending(path: "dray", directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? url.setResourceValues(values)
        return url
    }()
    static func folder(_ server: UUID) -> URL { root.appending(path: server.uuidString, directoryHint: .isDirectory) }
    static func list(_ server: UUID) -> URL { folder(server).appending(path: "list.json") }
    /// The id is the server's to pick, so it is encoded down to one name that cannot leave the folder.
    static func transcript(_ key: SessionKey) -> URL {
        let name = key.id.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? "invalid"
        return folder(key.server).appending(path: "t-\(name).json")
    }

    /// One queue, so writes land in the order made: two detached tasks could land an older copy last.
    private static let writes = DispatchQueue(label: "dray.cache", qos: .utility)

    /// Encodes and writes off the main thread; a failed write costs the next cold open, nothing else.
    static func write(_ url: URL, _ make: @escaping () throws -> Data) {
        writes.async {
            guard let data = try? make() else { return }
            try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? data.write(to: url, options: .atomic)
        }
    }
}

#if ISLAND_DEMO
extension Store {
    /// The island demo's cases: sessions and the cards they wait on, with no
    /// server behind them. In this file, since both maps are `private(set)`.
    func seed(_ server: UUID, items: [SessionItem], asks: [AgentEvent], prs: [String: [String: PrMark]] = [:]) {
        for item in items { self.items[SessionKey(server: server, id: item.sessionId)] = item }
        for ask in asks { self.asks[SessionKey(server: server, id: ask.sessionId), default: []].append(ask) }
        for (path, byBranch) in prs { marks[ProjectKey(server: server, path: path)] = byBranch }
    }

    func seed(home server: UUID, bots: [Bot]) {
        home = server
        self.bots = [server: bots]
    }
}
#endif
