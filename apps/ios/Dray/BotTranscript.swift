import Foundation

/// One thing a bot's chat draws: the conversation, not the work. The desktop's
/// `botItems` in `botTranscript.ts`; keep the two in step.
enum BotItem: Identifiable {
    /// `reaction`: the bot's emoji on it, the newest where it reacted twice. `replyTo`: what it answers.
    case user(id: String, text: String, images: [ImageRef], reaction: String?, ts: String?, replyTo: ReplyRef? = nil)
    /// `reaction`: the reader's emoji on it. `sessionId`: the session of the chat it was said in, which a reaction names.
    /// `repliedTo`: the bots whose `--ask` it answers, which Dray passes it back to.
    case assistant(id: String, text: String, reaction: String?, sessionId: String, ts: String?, repliedTo: [AskingBot] = [])
    /// A failed turn's sentence, or an error the harness raised.
    case notice(id: String, text: String, ts: String?)
    case card(id: String, MergeCard, ts: String?)
    /// `sessionId`: the session it was posted in, which `approve_issue` names; `started`: its issues already handed back.
    case issues(id: String, IssueCard, sessionId: String, started: Set<Int>, ts: String?)
    /// "Started a new task", from the server's `task_started`, or in an older
    /// log a `dray session new` and the id it printed.
    case task(id: String, sessionId: String, title: String?, ts: String?)
    /// "Messaged", from a `dray session send`; consecutive ones fold into one row.
    case sent(id: String, target: String, ts: String?)
    /// A message another bot sent this one.
    case botMessage(id: String, botId: String, title: String, text: String, ts: String?)
    /// "Messaged" another bot, by the id `dray bot send` printed where it did.
    case botSent(id: String, name: String, botId: String?, ts: String?)
    /// `sessionId`: the session it was logged in, which `bot_learned_diff` and `bot_undo_learned` name.
    case learned(id: String, lesson: Lesson, commit: String, sessionId: String, undone: Bool, ts: String?)
    /// A closed secret card: "Saved GH_TOKEN for 24 hours", "Sent GH_TOKEN to <task>".
    case secret(AgentEvent)

    var id: String {
        switch self {
        case .user(let id, _, _, _, _, _), .assistant(let id, _, _, _, _, _), .notice(let id, _, _), .card(let id, _, _),
             .issues(let id, _, _, _, _), .task(let id, _, _, _), .sent(let id, _, _), .botMessage(let id, _, _, _, _), .botSent(let id, _, _, _),
             .learned(let id, _, _, _, _, _): id
        case .secret(let e): e.id
        }
    }

    var ts: String? {
        switch self {
        case .user(_, _, _, _, let ts, _), .assistant(_, _, _, _, let ts, _), .notice(_, _, let ts), .card(_, _, let ts),
             .issues(_, _, _, _, let ts), .task(_, _, _, let ts), .sent(_, _, let ts), .botMessage(_, _, _, _, let ts), .botSent(_, _, _, let ts),
             .learned(_, _, _, _, _, let ts): ts
        case .secret(let e): e.ts
        }
    }
}

/// A bot that asked this one something with `dray bot send --ask`.
struct AskingBot: Equatable {
    let botId: String
    let title: String
}

/// A drawn row: an item, or a run of sends folded into one "Messaged" line.
enum BotRow: Identifiable {
    case item(BotItem)
    case talk(id: String, targets: [String], ts: String?)

    var id: String {
        switch self {
        case .item(let i): i.id
        case .talk(let id, _, _): id
        }
    }

    var ts: String? {
        switch self {
        case .item(let i): i.ts
        case .talk(_, _, let ts): ts
        }
    }
}

