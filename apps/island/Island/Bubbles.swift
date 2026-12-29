import SwiftUI

/// A finished reply on screen in place of the Done pill: each bot's messages
/// one under another beside its face, a task's under its title, a few at a
/// time, the rest waiting for room.
@MainActor @Observable final class Bubbles {
    struct Message: Identifiable, Equatable {
        let id = UUID()
        let key: SessionKey
        /// Nil for a task no bot runs, which shows its title instead.
        let bot: Bot?
        let title: String
        let text: String
        /// Parsed once here, not on every frame a speaking face redraws the bubbles.
        let media: ReplyMedia
        /// One group a bot, or a task: a bot's own tasks sit under its face.
        var group: String { "\(key.server)/\(bot?.id ?? key.id)" }

        /// Long enough to read at 200 words a minute, and a few seconds to notice it first.
        var lasts: Duration {
            let words = text.split(whereSeparator: \.isWhitespace).count
            return .seconds(min(max(Double(words) * 0.3 + 4, 6), 60))
        }
    }

    static let perBot = 3
    static let onScreen = 4

    /// One queue a bot, in the order each first spoke.
    private(set) var queues: [[Message]] = []
    /// What fits, by bot: each queue's oldest, three a bot and four in all, earlier bots first.
    var shown: [[Message]] {
        var room = Self.onScreen
        return queues.compactMap { q in
            let take = Array(q.prefix(min(Self.perBot, room)))
            room -= take.count
            return take.isEmpty ? nil : take
        }
    }
    /// Swipe travel per bubble.
    var offsets: [UUID: CGFloat] = [:]
    /// Each shown bubble's frame in its window, top-left origin: a trackpad swipe goes to the one under the fingers.
    @ObservationIgnored var frames: [UUID: CGRect] = [:]
    @ObservationIgnored var changed: () -> Void = {}
    /// The newest reply of each session's running turn.
    @ObservationIgnored private var replies: [SessionKey: String] = [:]
    @ObservationIgnored private var kicked: [SessionKey: Bool] = [:]
    @ObservationIgnored private var swiping: UUID?
    @ObservationIgnored private var pressing: (id: UUID, x: CGFloat)?
    /// A bubble clicked: Dray opens on its chat.
    @ObservationIgnored var opened: ((Message) -> Void)?
    @ObservationIgnored private var lastDelta: CGFloat = 0

    /// The reply a main-thread turn ended on, once it ends; nil for anything else.
    func finished(_ key: SessionKey, _ e: AgentEvent) -> String? {
        guard e.subagent == nil else { return nil }
        switch e.payload {
        case .userMessage(_, _, _, _, _, let kickoff, _, _, _, _):
            // Dray's own prompt (a greeting, a review) is not the reader waiting on an answer.
            kicked[key] = kickoff
            replies[key] = nil
        case .assistantText(let text) where !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty:
            replies[key] = text
        case .turnCompleted(let failed, let finalText):
            defer { replies[key] = nil }
            guard !failed, kicked[key] != true, let text = replies[key] ?? finalText, !text.isEmpty else { return nil }
            return text
        default:
            break
        }
        return nil
    }

    func add(_ key: SessionKey, _ bot: Bot?, title: String, _ text: String) {
        let m = Message(key: key, bot: bot, title: title, text: text, media: ReplyMedia(text))
        if let i = queues.firstIndex(where: { $0.first?.group == m.group }) {
            // A server and its twin both report one turn.
            guard queues[i].last?.text != text else { return }
            queues[i].append(m)
        } else {
            queues.append([m])
        }
        changed()
    }

    func clear(_ id: UUID) {
        offsets[id] = nil
        frames[id] = nil
        guard let i = queues.firstIndex(where: { $0.contains { $0.id == id } }) else { return }
        queues[i].removeAll { $0.id == id }
        if queues[i].isEmpty { queues.remove(at: i) }
        changed()
    }

