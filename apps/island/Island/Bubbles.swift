import SwiftUI

/// A bot's finished reply on screen in place of the Done pill: one bubble a bot,
/// two bots at most, the rest of a bot's messages waiting behind its front one.
@MainActor @Observable final class Bubbles {
    struct Message: Identifiable, Equatable {
        let id = UUID()
        let key: SessionKey
        let bot: Bot
        let text: String
    }

    enum Place: String, CaseIterable {
        case corner, island
        var label: String { self == .corner ? "Top Right" : "Island" }
    }

    /// One queue a bot, in the order each first spoke; the front of each is its bubble.
    private(set) var queues: [[Message]] = []
    var shown: ArraySlice<[Message]> { queues.prefix(2) }
    /// Swipe travel per bubble.
    var offsets: [UUID: CGFloat] = [:]
    /// Each front bubble's frame in its window, top-left origin: a trackpad swipe goes to the one under the fingers.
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
        guard let i = queues.firstIndex(where: { $0.first?.id == id }) else { return }
        queues[i].removeFirst()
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
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { self.clear(id) }
        } else {
            withAnimation(.spring(duration: 0.3, bounce: 0.3)) { offsets[id] = 0 }
        }
    }
}

struct BubblesView: View {
    @Bindable var composer: Composer
    var bubbles: Bubbles { composer.bubbles }
    static let width: CGFloat = 340

    /// Bubbles grow away from the island: down from the notch, up from above the Dock.
    private var upward: Bool { composer.bubblePlace == .island && composer.placement == .bottom }

    /// Clear of the island, open or shut, or of the menu bar in the corner.
    private var inset: CGFloat {
        guard composer.bubblePlace == .island else { return 12 }
        let island = composer.shown ? composer.cardHeight : composer.placement == .notch ? composer.barHeight : 0
        return island + (composer.placement == .notch ? 8 : 20)
    }

    var body: some View {
        VStack(spacing: 10) {
            ForEach(upward ? Array(bubbles.shown.reversed()) : Array(bubbles.shown), id: \.first!.bot.id) { queue in
                ZStack {
                    // The ones waiting, as edges under the front.
                    ForEach(Array(queue.dropFirst().prefix(2).enumerated()), id: \.element.id) { i, m in
                        Bubble(message: m)
                            .scaleEffect(1 - 0.05 * CGFloat(i + 1))
                            .offset(y: CGFloat(i + 1) * (upward ? -7 : 7))
                            .opacity(0.6)
                            .zIndex(-Double(i + 1))
                    }
                    let m = queue[0]
                    Bubble(message: m)
                        .id(m.id)
                        .offset(x: bubbles.offsets[m.id] ?? 0)
                        .opacity(1 - min(abs(bubbles.offsets[m.id] ?? 0) / 400, 0.6))
                        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { bubbles.frames[m.id] = $0 }
                        .gesture(DragGesture(minimumDistance: 6).onChanged { bubbles.offsets[m.id] = $0.translation.width }
                            .onEnded { _ in bubbles.release(m.id) })
                        .task(id: m.id) {
                            try? await Task.sleep(for: .seconds(30))
                            withAnimation(.easeOut(duration: 0.4)) { bubbles.clear(m.id) }
                        }
                        .transition(.asymmetric(insertion: .scale(scale: 0.9).combined(with: .opacity), removal: .opacity))
                }
                .transition(.move(edge: composer.bubblePlace == .corner ? .trailing : upward ? .bottom : .top).combined(with: .opacity))
            }
        }
        .padding(.top, upward ? 0 : inset)
        .padding(.bottom, upward ? inset : 0)
        .padding(.horizontal, 12)
        .frame(maxWidth: .infinity, maxHeight: .infinity,
               alignment: composer.bubblePlace == .corner ? .topTrailing : upward ? .bottom : .top)
        .animation(.spring(duration: 0.4, bounce: 0.2), value: bubbles.queues.map { $0.map(\.id) })
        .animation(.spring(duration: 0.35, bounce: 0.2), value: inset)
        .environment(\.colorScheme, .dark)
    }
}

private struct Bubble: View {
    let message: Bubbles.Message

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            BotFace(bot: message.bot, size: 28)
            VStack(alignment: .leading, spacing: 3) {
                Text(message.bot.name).font(.system(size: 12, weight: .semibold)).foregroundStyle(.white.opacity(0.6))
                Text(inlineMarkdown(message.text))
                    .font(.system(size: 13))
                    .foregroundStyle(.white)
                    .lineLimit(6)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
        }
        .padding(12)
        .frame(width: BubblesView.width)
        .background {
            RoundedRectangle(cornerRadius: 18, style: .continuous).fill(.black)
                .overlay { RoundedRectangle(cornerRadius: 18, style: .continuous).stroke(.white.opacity(0.1), lineWidth: 1) }
                .shadow(color: .black.opacity(0.35), radius: 12, y: 4)
        }
        .contentShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
    }
}
