import SwiftUI
import ThinkingOrbs

/// Where `/` and `@` look things up: the session's server, its folder and its agent.
struct AssistScope: Hashable {
    let server: UUID
    let cwd: String
    let harness: String
    /// False in a bot's chat, whose folder holds its notes: the desktop's `@` lists bots there.
    let files: Bool
}

/// The composer's `/` command and `@` file pickers, the desktop's `SlashCommandMenu` and
/// `FileMentionMenu`: rows over the keyboard while the text ends in a command or a mention.
/// ponytail: the text's end stands for the caret, which iOS 17's fields don't report; a
/// mention typed mid-sentence opens nothing. Read the selection once iOS 18 is the floor.
struct Assist: View {
    @Environment(Store.self) private var store
    let scope: AssistScope
    @Binding var text: String
    /// Whether the rows are up, for a holder short of room.
    var open: Binding<Bool> = .constant(false)
    @State private var commands: [SlashCommand]?
    @State private var files: [FileMatch] = []

    /// Kept across sheets: Claude Code's list is a ~1.5s probe, and a sheet opens per reply.
    @MainActor private static var cache: [AssistScope: [SlashCommand]] = [:]

    var body: some View {
        let slash = slashQuery(text)
        let mention = slash == nil && scope.files ? mentionSpan(text)?.query : nil
        let shownCommands = slash.map { filterCommands(commands ?? [], $0) } ?? []
        let shownFiles = mention == nil ? [] : files
        // A stack rather than a Group, so it stands there empty and its reads still run.
        VStack(spacing: 0) {
            if !shownCommands.isEmpty || !shownFiles.isEmpty {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(shownCommands, id: \.name) { c in
                            row {
                                HStack(spacing: 6) {
                                    Text("/" + c.name).font(Theme.Font.subhead).foregroundStyle(Theme.text)
                                    if let hint = c.argumentHint, !hint.isEmpty {
                                        Text(hint).font(Theme.Font.footnote).foregroundStyle(Theme.tertiary)
                                    }
                                }
                                if !c.description.isEmpty {
                                    Text(c.description).font(Theme.Font.footnote).foregroundStyle(Theme.secondary)
                                }
                            } pick: { text = "/" + c.name + " " }
                        }
                        ForEach(shownFiles, id: \.path) { f in
                            row {
                                HStack(spacing: Theme.Space.s) {
                                    FileIcon(path: f.path)
                                    Text(f.name).font(Theme.Font.subhead).foregroundStyle(Theme.text).layoutPriority(1)
                                    Text(f.dir).font(Theme.Font.footnote).foregroundStyle(Theme.tertiary).truncationMode(.head)
                                }
                            } pick: { text = applyMention(text, f.path) }
                        }
                    }
                }
                .scrollBounceBehavior(.basedOnSize)
                .frame(maxHeight: 176)
                .fixedSize(horizontal: false, vertical: true)
                .background(Theme.raised, in: .rect(cornerRadius: Theme.Radius.lg, style: .continuous))
                .transition(.opacity)
            }
        }
        .animation(Theme.motion, value: slash != nil || mention != nil)
        .onChange(of: !shownCommands.isEmpty || !shownFiles.isEmpty) { _, up in open.wrappedValue = up }
        .task(id: scope) {
            guard scope.files else { return }
            _ = try? await store.call(scope.server, "warm_file_index", ["cwd": .string(scope.cwd)], as: JSON.self)
        }
        .task(id: scope) {
            if let hit = Self.cache[scope] { return commands = hit }
            commands = nil
            // A failed read is not an agent with no commands: the picker stays shut, as the desktop's does.
            guard let read: [SlashCommand] = try? await store.call(scope.server, "list_slash_commands",
                ["cwd": .string(scope.cwd), "harness": .string(scope.harness)]) else { return }
            Self.cache[scope] = read
            if !Task.isCancelled { commands = read }
        }
        .task(id: mention) {
            guard let mention else { return files = [] }
            // A first read skips the wait, so a fresh `@` never opens blank; the rest skip a burst of typing.
            if !files.isEmpty { try? await Task.sleep(for: .milliseconds(60)) }
            guard !Task.isCancelled, let read: [FileMatch] = try? await store.call(scope.server, "search_files",
                ["cwd": .string(scope.cwd), "query": .string(mention), "limit": .number(25)]) else { return }
            if !Task.isCancelled { files = read }
        }
    }

    private func row<Label: View>(@ViewBuilder _ label: () -> Label, pick: @escaping () -> Void) -> some View {
        Button {
            Haptic.select()
            pick()
        } label: {
            VStack(alignment: .leading, spacing: 2) { label() }
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Theme.Space.m)
                .padding(.vertical, 10)
        }
        .buttonStyle(RowButtonStyle())
    }
}