    func clearAll() {
        queues = []
        offsets = [:]
        frames = [:]
        changed()
    }

    static let throwAt: CGFloat = 80

    /// A trackpad's two-finger swipe over the window: the bubble under it follows the fingers, and goes once thrown far enough.
    func scroll(_ e: NSEvent, at point: CGPoint) {
        if e.phase == .began { swiping = hit(point) }
        guard let id = swiping else { return }
        switch e.phase {
        case .changed:
            lastDelta = e.isDirectionInvertedFromDevice ? e.scrollingDeltaX : -e.scrollingDeltaX
            offsets[id, default: 0] += lastDelta
        case .ended, .cancelled:
            swiping = nil
            // The last step's speed carried on, as a drag's predicted end does.
            release(id, flick: lastDelta * 8)
        default:
            break
        }
    }

    /// The mouse on a bubble: dragged, it follows and is thrown as a swipe is; let go
    /// where it was pressed, it opens. True where a press landed on one.
    @discardableResult
    func mouse(_ e: NSEvent, at point: CGPoint) -> Bool {
        switch e.type {
        case .leftMouseDown:
            pressing = hit(point).map { ($0, point.x) }
            lastDelta = 0
        case .leftMouseDragged:
            guard let p = pressing else { return false }
            lastDelta = e.deltaX
            offsets[p.id] = point.x - p.x
        case .leftMouseUp:
            guard let p = pressing else { return false }
            pressing = nil
            if abs(offsets[p.id] ?? 0) < 4 {
                offsets[p.id] = nil
                if let m = queues.joined().first(where: { $0.id == p.id }) {
                    opened?(m)
                    withAnimation(.easeOut(duration: 0.25)) { clear(p.id) }
                }
            } else {
                release(p.id, flick: lastDelta * 8)
            }
        default:
            break
        }
        return pressing != nil
    }

    /// The bubble under a point. A bubble on its way out reports its frame after it was
    /// cleared, so only the ones still queued count.
    func covers(_ point: CGPoint) -> Bool { hit(point) != nil }

    private func hit(_ point: CGPoint) -> UUID? {
        let live = Set(queues.joined().map(\.id))
        return frames.first { live.contains($0.key) && $0.value.contains(point) }?.key
    }

    /// A swiped bubble also stops its reply's voice.
    @ObservationIgnored var thrown: ((Message) -> Void)?

    /// Let go: a flick or a long enough drag slides it off as it was heading, fading
    /// on the way, at the speed it was thrown; anything less settles back.
    func release(_ id: UUID, flick: CGFloat = 0) {
        let dx = offsets[id] ?? 0
        let end = dx + flick
        guard abs(end) > Self.throwAt else {
            withAnimation(.spring(duration: 0.3, bounce: 0.3)) { offsets[id] = 0 }
            return
        }
        if let m = queues.joined().first(where: { $0.id == id }) { thrown?(m) }
        let off: CGFloat = end < 0 ? -Self.offscreen : Self.offscreen
        withAnimation(.smooth(duration: 0.32)) { offsets[id] = off } completion: {
            withAnimation(.spring(duration: 0.35)) { self.clear(id) }
        }
    }

    static let offscreen: CGFloat = 520
}

struct BubblesView: View {
    @Bindable var composer: Composer
    var bubbles: Bubbles { composer.bubbles }
    static let face: CGFloat = 56
    static let gutter: CGFloat = 8

    /// This bot's reply is being read aloud now.
    private func speaking(_ m: Bubbles.Message) -> Bool {
        m.bot != nil && composer.voice.state == .speaking && !composer.voice.paused && composer.voice.bot?.id == m.bot?.id && composer.voice.key?.server == m.key.server
    }

