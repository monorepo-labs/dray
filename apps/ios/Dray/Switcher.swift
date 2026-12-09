import SwiftUI
import UIKit

/// Enters the switcher from the chat a right-edge swipe was made in.
struct EnterSwitcherKey: EnvironmentKey { static let defaultValue: ((SessionKey) -> Void)? = nil }

extension EnvironmentValues {
    var enterSwitcher: ((SessionKey) -> Void)? {
        get { self[EnterSwitcherKey.self] }
        set { self[EnterSwitcherKey.self] = newValue }
    }
}

extension Store {
    /// The switcher's cards: what the list shows, bots' chats then its task rows. A bot's task the
    /// switcher is opened from joins after `bot`, the chat it was opened over, being its card to leave on.
    func switcherKeys(from: SessionKey, bot: SessionKey?) -> [SessionKey] {
        var out = allBots.compactMap { botChat($0.server, $0.bot).last }
        out += runs(project: nil).flatMap { $0.rows.map(\.key) }
        if !out.contains(from) { out.insert(from, at: bot.flatMap { out.firstIndex(of: $0) }.map { $0 + 1 } ?? 0) }
        return out
    }
}

enum Switcher {
    /// The window as it is now: the open chat's card, drawn at full size so shrinking it is seamless.
    static func snapshot() -> UIImage? {
        let window = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
            .flatMap(\.windows).first(where: \.isKeyWindow)
        guard let window else { return nil }
        return UIGraphicsImageRenderer(bounds: window.bounds).image { _ in
            window.drawHierarchy(in: window.bounds, afterScreenUpdates: false)
        }
    }
}

/// The app switcher for chats: the open one shrinks into a card among the others, swiped through sideways.
/// Cards are laid out at full screen size and the whole strip scaled, so the open card starts as the screen itself
/// and no card moves in the strip as it grows or shrinks.
struct SwitcherView: View {
    @Environment(Store.self) private var store
    let from: SessionKey
    let keys: [SessionKey]
    let shots: [SessionKey: UIImage]
    /// The picked chat, or nil to stay on `from`.
    let done: (SessionKey?) -> Void
    @State private var shrunk = false
    @State private var focus: SessionKey?
    @State private var leaving = false

    private static let scale: CGFloat = 0.76

    var body: some View {
        GeometryReader { g in
            let size = g.size
            let wide = size.width / Self.scale
            ScrollViewReader { proxy in
                ScrollView(.horizontal) {
                    LazyHStack(spacing: size.width * 0.06) {
                        ForEach(keys, id: \.self) { k in card(k, size).id(k) }
                    }
                    .scrollTargetLayout()
                }
                .scrollIndicators(.hidden)
                .scrollTargetBehavior(.viewAligned)
                .scrollPosition(id: $focus, anchor: .center)
                .contentMargins(.horizontal, (wide - size.width) / 2, for: .scrollContent)
                .scrollClipDisabled()
                .scrollDisabled(!shrunk || leaving)
                .frame(width: wide, height: size.height)
                .scaleEffect(shrunk ? Self.scale : 1)
                // Up by half the label, so card and label together sit centred.
                .offset(y: shrunk ? -30 : 0)
                .frame(width: size.width, height: size.height)
                .onAppear {
                    proxy.scrollTo(from, anchor: .center)
                    focus = from
                    Haptic.tap()
                    withAnimation(.spring(duration: 0.38, bounce: 0.12)) { shrunk = true }
                }
            }
        }
        .background(Color.black.opacity(shrunk ? 1 : 0))
        .background { HostPan(start: .leftEdge) { _ in pick(from) } }
        .ignoresSafeArea()
    }

    private func card(_ k: SessionKey, _ size: CGSize) -> some View {
        Group {
            if let shot = shots[k] {
                Image(uiImage: shot).resizable()
            } else {
                placeholder(k)
            }
        }
        .frame(width: size.width, height: size.height)
        .clipShape(.rect(cornerRadius: shrunk ? 26 / Self.scale : 0))
        .overlay(alignment: .bottom) {
            label(k)
                .frame(width: size.width * 0.9)
                .alignmentGuide(.bottom) { $0[.top] - 16 }
                .opacity(shrunk ? 1 : 0)
        }
        .contentShape(.rect)
        .onTapGesture { pick(k) }
    }

    /// A chat not seen since launch, as an app with no snapshot shows its launch screen: a bot's face, a task's blank page.
    private func placeholder(_ k: SessionKey) -> some View {
        // A ZStack, not a Group: a Group's modifiers go to its children, and a task's has none, so its card vanished.
        ZStack { if let bot = store.bot(k) { BotFace(bot: bot, size: 120) } }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.page)
    }

    /// Centred below each card, sized for the strip's scale: a bot's face over its name, a task's title alone.
    private func label(_ k: SessionKey) -> some View {
        let bot = store.bot(k)
        return VStack(spacing: 8) {
            if let bot { BotFace(bot: bot, size: 40) }
            Text(bot?.name ?? store.items[k]?.title ?? "Untitled")
                .font(.system(size: 20, weight: .semibold))
                .foregroundStyle(.white)
                .lineLimit(1)
        }
    }

    /// Centres the card if it isn't, then grows it back to the screen and opens it.
    private func pick(_ k: SessionKey) {
        guard shrunk, !leaving else { return }
        leaving = true
        let grow = {
            withAnimation(.spring(duration: 0.32, bounce: 0)) { shrunk = false } completion: {
                done(k == from ? nil : k)
            }
        }
        if focus == k { return grow() }
        withAnimation(.easeOut(duration: 0.22)) { focus = k } completion: { grow() }
    }
}