/// The command being typed: only a leading slash, the CLI's own rule, and only while it is one word.
func slashQuery(_ text: String) -> String? {
    guard text.hasPrefix("/"), !text.contains(where: \.isWhitespace) else { return nil }
    return String(text.dropFirst())
}

/// The `@` mention the text ends in, and where it starts: `mentionSpan` in the desktop's
/// `mention.ts`. A word, so the `@` in an email address opens nothing, or a quoted path, closed
/// or still being typed. A curly quote opens one too, since that is what the keyboard types.
func mentionSpan(_ text: String) -> (start: String.Index, query: String)? {
    let line = text[(text.lastIndex(where: \.isNewline).map(text.index(after:)) ?? text.startIndex)...]
    if let m = line.firstMatch(of: /(?:^|\s)(@["“]((?:\\"|[^"“”])*)["”]?)$/) {
        return (m.1.startIndex, m.2.replacingOccurrences(of: "\\\"", with: "\""))
    }
    let start = line.lastIndex(where: \.isWhitespace).map(line.index(after:)) ?? line.startIndex
    guard line[start...].hasPrefix("@") else { return nil }
    return (start, String(line[start...].dropFirst()))
}

/// `path` as a mention, quoted where a bare one would stop short of its end: `mentionOf` in the
/// desktop's `mention.ts`.
func mentionOf(_ path: String) -> String {
    let whole = path.last.map { $0 == "_" || $0 == "/" || $0.isASCII && ($0.isLetter || $0.isNumber) } ?? false
    if whole, !path.hasPrefix("\""), !path.contains(where: \.isWhitespace) { return "@" + path }
    return "@\"" + path.replacingOccurrences(of: "\"", with: "\\\"") + "\""
}

/// The mention the text ends in, swapped for `path`, with the space a next word needs.
func applyMention(_ text: String, _ path: String) -> String {
    text[..<(mentionSpan(text)?.start ?? text.endIndex)] + mentionOf(path) + " "
}

/// Commands matching `query`, best first: `slash.ts`' ranking, so a typed prefix beats a word in a description.
func filterCommands(_ commands: [SlashCommand], _ query: String) -> [SlashCommand] {
    let q = query.lowercased()
    func score(_ c: SlashCommand) -> Int? {
        let name = c.name.lowercased()
        if q.isEmpty || name.hasPrefix(q) { return 0 }
        if (c.aliases ?? []).contains(where: { $0.lowercased().hasPrefix(q) }) { return 1 }
        if let colon = name.firstIndex(of: ":"), name[name.index(after: colon)...].hasPrefix(q) { return 2 }
        if name.contains(q) { return 3 }
        if c.description.lowercased().contains(q) { return 4 }
        return nil
    }
    // Swift's sort isn't stable, so the CLI's own order rides along as the tiebreak.
    return commands.enumerated().compactMap { i, c in score(c).map { (i, $0, c) } }
        .sorted { ($0.1, $0.0) < ($1.1, $1.0) }
        .map(\.2)
}

/// The `continue` the server sends once the usage limit resets, and its switch: the desktop's
/// `AutoContinueNotice`. Cancel turns it off; the row stays as the way back on until the time passes.
struct AutoContinueNotice: View {
    let at: String
    let off: Bool
    let toggle: (Bool) -> Void

    var body: some View {
        if off {
            Button { toggle(true) } label: {
                Label("Continue when limit resets", systemImage: "play.fill")
                    .font(Theme.Font.footnoteMedium).foregroundStyle(Theme.text)
            }
        } else {
            HStack(spacing: Theme.Space.s) {
                Orb(.waiting, size: 16)
                Text("Continues automatically at \(resetTime(at))")
                    .font(Theme.Font.footnoteMedium).foregroundStyle(Theme.text).lineLimit(1)
                Button("Cancel") { toggle(false) }
                    .font(Theme.Font.footnoteStrong).foregroundStyle(Theme.secondary)
                    .padding(.leading, Theme.Space.xs)
            }
        }
    }
}

/// `format.ts`' `resetTime`: the time, with "tomorrow" or a date when it is not today.
func resetTime(_ iso: String, now: Date = .now) -> String {
    guard let at = parseDate(iso) else { return "" }
    let time = at.formatted(date: .omitted, time: .shortened)
    let cal = Calendar.current
    let days = cal.dateComponents([.day], from: cal.startOfDay(for: now), to: cal.startOfDay(for: at)).day ?? 0
    if days <= 0 { return time }
    if days == 1 { return "\(time) tomorrow" }
    return "\(time) on \(at.formatted(.dateTime.month(.abbreviated).day()))"
}