/// The chat's items from one session's events. Task reports carry no row: the
/// bot's reply already says what they held. Kickoffs and review turns draw nothing.
func botItems(_ events: [AgentEvent]) -> [BotItem] {
    let main = events.filter { $0.subagent == nil }
    var undone = Set<String>()
    for e in main { if case .learnedUndone(let commit, let path) = e.payload { undone.insert("\(commit)\0\(path)") } }
    // Read whole first, since a reaction lands after its message; the newest wins.
    var reactions: [String: String] = [:]
    var mine: [String: String] = [:]
    for e in main {
        guard case .reaction(let messageId, let emoji, let byUser) = e.payload else { continue }
        if byUser { mine[messageId] = emoji } else { reactions[messageId] = emoji }
    }
    // Tasks the server logged; a bot's call is read only for an id none names,
    // as a log from before that event holds.
    var announced = Set<String>()
    for e in main { if case .taskStarted(let id, _) = e.payload { announced.insert(id.lowercased()) } }
    var started: [String: Set<Int>] = [:]
    for e in main { if case .issueApproved(let card, let n) = e.payload { started[card, default: []].insert(n) } }

    var items: [BotItem] = []
    var starts = Set<String>()
    var sends: [String: [(target: String, bot: Bool)]] = [:]
    var review = false
    // Asks this turn will answer, where each landed and the asking chat's session: the server passes the
    // turn's last reply back unless the bot wrote to the asker itself, by bot or into that chat by id.
    var asks: [(bot: AskingBot, at: Int, chat: String)] = []
    for e in main {
        switch e.payload {
        case .userMessage(let text, let fromTitle, let fromId, _, let images, let kickoff, let fromBot, let replyTo, _, let ask):
            review = kickoff && text.hasPrefix("Review:")
            if let fromBot, ask { asks.append((AskingBot(botId: fromBot, title: fromTitle ?? ""), items.count, (fromId ?? "").lowercased())) }
            if let fromBot {
                items.append(.botMessage(id: e.id, botId: fromBot, title: fromTitle ?? "",
                                         text: stripSender(text, title: fromTitle, id: fromId, bot: true), ts: e.ts))
            } else if fromId != nil {
                continue
            } else if !kickoff {
                items.append(.user(id: e.id, text: text, images: images, reaction: reactions[e.id], ts: e.ts, replyTo: replyTo))
            }
        case .assistantText(let text):
            if !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !review {
                items.append(.assistant(id: e.id, text: text, reaction: mine[e.id], sessionId: e.sessionId, ts: e.ts))
            }
        case .error(let message):
            items.append(.notice(id: e.id, text: message, ts: e.ts))
        case .mergeCard(let card):
            items.append(.card(id: e.id, card, ts: e.ts))
        case .issueCard(let card):
            items.append(.issues(id: e.id, card, sessionId: e.sessionId, started: started[e.id] ?? [], ts: e.ts))
        case .secretAnswered(let a) where a.draws:
            items.append(.secret(e))
        case .taskStarted(let taskId, let title):
            items.append(.task(id: e.id, sessionId: taskId.lowercased(), title: title, ts: e.ts))
        case .learned(let commit, let files):
            for f in files {
                items.append(.learned(id: "\(e.id):\(f.path)", lesson: f, commit: commit, sessionId: e.sessionId,
                                      undone: undone.contains("\(commit)\0\(f.path)"), ts: e.ts))
            }
        case .turnCompleted(let failed, let finalText):
            // A review ends with its turn: a hand-back's turn logs no prompt (#2239).
            review = false
            let replyAt = items.lastIndex { if case .assistant = $0 { true } else { false } }
            let answered = replyAt.map { l in asks.filter { $0.at <= l }.map { $0.bot } } ?? []
            asks = []
            if !failed, let replyAt, !answered.isEmpty,
               case .assistant(let id, let text, let reaction, let sessionId, let ts, _) = items[replyAt] {
                items[replyAt] = .assistant(id: id, text: text, reaction: reaction, sessionId: sessionId, ts: ts, repliedTo: answered)
            }
            guard failed else { continue }
            let said = finalText?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            // The harness says a failure twice; the red row wins.
            if !said.isEmpty, case .assistant(_, let last, _, _, _, _)? = items.last,
               last.trimmingCharacters(in: .whitespacesAndNewlines) == said {
                items.removeLast()
            }
            items.append(.notice(id: e.id, text: said.isEmpty ? "Turn failed" : said, ts: e.ts))
        case .toolStarted(let callId, _, _, let input, _):
            guard let cmd = command(input) else { continue }
            let plain = unquoted(cmd)
            if plain.firstMatch(of: startsSession) != nil { starts.insert(callId) }
            let s = sentMessages(cmd, plain)
            if !s.isEmpty { sends[callId] = s }
        case .toolCompleted(let callId, let result) where !result.isError:
            if starts.contains(callId), let m = result.text.firstMatch(of: taskId),
               !announced.contains(String(m.output.1).lowercased()) {
                items.append(.task(id: callId, sessionId: String(m.output.1).lowercased(), title: nil, ts: e.ts))
            }
            var botIds = result.text.matches(of: botSentLine).map { String($0.output.1).lowercased() }
            for (i, s) in (sends[callId] ?? []).enumerated() {
                let key = "\(callId):\(i)"
                if s.bot {
                    let botId = botIds.isEmpty ? nil : botIds.removeFirst()
                    asks.removeAll { $0.bot.botId == botId || $0.bot.botId == s.target || $0.bot.title.lowercased() == s.target.lowercased() }
                    items.append(.botSent(id: key, name: s.target, botId: botId, ts: e.ts))
                } else {
                    asks.removeAll { $0.chat.hasPrefix(s.target.lowercased()) }
                    items.append(.sent(id: key, target: s.target, ts: e.ts))
                }
            }
        default:
            break
        }
    }
    return items
}

