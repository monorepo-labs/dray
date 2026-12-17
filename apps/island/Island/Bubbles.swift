import SwiftUI

/// A bot's finished reply on screen in place of the Done pill: each bot's
/// messages one under another beside its face, a few at a time, the rest
/// waiting for room.
@MainActor @Observable final class Bubbles {
    struct Message: Identifiable, Equatable {
        let id = UUID()
        let key: SessionKey
        let bot: Bot
        let text: String

        /// Long enough to read at 200 words a minute, and a few seconds to notice it first.
        var lasts: Duration {
            let words = text.split(whereSeparator: \.isWhitespace).count
            return .seconds(min(max(Double(words) * 0.3 + 4, 6), 60))
        }
    }

    enum Place: String, CaseIterable {
        case corner, island
        var label: String { self == .corner ? "Top Right" : "Island" }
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
    @ObservationIgnored private var swiping: UUID?

    /// The reply a main-thread turn ended on, once it ends; nil for anything else.
    func finished(_ key: SessionKey, _ e: AgentEvent) -> String? {
        guard e.subagent == nil else { return nil }
        switch e.payload {
        case .userMessage:
            replies[key] = nil
        case .assistantText(let text) where !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty:
            replies[key] = text
        case .turnCompleted(let failed, let finalText):
            defer { replies[key] = nil }
            guard !failed, let text = replies[key] ?? finalText, !text.isEmpty else { return nil }
            return text
        default:
            break
        }
        return nil
    }

    func add(_ key: SessionKey, _ bot: Bot, _ text: String) {
        let m = Message(key: key, bot: bot, text: text)
        if let i = queues.firstIndex(where: { $0.first?.bot.id == bot.id && $0.first?.key.server == key.server }) {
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
        if e.phase == .began { swiping = frames.first { $0.value.contains(point) }?.key }
        guard let id = swiping else { return }
        switch e.phase {
        case .changed:
            offsets[id, default: 0] += e.isDirectionInvertedFromDevice ? e.scrollingDeltaX : -e.scrollingDeltaX
        case .ended, .cancelled:
            swiping = nil
            release(id)
        default:
            break
        }
    }

    func release(_ id: UUID) {
        let dx = offsets[id] ?? 0
        if abs(dx) > Self.throwAt {
            withAnimation(.easeOut(duration: 0.2)) { offsets[id] = dx < 0 ? -500 : 500 }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { withAnimation(.spring(duration: 0.35)) { self.clear(id) } }
        } else {
            withAnimation(.spring(duration: 0.3, bounce: 0.3)) { offsets[id] = 0 }
        }
    }
}

struct BubblesView: View {
    @Bindable var composer: Composer
    var bubbles: Bubbles { composer.bubbles }
    static let face: CGFloat = 56
    static let gutter: CGFloat = 8

    /// Groups grow away from the island: down from the notch, up from above the Dock.
    private var upward: Bool { composer.bubblePlace == .island && composer.placement == .bottom }

    /// Clear of the island, open or shut, or a fifth of the way down the screen in the corner.
    private var inset: CGFloat {
        guard composer.bubblePlace == .island else { return composer.bubbleTop }
        let island = composer.shown ? composer.cardHeight : composer.placement == .notch ? composer.barHeight : 0
        return island + (composer.placement == .notch ? 8 : 20)
    }

    /// This bot's reply is being read aloud now.
    private func speaking(_ m: Bubbles.Message) -> Bool {
        composer.voice.state == .speaking && !composer.voice.paused && composer.voice.bot?.id == m.bot.id && composer.voice.key?.server == m.key.server
    }

    var body: some View {
        let groups = bubbles.shown
        VStack(alignment: .leading, spacing: 14) {
            ForEach(upward ? groups.reversed() : groups, id: \.first!.bot.id) { group in
                let talking = speaking(group[0])
                HStack(alignment: .firstBubble, spacing: Self.gutter) {
                    // The face the island draws while it talks, so a reply read aloud moves it here.
                    ListeningFace(bot: group[0].bot, size: Self.face,
                                  level: talking ? composer.voice.level : 0, state: talking ? .recording : .idle)
                        .alignmentGuide(.firstBubble) { $0[VerticalAlignment.center] }
                    VStack(alignment: .leading, spacing: 4) {
                        ForEach(group) { m in
                            Bubble(text: m.text)
                                .modifier(FirstBubbleGuide(on: m.id == group[0].id))
                                .offset(x: bubbles.offsets[m.id] ?? 0)
                                .opacity(1 - min(abs(bubbles.offsets[m.id] ?? 0) / 400, 0.6))
                                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { bubbles.frames[m.id] = $0 }
                                .gesture(DragGesture(minimumDistance: 6).onChanged { bubbles.offsets[m.id] = $0.translation.width }
                                    .onEnded { _ in bubbles.release(m.id) })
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
        .padding(.top, upward ? 0 : inset)
        .padding(.bottom, upward ? inset : 0)
        .padding(.horizontal, 8)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: upward ? .bottomLeading : .topLeading)
        .animation(.spring(duration: 0.4, bounce: 0.15), value: groups.map { $0.map(\.id) })
        .animation(.spring(duration: 0.35, bounce: 0.2), value: inset)
        .environment(\.colorScheme, .dark)
    }
}

/// Drawn as the app's chat draws the reader's own message: `rounded-2xl px-3.5 py-2 text-chat`, filled `.user-bubble`'s dark blue.
private struct Bubble: View {
    let text: String

    var body: some View {
        Text(inlineMarkdown(text))
            .font(.system(size: 15))
            .lineSpacing(5)
            .foregroundStyle(.white)
            .lineLimit(8)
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
