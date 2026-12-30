import SwiftUI
import ThinkingOrbs

/// Opens a bot's task over its chat, so Back returns to the bot.
extension BotFace {
    /// Here rather than beside the face, which the alert extension compiles without `Bot`.
    init(bot: Bot, size: CGFloat = 20, state: FaceState = .idle, pace: Double = 0.5) {
        self.init(seed: bot.id, avatar: bot.avatar, size: size, state: state, pace: pace)
    }

    /// A task's face, in the state its row is in.
    init(task id: String, size: CGFloat, _ look: (state: FaceState, pace: Double)) {
        self.init(seed: id, size: size, state: look.state, pace: look.pace)
    }
}

struct OpenTaskKey: EnvironmentKey { static let defaultValue: ((SessionKey) -> Void)? = nil }
/// Selects a session in the list: another bot's chat, from a chip in this one.
struct OpenSessionKey: EnvironmentKey { static let defaultValue: ((SessionKey) -> Void)? = nil }

extension EnvironmentValues {
    var openTask: ((SessionKey) -> Void)? {
        get { self[OpenTaskKey.self] }
        set { self[OpenTaskKey.self] = newValue }
    }
    var openSession: ((SessionKey) -> Void)? {
        get { self[OpenSessionKey.self] }
        set { self[OpenSessionKey.self] = newValue }
    }
}

// MARK: The list's row

/// A bot in the list, the desktop sidebar's inbox row: its face, its name over
/// how long since it last spoke, and one line of its newest reply. The face
/// carries the state: typing-dot eyes while it works, alive while it waits on
/// the reader or a reply sits unread, with the badge beside it.
struct BotListRow: View {
    @Environment(Store.self) private var store
    let server: UUID
    let bot: Bot
    /// None until its first message: Dray Bot opens on its welcome with no session behind it.
    let chat: SessionKey?

    var body: some View {
        let item = chat.flatMap { store.items[$0] }
        // A task's card is drawn in this chat, so the bot waits on the reader too.
        let asking = (chat.map(store.isAsking) ?? false) || !store.hiddenAsks(store.botTasks(store.botChat(server, bot))).isEmpty
        let unread = item?.status == "completed"
        let preview = chat.flatMap { store.previews[$0] }
        HStack(spacing: Theme.Space.m) {
            let look = FaceState.of(busy: chat.map(store.working) ?? false, asking: asking, unread: unread)
            BotFace(bot: bot, size: 48, state: look.state, pace: look.pace)
                .overlay(alignment: .bottomTrailing) { badge(asking: asking, unread: unread, replies: preview?.replies ?? 0) }
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: Theme.Space.s) {
                    Text(bot.name)
                        .font(unread ? Theme.Font.body.font.weight(.semibold) : Theme.Font.body.font)
                        .foregroundStyle(Theme.text)
                        .lineLimit(1)
                    Spacer(minLength: 0)
                    if store.lost.contains(server) {
                        Image(systemName: "wifi.slash").font(Theme.Font.footnote.font).foregroundStyle(Theme.tertiary)
                    } else if let at = item.flatMap({ parseDate($0.modified) }) {
                        Text(shortAge(at)).font(Theme.Font.footnote.font.monospacedDigit()).foregroundStyle(Theme.tertiary)
                    }
                }
                // No line at all with nothing to say, so the name sits level with the face.
                // A server that words the line sends it plain; an older one sends the raw reply.
                let line = preview.flatMap { $0.plain == true ? $0.text : nil }
                    ?? previewLine(preview?.text ?? bot.greeting?.last ?? bot.welcome ?? "")
                if !line.isEmpty {
                    Text(line)
                        .font(Theme.Font.subhead)
                        .foregroundStyle(Theme.secondary)
                        .lineLimit(1)
                        .frame(maxWidth: .infinity, minHeight: 20, alignment: .leading)
                }
            }
        }
        .padding(.leading, 14)
        .padding(.trailing, Theme.Space.m)
        .padding(.vertical, Theme.Space.s)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }

    /// Ringed in the page's colour, the desktop's cut-out hole.
    @ViewBuilder private func badge(asking: Bool, unread: Bool, replies: Int) -> some View {
        if asking {
            Circle().fill(Theme.accent).frame(width: 12, height: 12)
                .overlay(Circle().stroke(Theme.page, lineWidth: 2.5))
                .offset(x: 1, y: 0)
                .accessibilityLabel("Waiting on you")
        } else if unread {
            Text(replies > 0 ? "\(replies)" : "")
                .font(.system(size: 11, weight: .semibold).monospacedDigit())
                .foregroundStyle(Theme.text)
                .frame(minWidth: 18, minHeight: 18)
                .background(Theme.unread, in: Capsule())
                .overlay(Capsule().stroke(Theme.page, lineWidth: 2.5))
                .offset(x: 2, y: 1)
                .accessibilityLabel(replies == 1 ? "1 new reply" : "\(replies) new replies")
        }
    }
}

