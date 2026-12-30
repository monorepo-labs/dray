import Foundation

/// The device `send_msg` names to the agent beside the reader's prompt. This file
/// is compiled into Dray Island too, which is the only macOS build of it.
#if os(macOS)
let sendingDevice = "island"
#else
/// Read off the model identifier rather than `UIDevice`, which is main-actor
/// only and absent from the island's build.
let sendingDevice: String = {
    var size = 0
    sysctlbyname("hw.machine", nil, &size, nil, 0)
    var machine = [CChar](repeating: 0, count: max(size, 1))
    sysctlbyname("hw.machine", &machine, &size, nil, 0)
    // A simulator reports the Mac's architecture there and names the device it plays here.
    let model = ProcessInfo.processInfo.environment["SIMULATOR_MODEL_IDENTIFIER"] ?? String(cString: machine)
    return model.hasPrefix("iPad") ? "ipad" : "iphone"
}()
#endif

/// This device's wall clock with its UTC offset, as `send_msg`'s `sentAt`: a bot
/// is told the reader's own time, not its server's.
func sentAt() -> JSON {
    let format = ISO8601DateFormatter()
    format.timeZone = .current
    return .string(format.string(from: Date()))
}

/// Any JSON value. Tool inputs are free-form, and call arguments go out as these.
enum JSON: Codable, Hashable {
    case null, bool(Bool), number(Double), string(String), array([JSON]), object([String: JSON])

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if c.decodeNil() { self = .null }
        else if let b = try? c.decode(Bool.self) { self = .bool(b) }
        else if let n = try? c.decode(Double.self) { self = .number(n) }
        else if let s = try? c.decode(String.self) { self = .string(s) }
        else if let a = try? c.decode([JSON].self) { self = .array(a) }
        else { self = .object(try c.decode([String: JSON].self)) }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .null: try c.encodeNil()
        case .bool(let b): try c.encode(b)
        // Whole numbers go out as integers: serde refuses `1.0` for a `u32`.
        case .number(let n) where n == n.rounded() && abs(n) < 1e15: try c.encode(Int(n))
        case .number(let n): try c.encode(n)
        case .string(let s): try c.encode(s)
        case .array(let a): try c.encode(a)
        case .object(let o): try c.encode(o)
        }
    }

    subscript(key: String) -> JSON? {
        if case .object(let o) = self { return o[key] }
        return nil
    }

    var string: String? {
        if case .string(let s) = self { return s }
        return nil
    }

    /// For an error reply, which is usually a sentence and occasionally an object.
    var message: String {
        if case .string(let s) = self { return s }
        let data = (try? JSONEncoder().encode(self)) ?? Data()
        return String(decoding: data, as: UTF8.self)
    }
}

extension JSON: ExpressibleByStringLiteral, ExpressibleByBooleanLiteral, ExpressibleByIntegerLiteral,
    ExpressibleByNilLiteral, ExpressibleByArrayLiteral {
    init(stringLiteral value: String) { self = .string(value) }
    init(booleanLiteral value: Bool) { self = .bool(value) }
    init(integerLiteral value: Int) { self = .number(Double(value)) }
    init(nilLiteral: ()) { self = .null }
    init(arrayLiteral elements: JSON...) { self = .array(elements) }
    init(_ s: String?) { self = s.map(JSON.string) ?? .null }
    init(_ n: Int?) { self = n.map { .number(Double($0)) } ?? .null }
}

struct DrayError: LocalizedError {
    let message: String
    /// The server heard the call and said no. Any other error leaves what it did unknown.
    var answered = false
    init(_ message: String, answered: Bool = false) { (self.message, self.answered) = (message, answered) }
    var errorDescription: String? { message }
}

/// A key for decoding by name, so a payload reads `c.decode(String.self, forKey: "text")`.
struct Key: CodingKey, ExpressibleByStringLiteral {
    let stringValue: String
    init(stringValue: String) { self.stringValue = stringValue }
    init(stringLiteral value: String) { stringValue = value }
    var intValue: Int? { nil }
    init?(intValue: Int) { nil }
}

// MARK: Frames

struct Call: Encodable {
    let id: Int
    let cmd: String
    let args: [String: JSON]
}

/// What every incoming frame is read as first, to route it.
struct Head: Decodable {
    let id: Int?
    let event: String?
    let err: JSON?
}

/// `{"id":n,"ok":…}` or `{"id":n,"err":…}`. A rejected call throws its own sentence.
struct Reply<T: Decodable>: Decodable {
    let ok: T

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        if let err = try c.decodeIfPresent(JSON.self, forKey: "err") { throw DrayError(err.message, answered: true) }
        ok = try c.decode(T.self, forKey: "ok")
    }
}

struct EventFrame<T: Decodable>: Decodable {
    let payload: T
}

// MARK: Sessions