/// The bots each reply answers, by its event id: Dray passes it back to them, so it is
/// not said to the reader and draws as "Replied to" alone (#2357).
func repliesToBots(_ items: [BotItem]) -> [String: [AskingBot]] {
    var out: [String: [AskingBot]] = [:]
    for case .assistant(let id, _, _, _, _, let to) in items where !to.isEmpty { out[id] = to }
    return out
}

/// Folds each run of task sends with nothing between into one "Messaged" row.
func botRows(_ items: [BotItem]) -> [BotRow] {
    var out: [BotRow] = []
    for item in items {
        if case .sent(let id, let target, let ts) = item {
            if case .talk(let runId, let targets, let runTs)? = out.last {
                out[out.count - 1] = .talk(id: runId, targets: targets + [target], ts: runTs)
            } else {
                out.append(.talk(id: id, targets: [target], ts: ts))
            }
        } else {
            out.append(.item(item))
        }
    }
    return out
}

/// Where unread replies begin: the first of the bot's replies after the
/// reader's own last message. The desktop's `firstUnread`.
func firstUnread(_ items: [BotItem]) -> String? {
    var mark: String?
    for item in items {
        switch item {
        case .user: mark = nil
        case .assistant(let id, _, _, _, _, _) where mark == nil: mark = id
        default: break
        }
    }
    return mark
}

/// Where unread replies begin among the items up to `upTo`, the last one the
/// chat held when it opened. Nil while not yet known: the reader's last message
/// may sit above what is loaded, so it waits for one of theirs or the whole chat
/// (`complete`). The desktop's `unreadStart`; `.some(nil)` is "settled, none".
func unreadStart(_ items: [BotItem], upTo: String, complete: Bool) -> String?? {
    let seen = items.firstIndex { $0.id == upTo }.map { Array(items[...$0]) } ?? items
    let mine = seen.contains { if case .user = $0 { true } else { false } }
    guard complete || mine else { return nil }
    return .some(firstUnread(seen))
}

/// The tool the bot is on now, for the orb line: "Bash dray session new …".
/// Nil once its turn has no call left open.
func currentTool(_ events: [AgentEvent]) -> String? {
    var done = Set<String>()
    for e in events.reversed() where e.subagent == nil {
        switch e.payload {
        case .userMessage, .turnCompleted: return nil
        case .toolCompleted(let id, _): done.insert(id)
        case .toolStarted(let id, let name, let toolType, let input, _) where !done.contains(id):
            let label = toolLabel(name, pending: true)
            return toolSummary(name, toolType, input).map { "\(label) \($0)" } ?? label
        default: break
        }
    }
    return nil
}

/// Whether the newest prompt is Dray's hidden review, whose reply never draws.
/// A turn closed since that prompt means this one opened with none, like a hand-back's.
func inReviewTurn(_ events: [AgentEvent]) -> Bool {
    for e in events.reversed() where e.subagent == nil {
        if case .turnCompleted = e.payload { return false }
        if case .userMessage(let text, _, _, _, _, let kickoff, _, _, _, _) = e.payload { return kickoff && text.hasPrefix("Review:") }
    }
    return false
}