/// A reply as one plain line: no fences, heading marks, emphasis or link syntax (`previewLine`).
func previewLine(_ text: String) -> String {
    var s = text.replacing(/```[\s\S]*?```/, with: " ")
    s = s.replacing(/(?m)^\s*(?:#{1,6}\s+|>\s?)+/, with: "")
    s = s.replacing(/[*`]+/, with: "")
    s = s.replacing(/\[([^\]]*)\]\([^)]*\)/) { String($0.output.1) }
    return s.split(whereSeparator: \.isWhitespace).joined(separator: " ")
}

/// A bot's header: a bot's folder is no project, so its face and name as a chip, which opens the bot.
struct BotTitle: View {
    let bot: Bot
    let edit: () -> Void

    var body: some View {
        Button(action: edit) {
            HStack(spacing: 6) {
                BotFace(bot: bot, size: 32)
                Text(bot.name).font(Theme.Font.headline).foregroundStyle(Theme.text).lineLimit(1)
            }
            .padding(.leading, 6)
            .padding(.trailing, 16)
            .frame(height: 44)
            .glassChip()
        }
        .buttonStyle(.plain)
        .frame(maxWidth: 240)
        .accessibilityLabel(bot.name)
        .accessibilityIdentifier("botChip")
    }
}

/// A bot with no chat yet, picked from a list showing bots alone.
struct BotStart: Hashable, Identifiable {
    let server: UUID
    let bot: Bot
    var id: String { "\(server)/\(bot.id)" }
}

/// That bot's page before its first message: its greeting, and the dock aimed
/// at its folder. The send starts the chat, which `started` opens in its place.
struct BotStartView: View {
    @Environment(Store.self) private var store
    @Bindable var task: NewTask
    let server: UUID
    let bot: Bot
    let started: (SessionKey) -> Void
    @State private var editing = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Theme.Space.s) {
                ForEach(Array((bot.greeting ?? bot.welcome.map { [$0] } ?? []).enumerated()), id: \.offset) { _, line in
                    MarkdownText(text: line)
                        .padding(.horizontal, Theme.Space.m)
                        .padding(.vertical, 10)
                        .background(Theme.card, in: .rect(cornerRadius: Theme.Radius.xl, style: .continuous))
                        .padding(.trailing, 32)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(Theme.Space.l)
        }
        .defaultScrollAnchor(.bottom)
        // The resting dock's height, as on the list: open, it covers the page.
        .contentMargins(.bottom, 160, for: .scrollContent)
        .overlay(alignment: .bottom) { VoiceDock(task: task, started: started) }
        .page()
        .navigationBarTitleDisplayMode(.inline)
        .modifier(BareTopEdge(on: true))
        .toolbar { ToolbarItem(placement: .principal) { BotTitle(bot: bot) { editing = true } } }
        .sheet(isPresented: $editing) { BotSheet(editing: (server, bot)) }
        // Re-aimed on every visit: a pick in the dock leaves the bot, and Back is not a send.
        .onAppear { task.aim(at: bot, on: server) }
        .onDisappear {
            if task.bot?.bot.id == bot.id { task.bot = nil }
            // The list draws no dock while sessions are hidden, so a recording left running
            // would have no Stop: stopped and kept, as `ReplyDock` does, its words here next visit.
            if Dictations.shared.state(.newSession) == .recording {
                Task { await Dictations.shared.stop(store, draft: .newSession) }
            }
        }
    }
}

// MARK: The chat

/// A bot's chat: the conversation, a line where it started or messaged a task,
/// merge cards, lessons, and a time label wherever 15 minutes passed between rows.
struct BotChatRows: View {
    /// Any of the chat's sessions: its rows reach only for the server.
    let key: SessionKey
    /// The whole chat's items, its sessions oldest first (`chatItems`).
    let items: [BotItem]
    /// The reply unread ones begin at, which the NEW divider sits above.
    let newFrom: String?

    var body: some View {
        let rows = botRows(items)
        ForEach(Array(rows.enumerated()), id: \.element.id) { i, row in
            if row.id == newFrom { NewDivider() }
            if let label = timeLabel(rows, i) {
                Text(label).font(Theme.Font.footnote).foregroundStyle(Theme.tertiary)
                    .frame(maxWidth: .infinity).padding(.top, Theme.Space.s)
            }
            BotRowView(key: key, row: row, late: late(items, row))
                .heldRow(row.id)
        }
    }

    /// Before the first row, and before any row 15 minutes or more after the one above.
    private func timeLabel(_ rows: [BotRow], _ i: Int) -> String? {
        guard let at = rows[i].ts.flatMap(parseDate) else { return nil }
        if i > 0, let before = rows[i - 1].ts.flatMap(parseDate), at.timeIntervalSince(before) < 15 * 60 { return nil }
        return chatTime(at)
    }

    /// A card the reader has written three times past shrinks to its one line.
    private func late(_ items: [BotItem], _ row: BotRow) -> Bool {
        guard case .item(.card(let id, _, _)) = row, let i = items.firstIndex(where: { $0.id == id }) else { return false }
        return items[(i + 1)...].filter { if case .user = $0 { true } else { false } }.count >= 3
    }
}

/// An agent's reply as a bot chat draws it: a card-filled bubble short of the trailing edge,
/// the reader's reaction beside its bottom corner.
struct ReplyBubble: View {
    let text: String
    var reaction: String? = nil
    /// Takes the reader's pick. Nil where nothing reacts: a settled chat, a reply quoted in a sheet.
    var react: ((String) -> Void)? = nil
    /// The message's event, which a quote jumps to.
    var eventId: String? = nil
    /// Puts it in the dock as a reply, on a swipe: the long press stays the reactions alone.
    var reply: (() -> Void)? = nil
    @State private var viewing: Gallery?

    var body: some View {
        MarkdownText(text: text, selectable: react == nil)
            // A picture opens among this reply's own, never the whole chat's.
            .environment(\.openImage) { ref in
                let shots = messageShots(text)
                guard let i = shots.firstIndex(where: { $0.ref == ref }) else { return }
                instantly { viewing = Gallery(shots: shots, start: i) }
            }
            .imageViewer($viewing)
            .padding(.horizontal, Theme.Space.m)
            .padding(.vertical, 10)
            .background(Theme.card, in: .rect(cornerRadius: Theme.Radius.xl, style: .continuous))
            // The press and the set are the bubble's own; the badge hangs outside both.
            .reactable(current: reaction, react)
            .reaction(reaction, mine: true)
            .jumpTarget(eventId)
            .swipeToReply(reply)
            .padding(.trailing, 32)
    }
}

/// Where the replies the reader has not seen begin, as a messenger marks it.
struct NewDivider: View {
    var body: some View {
        HStack(spacing: Theme.Space.m) {
            Rectangle().fill(Theme.border).frame(height: 1)
            Text("NEW").font(.system(size: 11, weight: .medium)).tracking(0.3).foregroundStyle(Theme.secondary)
            Rectangle().fill(Theme.border).frame(height: 1)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("New messages")
        .accessibilityIdentifier("new-divider")
    }
}

/// "Today 18:44", "Yesterday 18:44", "Tuesday 18:44", "Tue, Nov 10 18:21": the desktop's `chatTime`.
func chatTime(_ date: Date, now: Date = .now) -> String {
    let cal = Calendar.current
    let clock = date.formatted(.dateTime.hour(.twoDigits(amPM: .omitted)).minute(.twoDigits))
    if cal.isDateInToday(date) { return "Today \(clock)" }
    if cal.isDateInYesterday(date) { return "Yesterday \(clock)" }
    if now.timeIntervalSince(date) < 6 * 86400 { return "\(date.formatted(.dateTime.weekday(.wide))) \(clock)" }
    let sameYear = cal.component(.year, from: date) == cal.component(.year, from: now)
    let day = sameYear ? date.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day())
        : date.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day().year())
    return "\(day) \(clock)"
}

private struct BotRowView: View {
    @Environment(Store.self) private var store
    @Environment(\.reply) private var reply
    @Environment(\.openTask) private var openTask
    @Environment(\.openSession) private var openSession
    let key: SessionKey
    let row: BotRow
    let late: Bool
    @State private var expanded = false

    var body: some View {
        switch row {
        case .talk(_, let targets, _):
            talk(targets)
        case .item(let item):
            switch item {
            case .user(_, let text, let images, let reaction, _, let replyTo):
                UserBubble(text: text, from: nil, images: images, reaction: reaction, replyTo: replyTo)
            case .assistant(let id, let text, let reaction, let sessionId, _, let repliedTo):
                // The session it was said in, which an earlier one of the chat's still holds.
                let said = SessionKey(server: key.server, id: sessionId)
                // A routine's run sits in its bot's folder and draws as its chat, but the server refuses a reaction there.
                let closed = store.items[said].map { $0.archived == true || $0.routineRun != nil } ?? false
                if repliedTo.isEmpty {
                    ReplyBubble(text: text, reaction: reaction, react: closed ? nil : { emoji in Task { await store.react(said, id, emoji) } },
                                eventId: id, reply: reply.map { r in { r(ReplyRef(eventId: id, text: text)) } })
                        .frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    // Passed back to the bot that asked, so not said to the reader: the row alone, the words
                    // left to the other bot's chat (#2357).
                    VStack(alignment: .leading, spacing: Theme.Space.xs) {
                        ForEach(repliedTo, id: \.botId) { to in line("Replied to") { botChip(id: to.botId, name: to.title) } }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            case .notice(_, let text, _):
                FailureRow(text: text)
            case .card(_, let card, _):
                VStack(alignment: .leading, spacing: Theme.Space.s) {
                    MergeCardView(server: key.server, card: card, compact: late)
                    let pr = store.marks[ProjectKey(server: key.server, path: card.prPath)]?.values.first { $0.number == card.number }
                    if pr?.state == "OPEN", let bot = store.bot(key) { AutoMergeHint(server: key.server, bot: bot) }
                }
            case .issues(let id, let card, let sessionId, let started, _):
                IssueCardView(session: SessionKey(server: key.server, id: sessionId), cardId: id, card: card, started: started)
            case .task(_, let id, let title, _):
                line("Started a new task") { taskChip(id, title: title) }
            case .sent:
                EmptyView()
            case .botMessage(_, let botId, let title, let text, _):
                VStack(alignment: .trailing, spacing: Theme.Space.xs) {
                    line("Message from") { botChip(id: botId, name: title) }
                    UserBubble(text: text, from: nil, lines: 1)
                }
                .frame(maxWidth: .infinity, alignment: .trailing)
            case .botSent(_, let name, let botId, _):
                line("Messaged") { botChip(id: botId, name: name) }
            case .learned(_, let lesson, let commit, let sessionId, let undone, _):
                LearnedLine(session: SessionKey(server: key.server, id: sessionId), commit: commit, lesson: lesson, undone: undone)
            case .secret(let e):
                SecretLine(key: key, event: e)
            }
        }
    }

    private func line(_ verb: String, @ViewBuilder chip: () -> some View) -> some View {
        HStack(spacing: 6) {
            Text(verb).font(Theme.Font.subhead).foregroundStyle(Theme.tertiary)
            chip()
        }
    }

    /// The task by its index entry, or by a prefix of its id as `dray session send` takes one: on the
    /// bot's server first, then on any server, since a task on another machine (`--machine`) is that
    /// machine's, reached as a shared server or a paired one.
    private func task(_ id: String) -> SessionKey? {
        let exact = SessionKey(server: key.server, id: id)
        if store.items[exact] != nil { return exact }
        let prefix = id.lowercased()
        let hits = store.items.keys.filter { $0.id.hasPrefix(prefix) }
        let own = hits.filter { $0.server == key.server }
        if own.count == 1 { return own[0] }
        return hits.count == 1 ? hits[0] : nil
    }

    /// `fallback` names a task gone from the index, as a settled one is.
    private func taskChip(_ id: String, title fallback: String? = nil) -> some View {
        let found = task(id)
        let title = found.flatMap { store.items[$0]?.title }.flatMap { $0.isEmpty ? nil : $0 } ?? fallback ?? "Task"
        return Button { if let found { openTask?(found) } } label: {
            Chip(face: BotFace(seed: found?.id ?? id, size: 18), title: title)
        }
        .buttonStyle(.plain)
        .disabled(found == nil)
    }

    private func botChip(id: String?, name: String) -> some View {
        let bots = store.bots[key.server] ?? []
        let named = bots.filter { $0.name.lowercased() == name.lowercased() }
        let bot = bots.first { $0.id == id } ?? bots.first { $0.id == name } ?? (named.count == 1 ? named[0] : nil)
        let chat = bot.flatMap { store.botChat(key.server, $0).last }
        return Button { if let chat { openSession?(chat) } } label: {
            Chip(face: bot.map { BotFace(bot: $0, size: 18) } ?? BotFace(seed: id ?? name, size: 18), title: bot?.name ?? name)
        }
        .buttonStyle(.plain)
        .disabled(chat == nil)
    }

    /// One task names it; several stack their faces over "N tasks" and open to a line each.
    @ViewBuilder private func talk(_ targets: [String]) -> some View {
        var seen = Set<String>()
        let parties = targets.filter { seen.insert(task($0)?.id ?? $0).inserted }
        if parties.count == 1 {
            line("Messaged") { taskChip(parties[0]) }
        } else {
            VStack(alignment: .leading, spacing: Theme.Space.s) {
                line("Messaged") {
                    Button { withAnimation(Theme.motion) { expanded.toggle() } } label: {
                        HStack(spacing: 6) {
                            HStack(spacing: -8) {
                                ForEach(parties.prefix(3), id: \.self) { BotFace(seed: task($0)?.id ?? $0, size: 20) }
                            }
                            Text("\(parties.count) tasks").font(Theme.Font.subhead).foregroundStyle(Theme.text)
                            Chevron(open: expanded)
                        }
                    }
                    .buttonStyle(.plain)
                }
                if expanded {
                    VStack(alignment: .leading, spacing: Theme.Space.s) {
                        ForEach(parties, id: \.self) { taskChip($0) }
                    }
                    .padding(.leading, Theme.Space.m)
                    .overlay(alignment: .leading) { Rectangle().fill(Theme.border).frame(width: 1) }
                }
            }
        }
    }
}

/// A face and a name, inline in a line of the chat.
private struct Chip: View {
    let face: BotFace
    let title: String

    var body: some View {
        HStack(spacing: 5) {
            face
            Text(title).font(Theme.Font.subhead).foregroundStyle(Theme.text).lineLimit(1)
        }
    }
}

/// "Rule", "New skill", "Removed memory": `lessonKind`.
func lessonKind(_ l: Lesson) -> String {
    let base = ["instructions": "Rule", "skill": "Skill", "memory": "Memory"][l.kind] ?? "Lesson"
    switch l.change {
    case "added": return "New \(base.lowercased())"
    case "removed": return "Removed \(base.lowercased())"
    default: return base
    }
}

/// What a turn taught the bot, one lesson a line: the kind in grey, then the summary. A tap opens
/// the change beneath, and Undo lives only there, under it. The desktop's `LearnedLine`.
private struct LearnedLine: View {
    @Environment(Store.self) private var store
    let session: SessionKey
    let commit: String
    let lesson: Lesson
    let undone: Bool
    @State private var rows: [DiffRow]?
    @State private var open = false
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.Space.s) {
            Button { Task { await toggle() } } label: {
                HStack(spacing: 6) {
                    Text(lessonKind(lesson)).foregroundStyle(Theme.tertiary)
                    Text(lesson.summary).foregroundStyle(Theme.text.opacity(undone ? 0.5 : 0.8))
                        .strikethrough(undone).lineLimit(open ? nil : 1)
                        .multilineTextAlignment(.leading)
                    Chevron(open: open)
                }
                .font(Theme.Font.subhead)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(open ? .isSelected : [])
            if open, let rows {
                let digits = String(rows.reduce(0) { if case .line(_, let n, _) = $1 { max($0, n) } else { $0 } }).count
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(rows.indices, id: \.self) { DiffLine(row: rows[$0], digits: digits) }
                }
                .padding(.vertical, Theme.Space.xs)
                .well()
                .clipShape(.rect(cornerRadius: Theme.Radius.md, style: .continuous))
                if undone {
                    Text("Undone").font(Theme.Font.footnote).foregroundStyle(Theme.tertiary)
                } else {
                    Button { Task { await undo() } } label: {
                        Text("Undo").font(Theme.Font.subhead).foregroundStyle(Theme.secondary)
                    }
                    .buttonStyle(.plain)
                    .disabled(busy)
                }
            }
            if let error { Text(sentence(error)).font(Theme.Font.footnote).foregroundStyle(Theme.destructive) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func toggle() async {
        if open { return withAnimation(Theme.motion) { open = false } }
        error = nil
        do {
            if rows == nil {
                let d: LearnedDiff = try await store.call(session.server, "bot_learned_diff", args)
                rows = unifiedDiff(old: d.before, new: d.after)
            }
            withAnimation(Theme.motion) { open = true }
        } catch {
            self.error = error.localizedDescription
        }
    }

    /// The server logs `learned_undone` in this session, which strikes the row through.
    private func undo() async {
        busy = true
        error = nil
        defer { busy = false }
        do {
            _ = try await store.call(session.server, "bot_undo_learned", args, as: JSON.self)
            Haptic.success()
        } catch {
            self.error = error.localizedDescription
            Haptic.error()
        }
    }

    private var args: [String: JSON] {
        ["sessionId": .string(session.id), "commit": .string(commit), "path": .string(lesson.path)]
    }
}

// MARK: Merge card

/// Under an open PR's merge card in a bot's chat: the bot's Auto merge switch and what it is for,
/// until the reader turns it on once or picks Don't show again. Read at first draw, so the card it
/// was turned on under keeps it and later cards do not. The desktop's `AutoMergeHint`.
struct AutoMergeHint: View {
    @Environment(Store.self) private var store
    let server: UUID
    let bot: Bot
    @State private var hidden = UserDefaults.standard.bool(forKey: Store.autoMergeHintKey)
    /// Turned on here, so this strip stays to show it took.
    @State private var here = false
    @State private var failed = false

    var body: some View {
        let on = bot.autoMerge == true
        if bot.autoMerge != nil && !hidden && (!on || here) {
            VStack(alignment: .leading, spacing: 2) {
                Toggle(isOn: Binding(get: { on }, set: { next in Task { await toggle(next) } })) {
                    Text(failed ? "Couldn't change Auto merge"
                         : on ? "Next time, 👍 finished work and your bot takes it from there"
                         : "Let your bot merge work you've approved")
                        .font(Theme.Font.subhead)
                        .foregroundStyle(failed ? Theme.destructive : Theme.secondary)
                }
                .toggleStyle(SwitchStyle())
                .accessibilityIdentifier("autoMergeHint")
                if !here {
                    Button("Don't show again") {
                        UserDefaults.standard.set(true, forKey: Store.autoMergeHintKey)
                        withAnimation(Theme.motion) { hidden = true }
                    }
                    .font(Theme.Font.footnote)
                    .foregroundStyle(Theme.tertiary)
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, Theme.Space.xs)
        }
    }

    private func toggle(_ next: Bool) async {
        failed = false
        if next { here = true }
        do { try await store.setAutoMerge(server, bot, next) } catch {
            failed = true
            Haptic.error()
        }
    }
}

/// The chat's merge card: the task and its PR's state, with Merge once GitHub
/// says it can land, or Fix conflicts. One line once merged or long past.
struct MergeCardView: View {
    @Environment(Store.self) private var store
    @Environment(\.openTask) private var openTask
    let server: UUID
    let card: MergeCard
    let compact: Bool
    @State private var asked = false

    var body: some View {
        let byBranch = store.marks[ProjectKey(server: server, path: card.prPath)]
        let pr = byBranch?.values.first { $0.number == card.number }
        let read = store.marksRead(server, card.prPath)
        let task = taskKey
        let title = task.flatMap { store.items[$0]?.title }.flatMap { $0.isEmpty ? nil : $0 } ?? card.title
        let verdict = pr.map(verdictOf)
        // Said, never enforced: merging over it is the reader's call.
        let tasks = pr?.state == "MERGED" ? [] : task.map(store.running) ?? []
        let work = runningLabel(tasks)
        Group {
            if compact || pr?.state == "MERGED" || (read && pr == nil) {
                HStack(spacing: 6) {
                    if let pr { PrGlyph(mark: pr, size: 14) }
                    Link(pr?.state == "MERGED" ? "Merged #\(String(card.number))" : "#\(String(card.number))", destination: URL(string: card.url)!)
                        .foregroundStyle(Theme.secondary)
                    Text("·").foregroundStyle(Theme.tertiary)
                    Button { task.map { openTask?($0) } } label: { Chip(face: BotFace(seed: card.taskId, size: 16), title: title) }
                        .buttonStyle(.plain)
                        .disabled(task == nil)
                    if let work {
                        HStack(spacing: 4) {
                            Orb(.background, size: 14)
                            Text(work)
                        }
                        .foregroundStyle(Theme.secondary)
                        .accessibilityElement(children: .combine)
                        .accessibilityIdentifier("mergeCardRunning")
                    }
                    Spacer(minLength: 0)
                    if let pr, let verdict { control(pr, verdict) }
                }
                .font(Theme.Font.subhead)
                .lineLimit(1)
            } else {
                HStack(spacing: Theme.Space.m) {
                    BotFace(seed: card.taskId, size: 28)
                    VStack(alignment: .leading, spacing: 2) {
                        Button { task.map { openTask?($0) } } label: {
                            Text(title).font(Theme.Font.body).foregroundStyle(Theme.text).lineLimit(1)
                        }
                        .buttonStyle(.plain)
                        .disabled(task == nil)
                        HStack(spacing: 5) {
                            if let pr { PrGlyph(mark: pr, size: 14) }
                            Link("#\(String(card.number))", destination: URL(string: card.url)!)
                                .foregroundStyle(Theme.secondary)
                                .font(Theme.Font.footnote.font.monospacedDigit())
                            if pr?.state == "OPEN" && pr?.checksState == "RUNNING" { ChecksSpinner().frame(width: 13, height: 13) }
                            if let words = words(pr, verdict) {
                                // The running work is what gives way when the line runs out.
                                Text(words.text).foregroundStyle(words.tone).layoutPriority(1)
                            }
                            if let work {
                                HStack(spacing: 5) {
                                    Text("·").foregroundStyle(Theme.tertiary)
                                    Orb(.background, size: 14)
                                    Text(work).foregroundStyle(Theme.secondary)
                                }
                                .accessibilityElement(children: .combine)
                                .accessibilityIdentifier("mergeCardRunning")
                            }
                        }
                        .font(Theme.Font.footnote)
                        .lineLimit(1)
                    }
                    Spacer(minLength: 0)
                    if let pr, let verdict { control(pr, verdict) }
                }
                .padding(14)
                .background(Theme.card, in: .rect(cornerRadius: Theme.Radius.group, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: Theme.Radius.group, style: .continuous).strokeBorder(Theme.hairline))
            }
        }
        .task { await store.ensureMarks(server, card.prPath) }
    }

    /// The task where the phone can reach it: the chat's server, or for a task on
    /// another machine that machine as its server shares it. Nil where it is not shared.
    private var taskKey: SessionKey? {
        guard let machine = card.machine else { return SessionKey(server: server, id: card.taskId) }
        return store.servers.first { $0.via?.parent == server && ($0.via?.machine == machine || $0.name == machine) }
            .map { SessionKey(server: $0.id, id: card.taskId) }
    }

    @ViewBuilder private func control(_ pr: PrMark, _ verdict: MergeVerdict) -> some View {
        if pr.state == "OPEN" && !pr.isDraft && verdict == .ready {
            MergeTaskButton(server: server, taskId: card.taskId, cwd: card.prPath, number: card.number, branch: card.branch)
        } else if pr.state == "OPEN" && verdict == .conflict, let task = taskKey {
            Button(asked ? "Asked the task" : "Fix conflicts") {
                asked = true
                Task {
                    let sent = await store.send(task,
                                                "PR #\(card.number) has merge conflicts with its base branch. Fix them and push.")
                    if sent == nil { asked = false }
                }
            }
            .font(Theme.Font.pill)
            .foregroundStyle(Theme.text)
            .padding(.horizontal, 14)
            .frame(height: 34)
            .background(Theme.raised, in: Capsule())
            .disabled(asked)
        }
    }

    private func words(_ pr: PrMark?, _ verdict: MergeVerdict?) -> (text: String, tone: Color)? {
        guard let pr, let verdict else { return ("Reading status…", Theme.tertiary) }
        _ = pr
        switch verdict {
        case .merged: return ("Merged", Theme.tertiary)
        case .closed: return ("Closed without merging", Theme.tertiary)
        case .unknown: return ("Checking mergeability…", Theme.accent)
        case .behind: return ("Behind base", Theme.accent)
        case .blocked: return ("Blocked", Theme.accent)
        case .conflict, .draft, .unstable, .ready: return nil
        }
    }
}

// MARK: Issue card

/// GitHub issues a bot posted with `dray session issue-card`, each on a tile of
/// its own. A tile opens its issue; its play button hands the issue back to the
/// bot, and the tile then reads Started. The desktop's `IssueCard`.
struct IssueCardView: View {
    @Environment(Store.self) private var store
    let session: SessionKey
    let cardId: String
    let card: IssueCard
    let started: Set<Int>
    @State private var opened: IssueCardRow?
    @State private var sending: Int?

    var body: some View {
        // A settled chat has no agent to tell, as a reaction there is refused too.
        let settled = store.items[session].map { $0.archived == true || $0.routineRun != nil } ?? false
        VStack(alignment: .leading, spacing: 2) {
            Text(card.trackerName ?? card.repo).font(Theme.Font.footnote).foregroundStyle(Theme.tertiary).lineLimit(1)
                .padding(.horizontal, 10).padding(.top, 6).padding(.bottom, 4)
            ForEach(card.issues) { row in
                tile(row, canStart: !settled && !row.closed && !started.contains(row.number))
            }
        }
        .padding(4)
        .background(Theme.card, in: .rect(cornerRadius: Theme.Radius.group, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: Theme.Radius.group, style: .continuous).strokeBorder(Theme.hairline))
        .sheet(item: $opened) { row in
            NavigationStack {
                IssueDetailView(issue: issue(row), server: session.server, updated: { _ in }, approve: {
                    opened = nil
                    Task { await start(row) }
                }, startable: !settled && !row.closed && !started.contains(row.number))
                .toolbar { ToolbarItem(placement: .topBarLeading) { CloseButton() } }
            }
        }
    }

    private func tile(_ row: IssueCardRow, canStart: Bool) -> some View {
        HStack(spacing: Theme.Space.xs) {
            Button { opened = row } label: {
                HStack(spacing: Theme.Space.s) {
                    Text(row.name)
                        .font(Theme.Font.subhead.font.monospacedDigit())
                        .foregroundStyle(row.closed ? Theme.closedIssue : Theme.tertiary)
                    Text(row.title)
                        .font(Theme.Font.subhead)
                        .foregroundStyle(row.closed ? Theme.secondary : Theme.text)
                        .lineLimit(2)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    if !row.labels.isEmpty {
                        HStack(spacing: 3) {
                            ForEach(row.labels.prefix(4), id: \.name) { l in
                                Circle().fill(Color(trackerHex: l.color)).frame(width: 7, height: 7)
                            }
                        }
                    }
                }
                .padding(.leading, 10)
                .padding(.vertical, 10)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("\(row.name), \(row.closed ? "closed" : "open"), \(row.title)")
            .accessibilityAddTraits(.isButton)
            // One width for the button, Started and nothing, so the rows line up. A ZStack, since
            // an empty Group takes no frame and the labels then slid to the edge.
            ZStack {
                if started.contains(row.number) {
                    Image(systemName: "checkmark")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(Theme.add)
                        .frame(width: 40, height: 40)
                        .accessibilityLabel("Started")
                } else if sending == row.number {
                    ProgressView().controlSize(.small)
                } else if canStart {
                    Button { Task { await start(row) } } label: {
                        Image(systemName: "play")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(Theme.secondary)
                            .frame(width: 40, height: 40)
                            .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Work on it")
                }
            }
            .frame(width: 44, alignment: .trailing)
            .padding(.trailing, 4)
        }
        .background(Theme.raised.opacity(0.55), in: .rect(cornerRadius: Theme.Radius.group - 4, style: .continuous))
    }

    /// Tells the bot to work on it; the logged hand-off it answers with turns the tile to Started.
    private func start(_ row: IssueCardRow) async {
        sending = row.number
        defer { sending = nil }
        do {
            _ = try await store.call(session.server, "approve_issue",
                                     ["sessionId": .string(session.id), "cardId": .string(cardId), "number": .number(Double(row.number))],
                                     as: JSON.self)
            Haptic.success()
        } catch {
            store.lastError = error.localizedDescription
            Haptic.error()
        }
    }

    /// The row as the issues page's own, whose detail view reads the rest.
    private func issue(_ row: IssueCardRow) -> Issue {
        Issue(tracker: row.identifier == nil ? "github" : card.repo, id: "", identifier: row.identifier ?? "\(card.repo)#\(row.number)", title: row.title, url: row.url,
              state: IssueState(id: "", name: row.closed ? "Closed" : "Open", kind: row.closed ? "completed" : "unstarted",
                                color: row.closed ? "#a371f7" : "#3fb950"),
              priority: "none", assignee: nil, author: nil,
              labels: row.labels.map { IssueLabel(name: $0.name, color: $0.color) }, team: nil, project: nil,
              updatedAt: "", pullRequests: [], issueType: nil)
    }
}

/// What the merge card says beside the orb for work the task's agent left running
/// past its turn: the one job's name, else how many. Nil once none runs. Desktop's `runningLabel`.
func runningLabel(_ tasks: [BackgroundTask]) -> String? {
    guard !tasks.isEmpty else { return nil }
    let name = tasks.count == 1 ? tasks[0].description?.trimmingCharacters(in: .whitespaces) ?? "" : ""
    return name.isEmpty ? String(tasks.count) : name
}

/// A mark's merge verdict, unread fields reading as GitHub still deciding.
func verdictOf(_ pr: PrMark) -> MergeVerdict {
    mergeVerdict(state: pr.state, isDraft: pr.isDraft, mergeable: pr.mergeable ?? "UNKNOWN",
                 mergeStateStatus: pr.mergeStateStatus ?? "UNKNOWN")
}

/// Merge for a bot's task: the method kept with the PR sheet's, a confirm, then the task settled.
struct MergeTaskButton: View {
    @Environment(Store.self) private var store
    let server: UUID
    let taskId: String
    let cwd: String
    let number: Int
    let branch: String
    @AppStorage("pr.mergeMethod") private var method = MergeMethod.squash
    @State private var confirming = false
    @State private var merging = false

    var body: some View {
        Button {
            confirming = true
        } label: {
            Text(merging ? "Merging…" : "Merge")
                .font(Theme.Font.pill)
                .foregroundStyle(.white)
                .padding(.horizontal, 16)
                .frame(height: 34)
                .background(Theme.merge, in: Capsule())
        }
        .buttonStyle(.plain)
        .disabled(merging)
        .confirmationDialog("\(method.label) #\(String(number))?", isPresented: $confirming, titleVisibility: .visible) {
            ForEach(MergeMethod.allCases, id: \.self) { m in
                Button(m.label) {
                    method = m
                    merging = true
                    Task {
                        let ok = await store.mergeTask(server, taskId: taskId, cwd: cwd, number: number, branch: branch, method: m.rawValue)
                        ok ? Haptic.success() : Haptic.error()
                        merging = false
                    }
                }
            }
        } message: {
            Text("The task settles once it lands.")
        }
    }
}

// MARK: Waiting on you

/// A bot's task that waits on the reader: a PR ready to merge, or a task gone
/// quiet. Everything else a stalled task needs goes to its bot (`stalledTasks`).
struct Stall: Identifiable {
    let task: SessionKey
    let item: SessionItem
    let pr: PrMark?
    let ready: Bool
    /// Set on a row the bot's server judged (#1259), whose key it names.
    var judged: StallRow? = nil
    var id: String { judged?.key ?? "\(task.id):\(ready ? "ready:\(pr?.number ?? 0)" : "waiting"):\(item.modified)" }
    /// A ready PR GitHub is working out again: drawn, not mergeable.
    var checking: Bool { judged?.checking ?? false }
    /// Nothing to open: its machine is down, or one this phone holds no link to.
    var offline: Bool { judged.map { $0.offline || $0.machine != nil && !held } ?? false }
    /// Whether the phone holds the task itself, rather than only its server's word.
    var held = true
}

/// How long a task sits before it counts as waiting (`STALL_MS`), for a server too old to judge.
private let stallAfter: TimeInterval = 5 * 60

extension Store {
    /// The card `botId`'s server judged, as rows to draw; `nil` where that server
    /// is too old to judge stalls or is not connected, and the phone judges them.
    /// A task the phone holds is drawn from its own row, and one that moved since
    /// the server's last pass is left out, as the desktop does. A task the server
    /// could not judge, on a machine too old to send it facts, is judged here.
    func judgedStalls(_ server: UUID, botId: String?, tasks: [SessionKey], now: Date) -> [Stall]? {
        guard let botId, serverState[server] == .connected, let cards = stallCards[server] else { return nil }
        let card = cards[botId]
        let known = Set(card?.judged ?? [])
        // Parents are looked for among every task, since a parent the server judged is not in the narrowed list.
        let local = stalls(tasks.filter { !known.contains($0.id) }, now: now, among: tasks)
        // A subtask waits on its task, never on the reader: what a server from before
        // that rule (#2158) still sends of one is left out.
        let ids = Set(tasks.map(\.id)).union(known).union((card?.rows ?? []).map(\.item.sessionId))
        let judged: [Stall] = (card?.rows ?? []).compactMap { r in
            if let parent = r.item.parentSessionId, ids.contains(parent) { return nil }
            // `tasks` already prefers a connected copy over a cached one of the same task.
            let key = tasks.first { $0.id == r.item.sessionId } ?? items.keys.first { $0.id == r.item.sessionId }
            if let key, let own = items[key] {
                if own.modified != r.item.modified || own.busy || isAsking(key) { return nil }
                return Stall(task: key, item: own, pr: r.pr, ready: r.kind == "ready", judged: r)
            }
            return Stall(task: SessionKey(server: server, id: r.item.sessionId), item: r.item, pr: r.pr,
                         ready: r.kind == "ready", judged: r, held: false)
        }
        // The server's rows hold their order; the phone's own go after them.
        return judged + local
    }


    // ponytail: a ready PR's five minutes count from the task's last move, not from
    // when it turned ready as the desktop tracks; a PR that goes green late shows sooner.
    /// `among`: the bot's tasks a subtask's parent is looked for in, `tasks` unless given.
    func stalls(_ tasks: [SessionKey], now: Date = .now, among: [SessionKey]? = nil) -> [Stall] {
        // A task's subtask waits on that task, which holds its report: never on the reader.
        let ids = Set((among ?? tasks).map(\.id))
        return tasks.compactMap { key -> Stall? in
            // `busy` and `self.tasks` as last heard, not `working`: a machine going down is no news that its task waits on the reader.
            guard let item = task(key), !(item.parentSessionId.map(ids.contains) ?? false), !item.busy, !isAsking(key),
                  (self.tasks[key] ?? []).isEmpty || !(serving[key] ?? []).isEmpty, item.aside != true,
                  let touched = parseDate(item.modified), now.timeIntervalSince(touched) >= stallAfter else { return nil }
            let pr = prMark(key, item)
            // A draft's red check is stale by design, so it waits on the reader like any draft.
            let status = pr.map { $0.isDraft && prStatus($0) == "checksFailing" ? "draft" : prStatus($0) }
            if let status, ["unknown", "checksRunning", "merged"].contains(status) { return nil }
            if status == "ready" { return Stall(task: key, item: item, pr: pr, ready: true) }
            // The task's to mend, through its bot: never the reader's card.
            if let status, ["conflict", "checksFailing", "behind", "changesRequested"].contains(status) { return nil }
            return Stall(task: key, item: item, pr: pr, ready: false)
        }
        .sorted { $0.item.modified < $1.item.modified }
    }
}

/// `prStatus`'s key: checks speak before the merge state, since `BLOCKED` is usually them.
func prStatus(_ pr: PrMark) -> String {
    let v = verdictOf(pr)
    if v == .merged { return "merged" }
    if v == .closed { return "closed" }
    if v == .conflict { return "conflict" }
    if pr.checksState == "FAILING" { return "checksFailing" }
    if pr.checksState == "RUNNING" { return "checksRunning" }
    if v == .draft { return "draft" }
    if pr.reviewDecision == "CHANGES_REQUESTED" { return "changesRequested" }
    if pr.reviewDecision == "REVIEW_REQUIRED" { return "needsReview" }
    switch v {
    case .unstable: return "checksFailing"
    case .unknown: return "unknown"
    case .behind: return "behind"
    case .blocked: return "blocked"
    default: return "ready"
    }
}

/// A sheet's title with its count beside it, quieter, as the desktop's tab headers draw it.
struct CountTitle: View {
    let title: String
    let count: Int

    var body: some View {
        HStack(spacing: 6) {
            Text(title).foregroundStyle(Theme.text)
            Text("\(count)").foregroundStyle(Theme.tertiary).monospacedDigit()
        }
        .font(Theme.Font.headline)
        .accessibilityElement(children: .combine)
    }
}

/// Rows drawn before "Show N more", which opens them all in a sheet, so a long card doesn't push the chat off screen.
private let stallRowsShown = 2

/// The card at the foot of a bot's chat: its tasks that wait on the reader. A
/// tap opens in a sheet what the bot said about the task: its reply to the
/// task's last report, which the bot's server finds walking back from the end of
/// its chat (`bot_task_reply`). With none, the tap opens the task. The task's own
/// message is never shown, being written for the bot. X puts the card away until
/// one of them moves and stalls again.
///
/// The chat's open questions (#1937) come first, under the same cap, and a task's chat
/// draws the card for them alone. A tap opens a question in place, with Reply and Dismiss.
struct StalledCard: View {
    @Environment(Store.self) private var store
    @Environment(\.openTask) private var openTask
    @Environment(\.reply) private var reply
    /// The bot's chat, whose server holds its replies.
    let chat: SessionKey
    /// The bot, whose server judges its card where it can.
    let botId: String?
    let tasks: [SessionKey]
    @AppStorage("bot.dismissedStalls") private var dismissedRaw = ""
    /// A row's reply, held only while its sheet is up.
    @State private var picked: Picked?
    /// The row whose reply is being read, and the read, cancelled when the
    /// card goes so a late answer never opens a task over another chat.
    @State private var reading: String?
    @State private var read: Task<Void, Never>?
    /// Every row, in a sheet.
    @State private var all = false
    /// Questions opened in place.
    @State private var expanded: Set<String> = []

    /// A row: an open question, or a waiting task.
    private enum Entry: Identifiable {
        case question(OpenQuestion)
        case task(Stall)
        var id: String {
            switch self {
            case .question(let q): "q:\(q.id)"
            case .task(let s): s.id
            }
        }
    }

    /// The questions first, newest first; only this chat's, since only its own close on its reply.
    private func entries(_ now: Date) -> [Entry] {
        store.cardQuestions([chat]).map(Entry.question) + visible(now).map(Entry.task)
    }

    /// Puts `ref` in the dock, closing the sheet over it.
    private func replying(_ ref: ReplyRef) -> (() -> Void)? {
        reply.map { r in {
            all = false
            Haptic.tap()
            r(ref)
        } }
    }

    @ViewBuilder private func entry(_ e: Entry) -> some View {
        switch e {
        case .question(let q): questionRow(q)
        case .task(let s): row(s)
        }
    }

    private struct Picked: Identifiable {
        let stall: Stall
        let text: String
        var id: String { stall.id }
    }

    /// Reads the bot's reply before deciding: a sheet for it, or the task where
    /// there is none, a read failed, or the server is too old to ask.
    private func pick(_ s: Stall) async {
        reading = s.id
        defer { reading = nil }
        // The desktop's `READ_TIMEOUT_MS`: an asleep machine gives up rather than spin.
        let text = try? await store.call(chat.server, "bot_task_reply",
                                         ["sessionId": .string(chat.id), "taskId": .string(s.task.id)],
                                         as: String?.self, timeout: .seconds(8))
        guard !Task.isCancelled else { return }
        if let text = text ?? nil {
            picked = Picked(stall: s, text: text)
        } else if !s.offline {
            all = false
            openTask?(s.task)
        }
    }

    /// The rows to draw: the bot's server's where it judges them, else the phone's own.
    private func visible(_ now: Date) -> [Stall] {
        let dismissed = Set(dismissedRaw.split(separator: "\n").map(String.init))
        let card = store.judgedStalls(chat.server, botId: botId, tasks: tasks, now: now) ?? store.stalls(tasks, now: now)
        return card.filter { !dismissed.contains($0.id) }
    }

    private func replySheet(_ p: Picked) -> some View {
        BotReplySheet(chat: chat, task: p.stall.task, title: p.stall.item.title, text: p.text) {
            picked = nil
            all = false
            if !p.stall.offline { openTask?(p.stall.task) }
        }
    }

    var body: some View {
        // Stalls ripen with time alone, so the card looks again each minute.
        TimelineView(.periodic(from: .now, by: 60)) { context in
            let rows = entries(context.date)
            if !rows.isEmpty {
                VStack(alignment: .leading, spacing: 2) {
                    HStack {
                        Text("Waiting on you").font(Theme.Font.footnote).foregroundStyle(Theme.secondary)
                        Spacer()
                        Button {
                            // Capped, so years of dismissals never grow the defaults without end.
                            let dismissed = dismissedRaw.split(separator: "\n").map(String.init)
                            let tasks = rows.compactMap { if case .task(let s) = $0 { s.id } else { nil } }
                            dismissedRaw = (dismissed + tasks).suffix(200).joined(separator: "\n")
                            // A question goes for good, on every device.
                            for case .question(let q) in rows { Task { await store.dismissQuestion(chat.server, q) } }
                        } label: {
                            Image(systemName: "xmark").font(Theme.Font.footnoteStrong.font).foregroundStyle(Theme.tertiary)
                                .frame(width: 28, height: 28)
                        }
                        .accessibilityLabel("Dismiss")
                    }
                    .padding(.leading, Theme.Space.s)
                    ForEach(rows.prefix(stallRowsShown)) { entry($0) }
                    if rows.count > stallRowsShown {
                        Button { all = true } label: {
                            Text("Show \(rows.count - stallRowsShown) more")
                                .font(Theme.Font.footnote).foregroundStyle(Theme.secondary)
                                .frame(maxWidth: .infinity, minHeight: 34)
                        }
                        .buttonStyle(RowButtonStyle())
                    }
                }
                .padding(Theme.Space.xs)
                // A row swiped to reply slides inside the card, never over its border.
                .clipShape(RoundedRectangle(cornerRadius: Theme.Radius.lg, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: Theme.Radius.lg, style: .continuous).strokeBorder(Theme.border))
                // The chat's last row: the transcript's row spacing down to the dock, drawn only with the card.
                .padding(.bottom, 28)
            }
        }
        // Tasks are hidden, so the list never reads their repos' marks, and a ready PR
        // would sit here as a plain waiting row with no Merge.
        .task(id: tasks) {
            let repos = Set(tasks.compactMap { key in store.items[key].map { ProjectKey(server: key.server, path: $0.projectPath) } })
            for repo in repos { await store.ensureMarks(repo.server, repo.path) }
        }
        // The card can stay while its chat changes under it, so both end the read.
        .onDisappear { read?.cancel() }
        .onChange(of: chat) { read?.cancel() }
        // While the list is up, a reply opens over it instead, since one presenter shows one sheet.
        .sheet(item: Binding(get: { all ? nil : picked }, set: { picked = $0 }), content: replySheet)
        // A read still out when the list closes must not open a reply or a task after it.
        .sheet(isPresented: $all, onDismiss: {
            read?.cancel()
            picked = nil
        }) {
            NavigationStack {
                TimelineView(.periodic(from: .now, by: 60)) { context in
                    ScrollView {
                        VStack(alignment: .leading, spacing: 2) { ForEach(entries(context.date)) { entry($0) } }
                            .padding(Theme.Space.s)
                    }
                }
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .principal) { CountTitle(title: "Waiting on you", count: entries(.now).count) }
                    ToolbarItem(placement: .primaryAction) { Button("Done") { all = false } }
                }
                .background(Theme.page.ignoresSafeArea())
            }
            .presentationDetents([.medium, .large])
            .presentationBackground(Theme.page)
            .sheet(item: $picked, content: replySheet)
        }
    }

    private func row(_ s: Stall) -> some View {
        let need = s.judged.map(\.need) ?? s.item.need.flatMap { n in parseDate(n.at).flatMap { at in
            parseDate(s.item.modified).map { at >= $0 ? n.text : nil } } ?? nil }
        return Button { if reading == nil { read = Task { await pick(s) } } } label: {
            HStack(alignment: .top, spacing: 10) {
                BotFace(task: s.task.id, size: 32, FaceState.of(busy: s.item.busy, asking: store.isAsking(s.task), unread: s.item.status == "completed"))
                VStack(alignment: .leading, spacing: 3) {
                    HStack(spacing: 6) {
                        Text(s.item.title.isEmpty ? "Untitled" : s.item.title)
                            .font(Theme.Font.subhead).foregroundStyle(Theme.text).lineLimit(1)
                        if let pr = s.pr {
                            HStack(spacing: 4) {
                                PrGlyph(mark: pr, size: 13)
                                Text("#\(String(pr.number))").font(Theme.Font.footnote.font.monospacedDigit())
                                    .foregroundStyle(s.ready ? Theme.add : Theme.secondary)
                            }
                        }
                        Spacer(minLength: 0)
                        if s.ready, let pr = s.pr {
                            if s.checking {
                                Text("Checking…").font(Theme.Font.footnote).foregroundStyle(Theme.tertiary)
                            } else if s.offline, let repo = s.judged?.repo {
                                // Its machine is down or out of the phone's reach: the bot's server merges by repo.
                                MergeTaskButton(server: chat.server, taskId: s.task.id, cwd: slugKey(repo),
                                                number: pr.number, branch: pr.headRefName)
                            } else if !s.offline {
                                MergeTaskButton(server: s.task.server, taskId: s.task.id, cwd: s.item.projectPath,
                                                number: pr.number, branch: pr.headRefName)
                            }
                        }
                        if reading == s.id {
                            ProgressView().controlSize(.mini).tint(Theme.tertiary)
                        } else if s.offline {
                            Image(systemName: "wifi.slash").font(Theme.Font.footnote.font).foregroundStyle(Theme.tertiary)
                                .accessibilityLabel("Offline · last known state")
                        } else if let at = parseDate(s.item.modified) {
                            Text(shortAge(at)).font(Theme.Font.footnote.font.monospacedDigit()).foregroundStyle(Theme.tertiary)
                        }
                    }
                    if let need {
                        Text(need).font(Theme.Font.subhead).foregroundStyle(Theme.text.opacity(0.7))
                            .multilineTextAlignment(.leading)
                    } else if !s.ready {
                        // A need may never come (bot asleep, nothing to add), so no skeleton waits on one.
                        Text("Waiting for your reply").font(Theme.Font.subhead).foregroundStyle(Theme.secondary)
                    }
                }
            }
            .padding(.horizontal, Theme.Space.s)
            .padding(.vertical, 6)
            .contentShape(.rect)
        }
        .buttonStyle(RowButtonStyle())
        .accessibilityIdentifier("taskRow")
        // A task row replies by swipe alone; only a question carries a Reply button.
        .swipeToReply(replying(taskReply(s, need)))
    }

    /// A reply about a task: the bot is told which, and what its row said it needs.
    private func taskReply(_ s: Stall, _ need: String?) -> ReplyRef {
        ReplyRef(eventId: nil, text: s.item.title.isEmpty ? "Untitled" : s.item.title, taskId: s.task.id, need: need)
    }

    /// An open question: the triangle in a face's place and the question clamped to two lines.
    /// A tap opens it in place with the message it was asked in, Reply and Dismiss.
    private func questionRow(_ q: OpenQuestion) -> some View {
        let open = expanded.contains(q.id)
        let context = q.context?.trimmingCharacters(in: .whitespacesAndNewlines)
        let go = replying(ReplyRef(eventId: q.eventId, text: q.text, questionId: q.id))
        return VStack(alignment: .leading, spacing: Theme.Space.s) {
            Button {
                withAnimation(Theme.motion) {
                    if open { expanded.remove(q.id) } else { expanded.insert(q.id) }
                }
            } label: {
                HStack(alignment: .top, spacing: 10) {
                    QuestionGlyph(size: 32)
                    Text(q.text)
                        .font(Theme.Font.subhead).foregroundStyle(Theme.text)
                        .lineLimit(open ? nil : 2)
                        .multilineTextAlignment(.leading)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    if let at = parseDate(q.askedAt) {
                        Text(shortAge(at)).font(Theme.Font.footnote.font.monospacedDigit()).foregroundStyle(Theme.tertiary)
                    }
                }
                .contentShape(.rect)
            }
            .buttonStyle(RowButtonStyle())
            if open {
                VStack(alignment: .leading, spacing: Theme.Space.m) {
                    if let context, !context.isEmpty, context != q.text.trimmingCharacters(in: .whitespacesAndNewlines) {
                        Text(inlineMarkdown(context))
                            .font(Theme.Font.subhead).foregroundStyle(Theme.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    HStack(spacing: Theme.Space.s) {
                        if let go { Button("Reply", action: go).buttonStyle(CardPillStyle()).accessibilityIdentifier("questionReply") }
                        Button("Dismiss") {
                            Haptic.tap()
                            Task { await store.dismissQuestion(chat.server, q) }
                        }
                        .buttonStyle(CardPillStyle())
                        .accessibilityIdentifier("questionDismiss")
                    }
                }
                .padding(.leading, 42)
                .transition(.opacity)
            }
        }
        .padding(.horizontal, Theme.Space.s)
        .padding(.vertical, 6)
        .swipeToReply(go)
    }
}

/// A small action in a card's row: Reply and Dismiss under an opened question.
private struct CardPillStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(Theme.Font.pill)
            .foregroundStyle(Theme.text)
            .padding(.horizontal, 14)
            .frame(height: 32)
            .background(Theme.raised, in: Capsule())
            .pressed(configuration.isPressed)
    }
}

/// What the bot said about a Waiting on you task, the desktop's `BotReply` in a
/// sheet. Drawn against the bot chat's server, so a picture loads from its machine.
struct BotReplySheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    let chat: SessionKey
    let task: SessionKey
    let title: String
    let text: String
    let open: () -> Void

    private var item: SessionItem? { store.items[task] }
    private var pr: PrMark? { item.flatMap { store.prMark(task, $0) } }

    private func merge(_ item: SessionItem, _ pr: PrMark) -> some View {
        // Fixed, or the bar proposes less than "Merge" needs and cuts it to "Me…".
        MergeTaskButton(server: task.server, taskId: task.id, cwd: item.projectPath, number: pr.number, branch: pr.headRefName)
            .fixedSize()
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: Theme.Space.m) {
                    // Over the message, not in the bar: there, Done and Merge left a long title a word or two.
                    Text(title.isEmpty ? "Untitled" : title)
                        .font(Theme.Font.headline).foregroundStyle(Theme.text)
                    ReplyBubble(text: text)
                    Button(action: open) {
                        HStack(spacing: 4) {
                            Text("Open task")
                            Image(systemName: "arrow.up.right").font(Theme.Font.footnoteStrong.font)
                        }
                        .font(Theme.Font.pill)
                        .foregroundStyle(Theme.secondary)
                        .padding(.horizontal, 14)
                        .frame(height: 34)
                        .background(Theme.raised, in: Capsule())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Open task")
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(Theme.Space.l)
            }
            .environment(\.imageServer, store.connection(chat.server))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
                // The primary action, held to the row's gate: a PR GitHub calls ready.
                if let item, let pr, prStatus(pr) == "ready" {
                    if #available(iOS 26.0, *) {
                        ToolbarItem(placement: .primaryAction) { merge(item, pr) }
                            // Its own green capsule, not one inside the bar's glass.
                            .sharedBackgroundVisibility(.hidden)
                    } else {
                        ToolbarItem(placement: .primaryAction) { merge(item, pr) }
                    }
                }
            }
            .background(Theme.page.ignoresSafeArea())
        }
        .presentationDetents([.medium, .large])
        .presentationBackground(Theme.page)
        // A merge settles the task: nothing left to read or open.
        .onChange(of: item == nil || pr.map(prStatus) == "merged") { _, gone in if gone { dismiss() } }
    }
}

// MARK: Tasks

/// A group in a bot's Tasks sheet, in the order drawn: what the reader acts on first.
private enum TaskState: Int, CaseIterable {
    case pinned = -1, asking, ready, soon, idle, busy, aside

    /// The desktop's `GROUP_LABEL`. Set aside takes none, its faded rows already say it.
    var label: String? {
        switch self {
        case .pinned: "Pinned"
        case .asking: "Needs you"
        case .ready: "Ready to merge"
        case .soon: "Almost ready"
        case .idle: "Idle"
        case .busy: "Working"
        case .aside: nil
        }
    }
}

/// A group's heading, the desktop's `GroupLabel` in the Pinned heading's style: its count beside it only at two or more.
private struct TaskGroupLabel: View {
    let label: String
    let count: Int

    var body: some View {
        HStack(spacing: 6) {
            Text(label)
            if count > 1 { Text("\(count)").monospacedDigit().foregroundStyle(Theme.tertiary) }
        }
        .font(Theme.Font.footnote).foregroundStyle(Theme.secondary)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Theme.Space.m).padding(.bottom, Theme.Space.xs)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

/// A bot's tasks, which the list leaves out, grouped and labelled as the desktop Tasks tab
/// does (#1889): pinned, then waiting on the reader, a PR ready to merge, one about to
/// be, idle, working, set-aside ones last and faded. A tap opens one over the bot's chat.
struct BotTasksSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    /// The bot's server: a task on any other is marked with the server glyph, as on desktop.
    let server: UUID
    let tasks: [SessionKey]
    /// The bot's chat, newest session first, whose subagents and shells list under the tasks.
    var runs: [SessionKey] = []
    /// The bot, whose Library lists over its attachments and its routines under them.
    var bot: Bot?
    let open: (SessionKey) -> Void

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 0) {
                    if tasks.isEmpty {
                        Text("Nothing handed off yet. Work this bot starts shows up here.")
                            .font(Theme.Font.subhead).foregroundStyle(Theme.secondary)
                            .multilineTextAlignment(.center).frame(maxWidth: 280)
                            .padding(.vertical, Theme.Space.xxl)
                    }
                    // The desktop Tasks tab's break between groups, each under its label.
                    ForEach(Array(taskGroups.enumerated()), id: \.offset) { i, group in
                        if i > 0 { Color.clear.frame(height: 16) }
                        if let label = group.state.label { TaskGroupLabel(label: label, count: group.rows.count) }
                        draw(group.rows)
                    }
                    // The desktop More tab's order: runs, Library, attachments, routines.
                    if !runs.isEmpty { RunsSections(keys: runs) }
                    if let bot { BotLibrary(server: server, botId: bot.id) }
                    if !runs.isEmpty { BotAttachments(chat: runs) }
                    if let bot { BotRoutines(server: server, botId: bot.id) }
                }
                .padding(.horizontal, Theme.Space.s)
                .padding(.top, Theme.Space.l)
                .padding(.bottom, Theme.Space.l)
            }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                // Set-aside tasks are listed but not counted, as the desktop's Tasks tab counts.
                ToolbarItem(placement: .principal) {
                    CountTitle(title: "Tasks", count: tasks.filter { store.task($0)?.aside != true }.count)
                }
                ToolbarItem(placement: .primaryAction) { Button("Done") { dismiss() } }
            }
            .background(Theme.card.ignoresSafeArea())
        }
        // Attachments read from the bot's machine.
        .environment(\.imageServer, store.connection(server))
        .presentationDetents([.medium, .large])
        .presentationBackground(Theme.card)
        // Tasks are hidden, so the list never reads their repos' marks, and the order rests on them.
        .task {
            let repos = Set(tasks.compactMap { key in store.items[key].map { ProjectKey(server: key.server, path: $0.projectPath) } })
            for repo in repos { await store.ensureMarks(repo.server, repo.path) }
        }
    }

    /// A task and, under it, its subtasks at any depth, each with `elbows`' flags: whether the
    /// line at each level above it runs on below. The desktop's `nestRows` and `LineageRails`.
    private func nest(_ key: SessionKey, _ lines: [Bool] = [], seen: inout Set<String>) -> [(key: SessionKey, lines: [Bool], opens: Bool)] {
        guard seen.insert(key.id).inserted else { return [] }
        let kids = tasks.filter { k in store.task(k).flatMap(up)?.key == key && !seen.contains(k.id) }
        return [(key, lines, !kids.isEmpty)] + kids.enumerated().flatMap { i, kid in
            nest(kid, lines + [i < kids.count - 1], seen: &seen)
        }
    }

    private func draw(_ rows: [SessionKey]) -> some View {
        // A cycle in the index costs a short list rather than a hung render.
        var seen = Set<String>()
        let lines = rows.flatMap { nest($0, seen: &seen) }
        return ForEach(lines, id: \.key) { line in
            if let item = store.task(line.key) { row(line.key, item, lines: line.lines, opens: line.opens) }
        }
    }

    /// The listed task that started this one, which it sits under; none for a task the chat started.
    private func up(_ item: SessionItem) -> (key: SessionKey, title: String)? {
        guard let id = item.adoptedBy ?? item.parentSessionId, id != item.sessionId,
              let key = tasks.first(where: { $0.id == id }), let parent = store.task(key) else { return nil }
        return (key, parent.title)
    }

    /// The PR a task answers for: none for a subtask on its parent's branch, whose PR is the
    /// parent's row's, so no second mark (`ownPr`). One on a branch of its own keeps its PR.
    private func ownPr(_ key: SessionKey, _ item: SessionItem) -> PrMark? {
        guard let pr = store.prMark(key, item) else { return nil }
        guard let up = up(item), let parent = store.task(up.key), let theirs = store.prMark(up.key, parent) else { return pr }
        return theirs.number == pr.number && theirs.url == pr.url ? nil : pr
    }

    /// The state a task files under, the desktop's `rowState`: asking, ready to merge,
    /// about to be, idle, working. The PR wins over working, since merging is what the reader came for.
    private func state(_ key: SessionKey, _ item: SessionItem) -> TaskState {
        if store.isAsking(key) { return .asking }
        if let pr = store.prMark(key, item), pr.state == "OPEN", !pr.isDraft {
            if verdictOf(pr) == .ready { return .ready }
            if ["checksRunning", "needsReview", "unknown"].contains(prStatus(pr)) { return .soon }
        }
        if store.working(key) || store.inBackground(key) { return .busy }
        return .idle
    }

    /// The desktop's `taskRuns`: pinned under their own heading, then one group per state
    /// that has rows, set aside last. A short list and lone rows still split, as the
    /// desktop's tab does since #1889: the label is the heading a lone row used to read as.
    private var taskGroups: [(state: TaskState, rows: [SessionKey])] {
        // A subtask follows its parent wherever the parent files; one whose parent is not listed files as a task.
        let ranked = tasks.enumerated().compactMap { i, key in
            store.task(key).flatMap { up($0) == nil ? (key: key, item: $0, state: state(key, $0), at: i) : nil }
        }
            .sorted { ($0.state.rawValue, $0.at) < ($1.state.rawValue, $1.at) }
        // Setting aside unpins, so the two never meet.
        let pinned = ranked.filter { $0.item.pinned == true && $0.item.aside != true }.map(\.key)
        let aside = ranked.filter { $0.item.aside == true }.map(\.key)
        let rest = ranked.filter { $0.item.aside != true && $0.item.pinned != true }
        let groups: [(state: TaskState, rows: [SessionKey])] = [(.pinned, pinned)]
            + TaskState.allCases.filter { $0.rawValue >= 0 && $0 != .aside }.map { s in (s, rest.filter { $0.state == s }.map(\.key)) }
            + [(.aside, aside)]
        return groups.filter { !$0.rows.isEmpty }
    }

    private func row(_ key: SessionKey, _ item: SessionItem, lines: [Bool], opens: Bool) -> some View {
        // A subtask waits on its task, so it says only whether it works: the orb, or nothing and
        // no room kept for it. No face, no asking colour, and a row a step shorter than a task's.
        let sub = !lines.isEmpty
        let asking = store.isAsking(key) && !sub
        let pr = ownPr(key, item)
        let working = store.working(key)
        let faced = !sub || working && !store.isAsking(key)
        let height: CGFloat = sub ? 40 : 48
        return Button {
            dismiss()
            open(key)
        } label: {
            HStack(spacing: 0) {
                ForEach(Array(lines.enumerated()), id: \.offset) { level, runsOn in
                    Elbow(own: level == lines.count - 1, runsOn: runsOn, height: height)
                }
                HStack(spacing: 10) {
                    if faced {
                        Group {
                            if working && !asking { Orb(.working) }
                            else if store.inBackground(key) && !asking { Orb(.background) }
                            else { BotFace(task: key.id, size: 22, FaceState.of(asking: asking, unread: item.status == "completed")) }
                        }
                        .frame(width: 22, height: 22)
                    }
                    Text(item.title.isEmpty ? "Untitled" : item.title)
                        .font(Theme.Font.body)
                        .foregroundStyle(asking ? Theme.accent : Theme.text)
                        .lineLimit(1)
                    Spacer(minLength: 0)
                    // Asked of the bot's server, not `key`: a machine paired directly and shared too
                    // can hand `botTasks` the shared copy of a task that runs right here.
                    if store.items[SessionKey(server: server, id: key.id)] == nil {
                        ServerIcon().frame(width: 12, height: 12).foregroundStyle(Theme.secondary)
                            .accessibilityLabel("Runs on \(store.name(of: key.server))")
                    }
                    if let pr {
                        HStack(spacing: 4) {
                            if pr.state == "OPEN" && pr.checksState == "RUNNING" { ChecksSpinner().frame(width: 14, height: 14) }
                            else { PrGlyph(mark: pr, size: 14) }
                            Text("#\(String(pr.number))").font(Theme.Font.footnote.font.monospacedDigit()).foregroundStyle(Theme.secondary)
                        }
                    }
                }
            }
            // A subtask's elbow sits on its parent's rail, dropped from the centre of the face 11pt in.
            .padding(.leading, sub ? Theme.Space.m + 5 : Theme.Space.m)
            .padding(.trailing, Theme.Space.m)
            .frame(height: height)
            // The rail this row opens for its subtasks, from under its face, or its title's start.
            .background(alignment: .topLeading) {
                if opens {
                    Rectangle().fill(Theme.connector)
                        .frame(width: 1.2, height: height / 2 - 14)
                        .offset(x: Theme.Space.m + 11 + 24 * CGFloat(lines.count) - 0.6, y: height / 2 + 14)
                }
            }
            .contentShape(.rect)
        }
        .buttonStyle(RowButtonStyle())
        .accessibilityIdentifier("botTask")
        // The list's set-aside fade: these rows start at full text, where the desktop's start muted.
        .opacity(item.aside == true ? 0.3 : 1)
    }
}