/// Made once: a formatter per call was the list's costliest line, every row's
/// time and every aside check building two.
private let fractionalDates: ISO8601DateFormatter = {
    let f = ISO8601DateFormatter()
    f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    return f
}()
private let plainDates = ISO8601DateFormatter()
/// Even shared, a parse cost about 0.5ms, and the list re-sorts every session's
/// stamps on each redraw: 300 of them were half of a 350ms hang at launch.
private let parsedDates = NSCache<NSString, NSDate>()

func parseDate(_ s: String) -> Date? {
    if let hit = parsedDates.object(forKey: s as NSString) { return hit as Date }
    guard let d = fractionalDates.date(from: s) ?? plainDates.date(from: s) else { return nil }
    parsedDates.setObject(d as NSDate, forKey: s as NSString)
    return d
}

/// How long ago, as the sidebar says it: now, 4m, 1h, 3d.
func shortAge(_ date: Date, now: Date = .now) -> String {
    let s = Int(now.timeIntervalSince(date))
    return s < 60 ? "now" : s < 3600 ? "\(s / 60)m" : s < 86400 ? "\(s / 3600)h" : "\(s / 86400)d"
}

/// A POST to `url` naming `machine` (the Cloud row) and `sandbox` (the provider's), the server's
/// token as bearer, wakes its paused machine (`wake_route`).
struct WakeRoute: Codable, Equatable {
    let url: String
    let machine: String?
    let sandbox: String?
}

/// The server's first frame: what it can do and what it runs.
struct Welcome: Decodable {
    let dictation: Bool?
    /// The crate version: the app's own on a Mac.
    let version: String?
    /// The CLI release a `dray-serve` shipped in; none on a local build or a Mac.
    let release: String?
    let dev: Bool?
    /// A hash of the server's token, so the same machine reached two ways is one (`serverId`).
    let identity: String?
    /// Dray.app's own server, not a `dray-serve`. Absent before #1731, when `dictation` alone said so.
    let app: Bool?
    /// A Dray Cloud machine's way to be woken once paused: kept, since a paused one sends no welcome.
    let wake: WakeRoute?

    /// The desktop app's server, whose `gh` and keys are the reader's: a `dray-serve` with a model says `dictation` too.
    var isApp: Bool { app ?? (dictation == true) }

    /// Dray on a Mac, whose server follows the app's own updates.
    var macApp: Bool { isApp && release == nil && dev != true }
}

/// One index entry. Fields the phone does not read are left undecoded, so a
/// newer server adding some costs nothing.
struct SessionItem: Codable, Hashable {
    let sessionId: String
    /// Moves with `agent_switched` (#1414).
    var harness: String
    let cwd: String
    let projectPath: String
    var title: String
    let model: String
    let effort: String?
    let permissionMode: String
    let fast: Bool?
    var status: String
    var modified: String
    var archived: Bool?
    let branch: String?
    let worktreeName: String?
    let worktreeRemoved: Bool?
    let hidden: Bool?
    var pinned: Bool?
    /// Set aside by the reader: started, not wanted now.
    var aside: Bool?
    let parentSessionId: String?
    let created: String?
    /// A bot task's one line to the reader, written by its bot (`dray session need`).
    let need: Need?
    /// The nearest live session above a bot's sub-task while the task that started it is settled or deleted.
    let adoptedBy: String?
    /// The routine this session is one run of: it sits in its bot's folder but is never the chat or a task.
    let routineRun: String?
    /// A lazy fork the CLI has not carried out yet: it has run no turn, so there is nothing to mark unread.
    let forkFrom: String?
    /// When the server sends `continue` after a usage limit resets, RFC3339; cleared by any send.
    let continueAt: String?
    /// The reader cancelled that continue, kept so it can be turned back on.
    let continueOff: Bool?

    var busy: Bool { status == "in_progress" }
    var project: String { (projectPath as NSString).lastPathComponent }
}

/// A bot task's need: drawn only while written after the task last moved.
struct Need: Codable, Hashable {
    let text: String
    let at: String
}

/// A bot, as `list_bots` answers it. Its chat is any session whose `cwd` is `path`.
struct Bot: Codable, Hashable {
    let id: String
    let name: String
    let path: String
    /// Absent for a bot made before there was a pick, which draws the face its id seeds.
    let avatar: BotAvatar?
    /// Marks Dray Bot, whose chat opens on a greeting before it has a session.
    var welcome: String? = nil
    /// That greeting as the server words it now: the welcome, then the
    /// question for the user's name while no bot knows it. Absent from an older server.
    var greeting: [String]? = nil
    /// Its place in the list, set by dragging in the desktop sidebar (#1670); absent while unplaced.
    var order: Int? = nil
    /// Its Auto merge switch; absent where its agent takes no such permission, or from an older server.
    var autoMerge: Bool? = nil
}

/// `bot_previews`' answer per chat: its row's line, worded by the server ("You: …", "Reacted 👍 to …", or the newest reply), and how many replies came since the reader last wrote.
struct BotPreview: Codable, Hashable {
    let text: String?
    let replies: Int
    /// `text` is one plain line already, drawn as it is; absent from a server that sends the raw reply.
    let plain: Bool?
}