    var body: some View {
        let groups = bubbles.shown
        VStack(alignment: .leading, spacing: 14) {
            ForEach(groups, id: \.first!.group) { group in
                let talking = speaking(group[0])
                HStack(alignment: .firstBubble, spacing: Self.gutter) {
                    // The face the island draws while it talks, so a reply read aloud moves it here.
                    // A task no bot runs keeps the face's room empty, so its bubbles line up with the bots'.
                    if let bot = group[0].bot {
                        ListeningFace(bot: bot, size: Self.face,
                                      level: talking ? composer.voice.level : 0, state: talking ? .recording : .idle)
                            .alignmentGuide(.firstBubble) { $0[VerticalAlignment.center] }
                    } else {
                        Color.clear.frame(width: Self.face, height: 1)
                    }
                    VStack(alignment: .leading, spacing: 4) {
                        if group[0].bot == nil {
                            Text(group[0].title)
                                .font(.system(size: 12, weight: .semibold))
                                .foregroundStyle(.white.opacity(0.75))
                                .shadow(color: .black.opacity(0.5), radius: 3)
                                .lineLimit(1)
                                .padding(.leading, 4)
                        }
                        ForEach(group) { m in
                            Bubble(reply: m.media)
                                // Read off the machine that wrote the reply, as Dray's chat reads them.
                                .environment(\.imageServer, composer.store.connection(m.key.server))
                                .modifier(FirstBubbleGuide(on: m.id == group[0].id))
                                .offset(x: bubbles.offsets[m.id] ?? 0)
                                .opacity(1 - min(abs(bubbles.offsets[m.id] ?? 0) / Bubbles.offscreen, 1))
                                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { bubbles.frames[m.id] = $0 }
                                // Its clock starts once it is on screen, not while it waited for room.
                                .task(id: m.id) {
                                    try? await Task.sleep(for: m.lasts)
                                    // Never gone while it is still being read out.
                                    while speaking(m), !Task.isCancelled { try? await Task.sleep(for: .milliseconds(500)) }
                                    withAnimation(.easeOut(duration: 0.4)) { bubbles.clear(m.id) }
                                }
                                .transition(.asymmetric(insertion: .move(edge: .top).combined(with: .opacity), removal: .opacity))
                        }
                    }
                    // A message hugs its words, up to this.
                    .frame(width: composer.bubbleWidth, alignment: .leading)
                }
                .transition(.opacity)
            }
        }
        .padding(.top, composer.bubbleTop)
        .padding(.leading, composer.bubbleLeft)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .animation(.spring(duration: 0.4, bounce: 0.15), value: groups.map { $0.map(\.id) })
        // Swiped off, a bubble melts into the screen's edge on either side rather than meeting it.
        .mask {
            HStack(spacing: 0) {
                LinearGradient(colors: [.clear, .black], startPoint: .leading, endPoint: .trailing).frame(width: composer.bubbleLeft)
                Color.black.frame(width: Self.face + Self.gutter + composer.bubbleWidth)
                LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing)
            }
        }
        .environment(\.colorScheme, .dark)
    }
}

/// Drawn as the app's chat draws the reader's own message: `rounded-2xl px-3.5 py-2 text-chat`, filled `.user-bubble`'s dark blue.
private struct Bubble: View {
    let reply: ReplyMedia

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if !reply.text.isEmpty {
                Text(inlineMarkdown(reply.text))
                    .font(.system(size: 15))
                    .lineSpacing(5)
                    .foregroundStyle(.white)
                    .lineLimit(8)
            }
            if let first = reply.images.first {
                // One picture, the rest a stack of cards peeking out under it: Dray's chat holds them all.
                let behind = min(reply.images.count - 1, 2)
                // Clipped before the frame, so the corners are the picture's and not the bubble's.
                RemoteImage(ref: first, room: CGSize(width: CGFloat.infinity, height: 220))
                    .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                    .background {
                        ForEach((0..<behind).reversed(), id: \.self) { i in
                            let depth = CGFloat(i + 1)
                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                .fill(.white.opacity(0.55 - 0.2 * Double(i)))
                                .padding(.horizontal, 7 * depth)
                                .offset(y: 5 * depth)
                        }
                    }
                    .padding(.bottom, 5 * CGFloat(behind))
                    .frame(maxHeight: 220 + 5 * CGFloat(behind), alignment: .leading)
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .fixedSize(horizontal: false, vertical: true)
        .background {
            // oklch(0.562 0.17 252), App.css's dark `.user-bubble`.
            RoundedRectangle(cornerRadius: 18, style: .continuous).fill(Color(.sRGB, red: 0, green: 0.461, blue: 0.832))
                .shadow(color: .black.opacity(0.3), radius: 10, y: 3)
        }
        .contentShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
    }
}

