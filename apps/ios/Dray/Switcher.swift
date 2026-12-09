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
    /// The switcher's cards: what the list shows, bots' chats then its task rows. A chat opened from
    /// elsewhere, a settled one say, leads, being the card to leave on.
    func switcherKeys(from: SessionKey) -> [SessionKey] {
        var out = allBots.compactMap { botChat($0.server, $0.bot).last }
        out += runs(project: nil).flatMap { $0.rows.map(\.key) }
        if !out.contains(from) { out.insert(from, at: 0) }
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
        // A snapshot's name at its top, but the centred one's, whose header already shows it.
        .overlay(alignment: .top) {
            Text(title(k))
                .font(.system(size: 20, weight: .semibold))
                .foregroundStyle(.white)
                .lineLimit(1)
                .padding(.horizontal, 28)
                .padding(.top, 28)
                .padding(.bottom, 48)
                .frame(maxWidth: .infinity)
                .background(LinearGradient(colors: [.black.opacity(0.8), .clear], startPoint: .top, endPoint: .bottom))
                .opacity(shrunk && focus != k && shots[k] != nil ? 1 : 0)
        }
        .clipShape(.rect(cornerRadius: shrunk ? 26 / Self.scale : 0))
        .animation(.easeOut(duration: 0.2), value: focus)
        .contentShape(.rect)
        .onTapGesture { pick(k) }
    }

    /// A chat not seen since launch, as an app with no snapshot shows its launch screen: its face
    /// over its name, in the middle. A bot's face is its own; a task's is made from its id, and dimmed.
    private func placeholder(_ k: SessionKey) -> some View {
        VStack(spacing: 14) {
            if let bot = store.bot(k) {
                BotFace(bot: bot, size: 88)
            } else {
                BotFace(seed: k.id, size: 88).opacity(0.1)
            }
            Text(title(k))
                .font(.system(size: 20, weight: .semibold))
                .foregroundStyle(.white)
                .lineLimit(2)
                .multilineTextAlignment(.center)
                .padding(.horizontal, 28)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.page)
    }

    private func title(_ k: SessionKey) -> String {
        store.bot(k)?.name ?? store.items[k].map { $0.title.isEmpty ? "Untitled" : $0.title } ?? "Untitled"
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