/// One branch's pull request, as `pr_marks` answers it. Only `OPEN` and
/// `MERGED` are asked for; `checksState` is `RUNNING`, `FAILING` or `CLEAR`.
struct PrMark: Codable, Hashable {
    let number: Int
    let headRefName: String
    let isDraft: Bool
    let state: String
    let checksState: String
    var url: String? = nil
    /// `MERGEABLE`, `CONFLICTING` or `UNKNOWN`; absent from an older server.
    var mergeable: String? = nil
    var mergeStateStatus: String? = nil
    var reviewDecision: String? = nil
    /// What the pull requests page draws on the row, asked for with `listing: true`.
    var listing: PrListing? = nil
}

/// An open pull request as the pull requests page lists it.
struct PrListing: Codable, Hashable {
    let title: String
    let author: String
    let authorAvatar: String?
    let updatedAt: String
    let additions: Int
    let deletions: Int
    let commentCount: Int
    /// The head lives in a fork: no task here can match it by name or push to it.
    let isCrossRepository: Bool
    let viewerDidAuthor: Bool
    let reviewRequested: Bool
}

struct Snapshot: Decodable {
    let events: [AgentEvent]
    let olderBefore: Int?
}

struct LiveState: Decodable {
    let asks: [AgentEvent]
    let tasks: [AgentEvent]
    /// Every non-empty queue; absent from a server that predates `queue_changed`.
    let queued: [QueueChanged]?
    /// Every session left only serving; absent from a server that predates `session_serving`.
    let serving: [ServingEvent]?
    /// Null until the app first reads a sandbox's timer.
    let boat: [BoatAlert]?
    /// Every bot's "Waiting on you" card on this server; absent from a server
    /// that predates #1259, whose cards the phone judges itself.
    let stalls: [Lenient<BotStalls>]?
    /// Open secret cards (#1578), apart from `asks`: logged, so no turn ending strands them.
    /// Absent from a server that predates them.
    let secrets: [AgentEvent]?
    /// Every session's open questions (#1937), kept on disk by the server. Absent
    /// from a server that predates them, which keeps none.
    let questions: [Lenient<OpenQuestion>]?
    /// Each session's suggested next prompt (#1894); absent from a server that makes none.
    let suggestions: [PromptSuggestion]?
    /// Whether the server's vault reads now (#2284); absent from a server with no vault.
    let vault: Lenient<VaultStatus>?
}

/// What a sent message replies to (#1937): a message in the chat, an open
/// question, or a bot's waiting task. `send_msg`'s `replyTo`, and a
/// `user_message`'s, whose bubble quotes `text`.
struct ReplyRef: Codable, Hashable {
    /// The message the quote jumps to; nil for a task, or a question filed before its message.
    var eventId: String?
    var text: String
    /// The open question this answers, which sending it closes.
    var questionId: String?
    /// A bot's task the reader replies about: `text` is then its title.
    var taskId: String?
    /// That task's need line, as its row showed it.
    var need: String?

    var json: JSON {
        var o: [String: JSON] = ["eventId": JSON(eventId), "text": .string(text)]
        if let questionId { o["questionId"] = .string(questionId) }
        if let taskId { o["taskId"] = .string(taskId) }
        if let need { o["need"] = .string(need) }
        return .object(o)
    }
}

/// A question a session waits on the reader for (#1937), pinned in Waiting on you.
struct OpenQuestion: Decodable, Hashable, Identifiable {
    let id: String
    let sessionId: String
    let text: String
    /// The whole message it was asked in, which an expanded row draws.
    let context: String?
    let eventId: String?
    /// Set while a harness's question card holds it: the card answers it, so the row waits.
    let requestId: String?
    let askedAt: String
}

/// `questions_changed`: a session's whole open list, replacing what is held.
struct QuestionsChanged: Decodable {
    let sessionId: String
    let questions: [Lenient<OpenQuestion>]
}

/// One entry that may fail alone, so a bad one costs itself and not its list.
struct Lenient<T: Decodable>: Decodable {
    let value: T?
    init(from decoder: Decoder) { value = try? T(from: decoder) }
}

/// One bot's "Waiting on you" card as its server judged it (#1259): `bot_stalls`
/// answers every bot's, `bot_stalls_changed` carries one, `live_state` all of them.
/// The server reads the same rules the desktop did, so every client draws the same rows.
struct BotStalls: Decodable, Hashable {
    let botId: String
    let chatId: String
    let rows: [StallRow]
    /// The bot's tasks, set-aside ones left out.
    let tasks: Int
    /// The tasks the server judged; the rest, on machines too old to send it
    /// their facts, the phone judges itself.
    let judged: [String]
    /// What machines that are down last said of the bot's tasks on them. Empty from an older server.
    let lastKnown: [LastKnown]

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        botId = try c.decode(String.self, forKey: "botId")
        chatId = try c.decode(String.self, forKey: "chatId")
        rows = ((try? c.decode([Lenient<StallRow>].self, forKey: "rows")) ?? []).compactMap(\.value)
        tasks = (try? c.decode(Int.self, forKey: "tasks")) ?? 0
        judged = (try? c.decode([String].self, forKey: "judged")) ?? []
        lastKnown = ((try? c.decode([Lenient<LastKnown>].self, forKey: "lastKnown")) ?? []).compactMap(\.value)
    }
}