/// A reply split for the bubble and the voice: the pictures it names, and its words
/// with every image and video path taken out. A video draws nothing here (#2337).
struct ReplyMedia: Equatable {
    let images: [ImageRef]
    let text: String

    /// Nothing left to show or say: a reply that only named a video.
    var isEmpty: Bool { images.isEmpty && text.isEmpty }

    /// The extensions the desktop's library counts as video.
    private static let videoPath = #/(?:^|[\s"'`(<>\[=:])@?(\/[^\/\s"'`()<>][^\s"'`()<>]*\.(?:mp4|mov|m4v|webm|mkv|avi))(?=$|[\s"'`()<>\],;:!?]|\.(?:$|\s))/#
        .ignoresCase()
    private static let markdownImage = /!\[[^\]]*\]\(<?([^)\s>]+)>?(?:\s+"[^"]*")?\)/

    init(_ reply: String) {
        // Every markdown image outside code, on its own line or inside a sentence: `imagePaths`
        // takes bare paths alone, and leaves out one a markdown image line already names.
        var fenced = false
        let marked = reply.split(separator: "\n", omittingEmptySubsequences: false).flatMap { line -> [String] in
            if line.trimmingCharacters(in: .whitespaces).hasPrefix("```") { fenced.toggle(); return [] }
            return fenced ? [] : line.matches(of: Self.markdownImage).map { String($0.output.1) }
        }
        let paths = imagePaths(in: reply)
        let videos = reply.matches(of: Self.videoPath).map { String($0.output.1) }
        var seen = Set<String>()
        images = (marked.filter { $0.wholeMatch(of: /.*\.(?:mp4|mov|m4v|webm|mkv|avi)/.ignoresCase()) == nil } + paths)
            .filter { seen.insert($0).inserted }
            // In the order the reply names them, markdown or bare.
            .sorted { (reply.range(of: $0)?.lowerBound ?? reply.endIndex) < (reply.range(of: $1)?.lowerBound ?? reply.endIndex) }
            // A path is read off the reply's server; a URL as it is.
            .map { $0.hasPrefix("/") ? ImageRef(path: $0, url: nil, mimeType: nil) : ImageRef(path: nil, url: $0, mimeType: nil) }
        let lines = Set(marked)
        // `hiding` keeps a markdown image line whole, so those go here.
        text = hiding(marked + paths + videos, in: reply)
            .split(separator: "\n", omittingEmptySubsequences: false)
            .filter { line in
                guard let m = line.trimmingCharacters(in: .whitespaces).wholeMatch(of: Self.markdownImage) else { return true }
                return !lines.contains(String(m.1))
            }
            .joined(separator: "\n")
            // A picture's line gone leaves its blank lines either side of it.
            .replacing(/\n{3,}/, with: "\n\n")
            .trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

private extension VerticalAlignment {
    /// A bot's face and its first bubble, centre to centre.
    enum FirstBubble: AlignmentID {
        static func defaultValue(in d: ViewDimensions) -> CGFloat { d[.top] }
    }
    static let firstBubble = VerticalAlignment(FirstBubble.self)
}

/// Only the group's first bubble names the line its face centres on.
private struct FirstBubbleGuide: ViewModifier {
    let on: Bool
    func body(content: Content) -> some View {
        if on { content.alignmentGuide(.firstBubble) { $0[VerticalAlignment.center] } } else { content }
    }
}