// MARK: Reading the bot's commands

private let startsSession = /\bdray\s+(session\s+new|new)\b/
private let taskId = /(?im)^\s*([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\s*$/
/// What `dray bot send` prints, in `apps/cli/src/bot.rs`.
private let botSentLine = /(?im)^(?:Sent to|Queued for) bot ".*" \(([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\)\.$/
/// A session id, or a prefix of one long enough to name it.
private let sessionIdLike = /(?i)^[0-9a-f][0-9a-f-]{7,}$/

private func regex(_ p: String, _ o: NSRegularExpression.Options = []) -> NSRegularExpression {
    try! NSRegularExpression(pattern: p, options: o)
}
/// Where a `dray` command may start; the words after it say whether it sends.
private let drayStart = regex(#"\bdray(?=[ \t])"#)
private let heredoc = regex(#"<<-?[ \t]*(['"]?)(\w+)\1[^\n]*\n[\s\S]*?\n[ \t]*\2(?=[ \t]*(?:\n|\)|$))"#)
private let subshell = regex(#"\$\(\s*\w+\s+"#)
private let opener = regex(#"(?<!<)<<(?!<)-?[ \t]*(?:'([^'\n]+)'|"([^"\n]+)"|([^\s'"<>;&|()]+))"#)

/// A Bash call's command: a string, or argv joined.
private func command(_ input: JSON) -> String? {
    switch input["command"] {
    case .string(let s)?: s
    case .array(let a)?: a.compactMap(\.string).joined(separator: " ")
    default: nil
    }
}

/// The length of `re`'s match starting exactly at `at`, or 0: JS's sticky flag.
private func stuck(_ re: NSRegularExpression, _ s: String, _ at: Int) -> Int {
    let n = (s as NSString).length
    guard at <= n else { return 0 }
    return re.firstMatch(in: s, options: [.anchored, .withTransparentBounds], range: NSRange(location: at, length: n - at))?.range.length ?? 0
}

/// `cmd` with every quoted string, escape and heredoc blanked to spaces, so a
/// `dray … send` spelled inside a message is never read as a command. Same
/// length in UTF-16, so an index into it is an index into `cmd`.
func unquoted(_ cmd: String) -> String {
    let s = cmd as NSString
    let n = s.length
    var out: [unichar] = []
    out.reserveCapacity(n)
    var i = 0
    func blank(_ end: Int) {
        while i < end { out.append(s.character(at: i) == 10 ? 10 : 32); i += 1 }
    }
    let lt: unichar = 60, nl: unichar = 10, slash: unichar = 92, single: unichar = 39, double: unichar = 34, dollar: unichar = 36
    var bodies: [String] = []
    while i < n {
        let c = s.character(at: i)
        if c == lt, let m = opener.firstMatch(in: cmd, options: [.anchored, .withTransparentBounds], range: NSRange(location: i, length: n - i)) {
            let word = (1...3).lazy.map { m.range(at: $0) }.first { $0.location != NSNotFound }.map(s.substring(with:)) ?? ""
            bodies.append(word)
            blank(i + m.range.length)
        } else if c == nl && !bodies.isEmpty {
            out.append(c)
            i += 1
            for word in bodies {
                let close = regex("^[ \\t]*\(NSRegularExpression.escapedPattern(for: word))[ \\t]*$\\n?", .anchorsMatchLines)
                // Unclosed, bash reads the body to the end of input and runs none of it.
                let m = close.firstMatch(in: cmd, range: NSRange(location: i, length: n - i))
                blank(m.map { $0.range.location + $0.range.length } ?? n)
            }
            bodies = []
        } else if c == slash {
            blank(min(i + 2, n))
        } else if c == single {
            let end = s.range(of: "'", range: NSRange(location: i + 1, length: n - i - 1)).location
            blank(end == NSNotFound ? n : end + 1)
        } else if c == double {
            var j = i + 1
            while j < n && s.character(at: j) != double {
                let sub = s.character(at: j) == dollar ? stuck(subshell, cmd, j) : 0
                let inner = sub > 0 ? stuck(heredoc, cmd, j + sub) : 0
                j += s.character(at: j) == slash ? 2 : inner > 0 ? sub + inner : 1
            }
            blank(min(j + 1, n))
        } else {
            out.append(c)
            i += 1
        }
    }
    return String(utf16CodeUnits: out, count: out.count)
}

/// Every `dray session send` and `dray bot send` in one command, with who to.
/// A session send to anything but an id — a loop's `"$id"` — is skipped rather
/// than drawn as a task that opens nothing. The message itself is never drawn.
func sentMessages(_ cmd: String, _ plain: String) -> [(target: String, bot: Bool)] {
    var out: [(target: String, bot: Bool)] = []
    for m in drayStart.matches(in: plain, range: NSRange(location: 0, length: (plain as NSString).length)) {
        guard let words = drayWords(cmd, m.range.location + m.range.length) else { continue }
        // `dray send` is `dray session send` spelled short.
        let bot = words.first == "bot"
        let path: Int
        if words.first == "send" {
            path = 1
        } else if (bot || words.first == "session") && words.count > 1 && words[1] == "send" {
            path = 2
        } else {
            continue
        }
        // No message after the target is no send.
        guard words.count >= path + 2 else { continue }
        let target = words[path]
        if !bot && target.wholeMatch(of: sessionIdLike) == nil { continue }
        out.append((target, bot))
    }
    return out
}

/// The words of the one `dray` command whose arguments start at `start` (a
/// UTF-16 offset), with the send commands' options taken out wherever clap lets
/// them sit: the global `--machine <name>` or `--machine=<name>`
/// (apps/cli/src/main.rs), `bot send`'s `--ask` (apps/cli/src/bot.rs), and a
/// `--` ending them. Stops at the command's end or once it holds a send's
/// target and message; `nil` for `--help`, which sends nothing.
private func drayWords(_ cmd: String, _ start: Int) -> [String]? {
    let s = cmd as NSString
    let n = s.length
    let space: UInt16 = 32, tab: UInt16 = 9, newline: UInt16 = 10, cr: UInt16 = 13
    let slash: UInt16 = 92, single: UInt16 = 39, double: UInt16 = 34
    let ends: Set<UInt16> = [59, 38, 124, newline] // ; & | and a new line
    var at = start
    var words: [String] = []
    var options = true
    var machine = false
    // `send <target> <message>`, or `session send …` and `bot send …`.
    while words.count < (words.first == "send" ? 3 : 4) {
        // A `\` line continuation is space to the shell.
        while at < n {
            let c = s.character(at: at)
            if c == space || c == tab { at += 1 }
            else if c == slash, at + 1 < n, s.character(at: at + 1) == newline { at += 2 }
            else { break }
        }
        guard at < n, !ends.contains(s.character(at: at)) else { break }
        // One shell word, unquoted. Only the target and the options are read
        // for their value, so a message this misreads costs nothing.
        let begin = at
        var value: [UInt16] = []
        while at < n {
            let c = s.character(at: at)
            if c == space || c == tab || c == cr || ends.contains(c) { break }
            if c == single {
                let close = s.range(of: "'", range: NSRange(location: at + 1, length: n - at - 1)).location
                let end = close == NSNotFound ? n : close
                for k in (at + 1)..<end { value.append(s.character(at: k)) }
                at = min(end + 1, n)
            } else if c == double {
                at += 1
                while at < n && s.character(at: at) != double {
                    if s.character(at: at) == slash && at + 1 < n { at += 1 }
                    value.append(s.character(at: at))
                    at += 1
                }
                at = min(at + 1, n)
            } else if c == slash {
                if at + 1 < n { value.append(s.character(at: at + 1)) }
                at = min(at + 2, n)
            } else {
                value.append(c)
                at += 1
            }
        }
        if at == begin { break }
        let v = String(utf16CodeUnits: value, count: value.count)
        if machine { machine = false }
        else if !options { words.append(v) }
        else if v == "--" { options = false }
        else if v == "--machine" { machine = true }
        else if v == "-h" || v == "--help" { return nil }
        else if v != "--ask" && !v.hasPrefix("--machine=") { words.append(v) }
    }
    return words
}