/// A task's flags as its machine, down now, last told the bot's server (#2888). Not a change waiting
/// to be sent, as a `HeldFlag` is: it says nothing once the task's own server answers.
struct LastKnown: Decodable, Hashable {
    let sessionId: String
    let archived: Bool?
    /// Absent, with the two below, on a task last heard of as settled.
    let aside: Bool?
    let pinned: Bool?
    /// The row's `modified` then.
    let modified: String?
}

/// `item`, a copy from before its machine went down, with what that machine last told the bot's
/// server. Bringing a task back moves `modified` and setting it aside does not, so of two copies as
/// old as each other the one set aside is the later.
func overlayLastKnown(_ item: SessionItem, _ known: LastKnown?) -> SessionItem {
    guard let known else { return item }
    var out = item
    if known.archived == true {
        out.archived = true
        return out
    }
    guard let at = known.modified, let theirs = parseDate(at) else { return item }
    let ours = parseDate(item.modified) ?? .distantPast
    if theirs < ours || theirs == ours && (item.archived == true || item.aside == true && known.aside != true) { return item }
    out.aside = known.aside ?? item.aside
    out.pinned = known.pinned ?? item.pinned
    out.archived = false
    if theirs > ours { out.modified = at }
    return out
}

/// A card row, oldest stall first. `key` is what a dismissal stores.
struct StallRow: Decodable, Hashable {
    let key: String
    /// `waiting` or `ready`.
    let kind: String
    /// A ready PR GitHub is working out again after a merge: drawn, not mergeable.
    let checking: Bool
    /// Unix ms.
    let since: Double
    /// The bot's line for the reader, written since the task last moved.
    let need: String?
    let pr: PrMark?
    /// The task as its own server indexes it.
    let item: SessionItem
    /// The machine a task started with `--machine` runs on; none for the bot's own server.
    let machine: String?
    /// Its machine did not answer: nothing to open, merged through GitHub by `repo`.
    let offline: Bool
    /// `owner/name`, or a GitLab project's `gitlab:` key, for merging through the bot's
    /// server a task the phone cannot reach.
    let repo: String?
}

/// A boat sandbox about to auto-stop. The Mac app reads the timers and tells
/// its own server, so only the island ever hears one.
struct BoatAlert: Decodable, Hashable {
    /// The app's id for the machine, which `extend_boat` takes.
    let server: String
    let name: String
    let stopsAt: String?

    /// "boat-dray stops in 03:12", for the panel's one line.
    var sentence: String { "\(name) stops in \(countdown)" }

    /// "03:12" left.
    var countdown: String {
        let seconds = max(0, Int(secondsLeft ?? 0))
        return String(format: "%02d:%02d", seconds / 60, seconds % 60)
    }

    /// The last two minutes, which the pill draws red as the app's card does.
    var urgent: Bool { (secondsLeft ?? .infinity) <= 120 }

    private var secondsLeft: Double? {
        guard let stopsAt, let at = Self.parse(stopsAt) else { return nil }
        return at.timeIntervalSinceNow
    }

    private static func parse(_ text: String) -> Date? {
        let plain = ISO8601DateFormatter()
        if let at = plain.date(from: text) { return at }
        let fractional = ISO8601DateFormatter()
        fractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return fractional.date(from: text)
    }
}

/// What `share_machines` answers and `machines_shared` carries: the machines a
/// server lets this phone reach through it (#847). None while it shares none.
struct Sharing: Decodable {
    struct Machine: Decodable { let id: String; let name: String }
    let on: Bool
    let machines: [Machine]
}

struct BoatAlerts: Decodable {
    let alerts: [BoatAlert]
}

/// A session's whole queue, sent each time it moves.
struct QueueChanged: Decodable {
    let sessionId: String
    let queued: [Queued]
}

/// `session_serving`: the ports a session's background shells serve, where
/// that is all its background work is. Empty once it is not.
struct ServingEvent: Decodable {
    let sessionId: String
    let ports: [Int]
}

/// A flag a server holds for a session on a machine that is down (#1050, #1178):
/// This Mac's, where the desktop set a task aside, or merged its PR and settled
/// it, while its sandbox slept. `held_session_flags` answers them, `held_flags_changed` carries them.
struct HeldFlag: Decodable, Equatable {
    let sessionId: String
    let aside: Bool?
    let pinned: Bool?
    /// Set on a held settle alone.
    let archived: Bool?
    /// When it was held.
    let at: String?
}

struct HeldChanged: Decodable {
    let held: [HeldFlag]
}

/// `prompt_suggestion`: Claude Code's guess at the reader's next prompt (#1894), never logged.
struct PromptSuggestion: Decodable {
    let sessionId: String
    let text: String
}

struct StatusEvent: Decodable {
    let sessionId: String
    let status: String
    let modified: String?
}

struct TitleEvent: Decodable {
    let sessionId: String
    let title: String
}

/// `session_deleted`: another client deleted a session.
struct DeletedEvent: Decodable {
    let sessionId: String
}

struct SendOutcome: Decodable {
    /// The new index entry, flattened into a snapshot; only on the send that created it.
    let snapshot: SessionItem?
    let queued: Queued?
}

struct Queued: Decodable, Hashable {
    let id: String
    let text: String
    let attachmentPaths: [String]
    /// A relayed prompt's clamp, read off its sender so it holds the same length once delivered.
    let lines: Int

    enum CodingKeys: String, CodingKey { case id, text, attachmentPaths, from }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        text = try c.decode(String.self, forKey: .text)
        attachmentPaths = (try? c.decode([String].self, forKey: .attachmentPaths)) ?? []
        let from = try? c.decodeIfPresent(Sender.self, forKey: .from)
        lines = clampLines(fromId: from?.sessionId, routine: from?.routine ?? false)
    }

    /// The server names files and archives pictures only as it hands the message over, so a waiting one is
    /// drawn off its paths, as it will read once sent. `asFiles` are the pictures known to go as files, being too big.
    func images(_ asFiles: Set<String> = []) -> [ImageRef] {
        attachmentPaths.filter { Self.picture($0) && !asFiles.contains($0) }.map { ImageRef(path: $0, url: nil, mimeType: nil) }
    }
    func said(_ asFiles: Set<String> = []) -> String {
        let files = attachmentPaths.filter { !Self.picture($0) || asFiles.contains($0) }
        let mentions = files.filter { !$0.contains(/[#"]/) }.map { "@\"\($0)\"" }.joined(separator: " ")
        let named = files.filter { $0.contains(/[#"]/) }.map { "Attached file: \($0)" }
        return ([text, mentions] + named).filter { !$0.isEmpty }.joined(separator: "\n")
    }

    /// `attachments.rs`'s `IMAGE_TYPES`.
    private static func picture(_ path: String) -> Bool {
        ["png", "jpg", "jpeg", "gif", "webp"].contains((path as NSString).pathExtension.lowercased())
    }
}

/// One of `list_slash_commands`' answer: what `/` offers in a session.
struct SlashCommand: Decodable, Hashable {
    let name: String
    let description: String
    /// What the command takes after its name, `<model>`; empty for most.
    let argumentHint: String?
    let aliases: [String]?
}

/// One of `search_files`' answer: a path in the project, its name split from its folder.
struct FileMatch: Decodable, Hashable {
    let path: String
    let name: String
    let dir: String
}

// MARK: Events

struct AgentEvent: Decodable, Identifiable {
    let id: String
    let sessionId: String
    let ts: String?
    /// `claude_code`, `fx`…; absent from an older server.
    let harness: String?
    /// Set on a subagent's own events, which the chat does not draw.
    let subagent: JSON?
    let payload: Payload
}

struct PermissionOption: Decodable, Hashable {
    let id: String
    let label: String
    let behavior: String
    /// `once`, `always_rule`, `always_directory`, `switch_mode` or `deny`; absent from an older server.
    let kind: String?
}

struct PermissionRequest: Decodable, Hashable {
    let requestId: String
    let toolName: String
    let displayName: String?
    let title: String?
    let description: String?
    let input: JSON?
    let options: [PermissionOption]
}

struct QuestionOption: Decodable, Hashable {
    let label: String
    let description: String?
}

struct Question: Decodable, Hashable {
    let question: String
    let header: String?
    let multiSelect: Bool
    let options: [QuestionOption]
    /// False on pi's select and confirm, which take an offered option or nothing.
    let freeText: Bool?
}

struct QuestionsRequest: Decodable, Hashable {
    let requestId: String
    let questions: [Question]
}

/// `dray secret request`'s card (#1578). Logged, unlike a permission card, and
/// closed only by a `secret_answered` naming its `requestId`.
struct SecretRequest: Decodable, Hashable {
    let requestId: String
    let name: String
    let label: String?
    let reason: String
    let url: String?
    /// Every secret saved on the machine that answers.
    let savedNames: [String]?
    /// The saved one offered first; absent where none comes close.
    let closest: String?
    /// The task's own record of asking its bot on another machine: a line here, never a card.
    let bot: Bool?
    /// Set in a bot's chat: the task on another machine the card answers.
    let task: SecretTask?
    /// Shared by the names one `dray secret request` asked together, which draw as one card.
    let group: String?
    /// Set by `dray secret signin`: a sign-in at `url` in place of a value.
    let signIn: SignIn?
}

/// What a sign-in card shows beside its link: a device code to copy, or a field
/// to paste back the code the page shows.
struct SignIn: Decodable, Hashable {
    /// "Sign in to GitHub".
    let service: String
    let code: String?
    let paste: Bool?
}

/// The task on another machine a bot's secret card answers.
struct SecretTask: Decodable, Hashable {
    let sessionId: String
    let title: String
    let machine: String
    /// The card's saved names are the task's machine's, looked in before the bot's: Use saved reads there.
    let savedThere: Bool?
    /// That machine's vault is locked behind its passphrase, so reading a saved one there sends it.
    let locked: Bool?
}

/// `vault.rs`'s `VaultStatus`: whether a server's saved secrets read now, and what keeps their key.
struct VaultStatus: Decodable, Hashable {
    let keeper: String
    let state: String

    var locked: Bool { state == "locked" }
    /// A passphrase vault with none set yet: the first save sets one.
    var unset: Bool { state == "no_passphrase" }
    /// False on a vault the OS keystore keeps, which unlocks by asking it again.
    var takesPassphrase: Bool { keeper == "passphrase" }
}

/// An agent's ask held behind a locked vault, closed by a `secret_answered` with this id and
/// outcome `unlocked`. A server today draws the secret card instead; an older build may have left one.
struct VaultUnlockRequest: Decodable, Hashable {
    let requestId: String
    let names: [String]?
}

/// How a secret card closed: `saved`, `declined`, `replaced`, `used`, `withdrawn` or `unlocked`. Never the value.
struct SecretAnswer: Decodable, Hashable {
    let requestId: String
    let name: String
    let outcome: String
    let kept: Bool?
    let auto: Bool?
    let task: SecretTask?
    /// The service a sign-in card named: its line reads "Signed in to GitHub".
    let signIn: String?

    /// A card a newer one replaced, the agent took back or an unlock closed goes silently.
    var draws: Bool { ["saved", "declined", "used", "signed_in"].contains(outcome) }
}

/// A picture on a prompt or a tool result. `path` is the archived copy under
/// `~/.dray/attachments`, read through the server's `/file`.
struct ImageRef: Decodable, Hashable {
    let path: String?
    let url: String?
    let mimeType: String?
}

/// One entry that may fail alone, so a bad image costs that image.
private struct LenientImage: Decodable {
    let ref: ImageRef?
    init(from decoder: Decoder) { ref = try? ImageRef(from: decoder) }
}

/// A list of images that never fails its event: absent or malformed reads as none.
func decodeImages(_ c: KeyedDecodingContainer<Key>) -> [ImageRef] {
    ((try? c.decode([LenientImage].self, forKey: "images")) ?? []).compactMap(\.ref)
}

struct ToolResult: Decodable {
    let text: String
    let isError: Bool
    let images: [ImageRef]
    /// `text` is a prefix the server cut (`lite`); the call's own read brings the rest.
    let cut: Bool

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        text = try c.decode(String.self, forKey: "text")
        isError = try c.decodeIfPresent(Bool.self, forKey: "isError") ?? false
        images = decodeImages(c)
        cut = isCut(try? c.decode(JSON.self, forKey: "structured"))
    }
}

/// Who relayed a `user_message`: the fields the transcripts read, each optional.
private struct Sender: Decodable {
    let title: String?
    let sessionId: String?
    let botId: String?
    let routine: Bool?
    let ask: Bool?
}

enum Payload: Decodable {
    case turnCompleted(failed: Bool, finalText: String?)
    /// `queued` is a prompt typed into a running turn, which answers it inside that turn.
    /// `kickoff` is Dray's own prompt (a bot's greeting or review), drawn as nothing; `fromBot` names a bot that sent it.
    /// `replyTo`: what it answers, quoted at the top of its bubble. `fromAsk`: sent with `--ask`, so the
    /// reply is passed back to the bot that asked.
    case userMessage(text: String, fromTitle: String?, fromId: String?, queued: Bool, images: [ImageRef],
                     kickoff: Bool = false, fromBot: String? = nil, replyTo: ReplyRef? = nil, fromRoutine: Bool = false,
                     fromAsk: Bool = false)
    case assistantText(String)
    case toolStarted(callId: String, name: String, toolType: String, input: JSON, title: String?)
    case toolCompleted(callId: String, result: ToolResult)
    case permissionRequested(PermissionRequest)
    case questionsAsked(QuestionsRequest)
    case permissionDecided(requestId: String)
    case backgroundTasks([BackgroundTask])
    /// A subagent or backgrounded shell's lifecycle; which run is on the event's `subagent`.
    /// `agentId` is the harness's handle, what `stop_task` names; empty where it names none.
    case subagentStarted(agentId: String, label: String?, description: String?)
    case subagentProgress(agentId: String, description: String?)
    case subagentCompleted(agentId: String)
    /// A merge card a bot posted, or Dray did once the PR was ready.
    case mergeCard(MergeCard)
    /// GitHub issues a bot showed the reader, and one the reader handed back to it.
    case issueCard(IssueCard)
    case issueApproved(cardId: String, number: Int)
    /// A session a bot chat started, logged by the server as it made it.
    case taskStarted(taskId: String, title: String?)
    /// Lessons a bot turn filed, one per file, and one taken back.
    case learned(commit: String, files: [Lesson])
    case learnedUndone(commit: String, path: String)
    /// An emoji on a message: a bot's on one the user typed, or with `byUser` the user's on the bot's.
    case reaction(messageId: String, emoji: String, byUser: Bool = false)
    /// The task moved to another agent (#1414). Draws nothing: the reader picked it.
    case agentSwitched(to: String)
    case secretRequested(SecretRequest)
    case secretAnswered(SecretAnswer)
    case vaultUnlockRequested(VaultUnlockRequest)
    case error(String)
    case other(String)

    /// A payload whose shape moved decodes as `.other` rather than failing the
    /// event, and with it the whole list it arrived in.
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        let type = (try? c.decode(String.self, forKey: "type")) ?? "unknown"
        do {
            switch type {
            case "turn_completed":
                // A user's Stop ends a turn as `error` too; the desktop's `drawsFailure` rule.
                let stop = try c.decodeIfPresent(String.self, forKey: "stopReason") ?? ""
                self = .turnCompleted(
                    failed: try c.decode(String.self, forKey: "status") == "error" && !stop.hasPrefix("aborted"),
                    finalText: try c.decodeIfPresent(String.self, forKey: "finalText"))
            case "user_message":
                // Only the fields read, and never a throw: a sender also carries
                // Bools and a number (`routine`, `ask`, `hop`), which a string map
                // refused whole, drawing a routine's report as the reader's own.
                let from = try? c.decodeIfPresent(Sender.self, forKey: "from")
                self = .userMessage(
                    text: try c.decode(String.self, forKey: "text"),
                    fromTitle: from?.title, fromId: from?.sessionId,
                    queued: (try? c.decode(Bool.self, forKey: "queued")) ?? false,
                    images: decodeImages(c),
                    kickoff: (try? c.decode(Bool.self, forKey: "kickoff")) ?? false,
                    fromBot: from?.botId,
                    replyTo: try? c.decodeIfPresent(ReplyRef.self, forKey: "replyTo"),
                    fromRoutine: from?.routine ?? false,
                    fromAsk: from?.ask ?? false)
            case "assistant_text":
                self = .assistantText(try c.decode(String.self, forKey: "text"))
            case "tool_call_started":
                self = .toolStarted(
                    callId: try c.decode(String.self, forKey: "callId"),
                    name: try c.decode(String.self, forKey: "name"),
                    toolType: (try? c.decode(String.self, forKey: "toolType")) ?? "other",
                    input: (try? c.decode(JSON.self, forKey: "input")) ?? .null,
                    title: try c.decodeIfPresent(String.self, forKey: "title"))
            case "tool_call_completed":
                self = .toolCompleted(
                    callId: try c.decode(String.self, forKey: "callId"),
                    result: try c.decode(ToolResult.self, forKey: "result"))
            case "permission_requested":
                self = .permissionRequested(try PermissionRequest(from: decoder))
            case "questions_asked":
                self = .questionsAsked(try QuestionsRequest(from: decoder))
            case "permission_decided":
                self = .permissionDecided(requestId: try c.decode(String.self, forKey: "requestId"))
            case "background_tasks_changed":
                self = .backgroundTasks(try c.decode([BackgroundTask].self, forKey: "tasks"))
            case "subagent_started":
                self = .subagentStarted(agentId: (try? c.decode(String.self, forKey: "agentId")) ?? "",
                                        label: try? c.decode(String.self, forKey: "label"),
                                        description: try? c.decode(String.self, forKey: "description"))
            case "subagent_progress":
                self = .subagentProgress(agentId: (try? c.decode(String.self, forKey: "agentId")) ?? "",
                                         description: try? c.decode(String.self, forKey: "description"))
            case "subagent_completed":
                self = .subagentCompleted(agentId: (try? c.decode(String.self, forKey: "agentId")) ?? "")
            case "error":
                self = .error(try c.decode(String.self, forKey: "message"))
            case "merge_card":
                self = .mergeCard(try MergeCard(from: decoder))
            case "issue_card":
                self = .issueCard(try IssueCard(from: decoder))
            case "issue_approved":
                self = .issueApproved(cardId: try c.decode(String.self, forKey: "cardId"),
                                      number: try c.decode(Int.self, forKey: "number"))
            case "task_started":
                self = .taskStarted(taskId: try c.decode(String.self, forKey: "taskId"),
                                    title: try? c.decode(String.self, forKey: "title"))
            case "learned":
                self = .learned(commit: try c.decode(String.self, forKey: "commit"),
                                files: try c.decode([Lesson].self, forKey: "files"))
            case "learned_undone":
                self = .learnedUndone(commit: try c.decode(String.self, forKey: "commit"),
                                      path: try c.decode(String.self, forKey: "path"))
            case "reaction":
                self = .reaction(messageId: try c.decode(String.self, forKey: "messageId"),
                                 emoji: try c.decode(String.self, forKey: "emoji"),
                                 byUser: (try? c.decode(Bool.self, forKey: "byUser")) ?? false)
            case "agent_switched":
                self = .agentSwitched(to: try c.decode(String.self, forKey: "to"))
            case "secret_requested":
                self = .secretRequested(try SecretRequest(from: decoder))
            case "secret_answered":
                self = .secretAnswered(try SecretAnswer(from: decoder))
            case "vault_unlock_requested":
                self = .vaultUnlockRequested(try VaultUnlockRequest(from: decoder))
            default:
                self = .other(type)
            }
        } catch {
            self = .other(type)
        }
    }

    /// Superseded or running counters the server never logs either.
    var isTransient: Bool {
        if case .other(let t) = self { return ["delta", "usage_update", "model_request_started", "repo_changed"].contains(t) }
        return false
    }

    /// The words of a message sent, whoever sent it.
    var prompt: String? {
        if case .userMessage(let text, _, _, _, _, _, _, _, _, _) = self { return text }
        return nil
    }

    var askId: String? {
        switch self {
        case .permissionRequested(let r): r.requestId
        case .questionsAsked(let r): r.requestId
        default: nil
        }
    }

    /// The id of a card in `Store.secretAsks`: a secret's, or a locked vault's. Never a task's ask
    /// of its bot on another machine, which is that chat's card.
    var secretAskId: String? {
        switch self {
        case .secretRequested(let r) where r.bot != true: r.requestId
        case .vaultUnlockRequested(let r): r.requestId
        default: nil
        }
    }
}

/// One task the child still holds: a backgrounded shell or a subagent.
struct BackgroundTask: Decodable, Hashable {
    let taskId: String
    /// `local_bash`, `local_agent`; free-form.
    let taskType: String?
    let description: String?
}

/// `dray session merge-card`'s card: the task, its repo and the PR to land.
struct MergeCard: Decodable, Hashable {
    let taskId: String
    let title: String
    /// The repo root, where `pr_marks` and `merge_pr` run.
    let projectPath: String
    let branch: String
    let number: Int
    let url: String
    /// The machine holding the task, where it is not the chat's; `repo` comes with it.
    var machine: String? = nil
    var repo: String? = nil

    /// Where `pr_marks` and `merge_pr` run on the chat's server: the checkout, or for a
    /// task on another machine its repo's key, read through `gh` or `glab` (`cardRepo`).
    var prPath: String { repo.map(slugKey) ?? projectPath }
}

/// The key a server reads a repo's PRs through with no checkout: `github:owner/name`,
/// or a GitLab project's `gitlab:host/group/project` as it already is (`slugKey` in `pr.ts`).
func slugKey(_ slug: String) -> String {
    slug.hasPrefix("gitlab:") ? slug : "github:\(slug)"
}

/// `dray session issue-card`'s card: one repo's issues, as GitHub had them when posted.
struct IssueCard: Decodable, Hashable {
    /// `owner/name`, or a tracker plugin's id.
    let repo: String
    /// What that plugin calls itself.
    let trackerName: String?
    let issues: [IssueCardRow]
}

/// `WEB-12` out of a plugin's address, `jira:WEB-12`; nil for any other tracker's identifier.
func pluginKey(_ identifier: String) -> String? {
    guard !identifier.contains("#"), !identifier.contains("/"), let at = identifier.firstIndex(of: ":") else { return nil }
    return String(identifier[identifier.index(after: at)...])
}

struct IssueCardRow: Decodable, Hashable, Identifiable {
    let number: Int
    let title: String
    let url: String
    let closed: Bool
    /// The issues page's `IssueLabel`, apart because Dray Island compiles this file without that one.
    let labels: [Label]
    /// A tracker plugin's address, `jira:WEB-12`; nil on GitHub's and GitLab's, which `number` names.
    let identifier: String?
    var id: Int { number }
    var name: String { identifier.map { pluginKey($0) ?? $0 } ?? "#\(number)" }

    struct Label: Decodable, Hashable {
        let name: String
        let color: String
    }
}

/// One lesson a bot's turn changed: a file of its instructions or memory, or a skill's whole folder.
struct Lesson: Decodable, Hashable {
    let path: String
    /// `instructions`, `skill` or `memory`.
    let kind: String
    /// `added`, `changed` or `removed`.
    let change: String
    let summary: String
}

/// What a "Learned" row changed, before and after, as `bot_learned_diff` answers it: one file, or a
/// skill's changed files joined.
struct LearnedDiff: Decodable {
    let path: String
    let before: String
    let after: String
}
