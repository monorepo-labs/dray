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

    /// Whether a right-edge swipe in this chat enters the switcher: never in a bot's task, which the list hides.
    func switches(_ key: SessionKey) -> Bool { items[key]?.hidden != true || bot(key) != nil }
}

enum Switcher {
    /// Set once the peek has played or the switcher was entered, after which the peek never plays.
    static let learnedKey = "switcher.learned"
    /// How far the peek slides the chat, the gap before the next card and both cards' corners.
    static let peekDistance: CGFloat = 48
    static let peekGap: CGFloat = 12
    static let peekRadius: CGFloat = 32

    /// How many cards a released drag moves, signed, positive being on to the next card (a drag left).
    /// An ordinary swipe moves one; distance past half a card's travel and speed past `skipSpeed` each add more.
    /// A drag pulled back at release stays put, as does one too short and slow to mean anything.
    static func steps(translation: CGFloat, velocity: CGFloat, pitch: CGFloat) -> Int {
        let along = -translation, speed = -velocity
        let nudge = pitch * 0.25, flick: CGFloat = 300
        if abs(along) < nudge && abs(speed) < flick { return 0 }
        let dir: CGFloat
        if abs(along) < nudge { dir = speed > 0 ? 1 : -1 } else if along * speed < 0 && abs(speed) >= flick { return 0 } else { dir = along > 0 ? 1 : -1 }
        let far = max(0, along * dir) / (pitch * 0.5)
        let fast = max(0, speed * dir - skipSpeed) / speedPerCard
        return Int(dir) * max(1, Int(far + fast))
    }
    /// Release speed, in points a second, a swipe must pass before it skips a card, and each further card's worth.
    static let skipSpeed: CGFloat = 1600
    static let speedPerCard: CGFloat = 800

    /// Where the strip sits for a finger this far along: slow to start, then with it, `ramp / 2` behind.
    static func follow(_ t: CGFloat, ramp: CGFloat = 56) -> CGFloat {
        let a = abs(t)
        let out = a < ramp ? a * a / (2 * ramp) : a - ramp / 2
        return t < 0 ? -out : out
    }

    /// UIScrollView's rubber band past an end: gives less the further it is pulled, never past `span`.
    static func band(_ x: CGFloat, _ span: CGFloat) -> CGFloat {
        let a = abs(x), out = (1 - 1 / (a * 0.55 / span + 1)) * span
        return x < 0 ? -out : out
    }

    /// How near the screen's left edge a drag starts to read as leaving the switcher.
    static let edge: CGFloat = 24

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

/// The app switcher for chats: the open one shrinks into a card among the others, dragged through sideways.
/// Cards are laid out at full screen size and the whole strip scaled, so the open card starts as the screen itself
/// and no card moves in the strip as it grows or shrinks. Its own drag rather than a scroll view's, so an ordinary
/// swipe moves one card and the strip eases in under the finger and settles on a spring (#2110).
struct SwitcherView: View {
    @Environment(Store.self) private var store
    let from: SessionKey
    let keys: [SessionKey]
    /// The open chat as it looked; only its card shows a picture, the rest their face and name.
    let shot: UIImage?
    /// The picked chat, or nil to stay on `from`.
    let done: (SessionKey?) -> Void
    @State private var shrunk = false
    /// The centred card, by key: `keys` changes under it as the server's list moves.
    @State private var focus: SessionKey
    /// How far the finger has the strip off `index`, in screen points.
    @State private var drag: CGFloat = 0
    @State private var leaving = false

    private static let scale: CGFloat = 0.76

    init(from: SessionKey, keys: [SessionKey], shot: UIImage?, done: @escaping (SessionKey?) -> Void) {
        (self.from, self.keys, self.shot, self.done) = (from, keys, shot, done)
        // Set before the first frame, or the strip draws once on the first card.
        _focus = State(initialValue: from)
    }

    private var index: Int { keys.firstIndex(of: focus) ?? 0 }

    var body: some View {
        GeometryReader { g in
            let size = g.size
            let gap = size.width * 0.06
            // One card's travel on screen, the strip being scaled.
            let pitch = (size.width + gap) * Self.scale
            // ponytail: every card is built, fine for tens of chats; draw only those near `index` if lists grow to hundreds.
            HStack(spacing: gap) {
                ForEach(keys, id: \.self) { k in card(k, size) }
            }
            .frame(width: size.width, height: size.height, alignment: .leading)
            .offset(x: -CGFloat(index) * (size.width + gap) + drag / Self.scale)
            .scaleEffect(shrunk ? Self.scale : 1)
            .contentShape(.rect)
            .gesture(DragGesture(minimumDistance: 10, coordinateSpace: .global)
                .onChanged { v in
                    // In from the left edge is leaving, which `HostPan` may not get first against this drag.
                    guard v.startLocation.x > Switcher.edge else { return }
                    let t = v.translation.width
                    // Past either end there is no card, so it gives as a scroll view's edge does.
                    let end = t > 0 ? index == 0 : index == keys.count - 1
                    drag = end ? Switcher.band(Switcher.follow(t), size.width) : Switcher.follow(t)
                }
                .onEnded { v in
                    if v.startLocation.x > Switcher.edge { settle(v.translation.width, v.velocity.width, pitch) } else if v.translation.width > 30 { pick(from) }
                },
                // `isEnabled:` is iOS 18; off, the cards' taps still go through.
                including: shrunk && !leaving ? .all : .subviews)
            .accessibilityScrollAction { edge in
                guard shrunk, !leaving else { return }
                let to = index + (edge == .trailing ? 1 : edge == .leading ? -1 : 0)
                withAnimation(.spring(duration: 0.4, bounce: 0)) { focus = keys[min(max(to, 0), keys.count - 1)] }
            }
            // A card gone from under the strip: its neighbour, where it stood, takes the centre.
            .onChange(of: keys) { old, new in
                guard !new.contains(focus), !new.isEmpty else { return }
                focus = new[min(old.firstIndex(of: focus) ?? 0, new.count - 1)]
            }
            .onAppear {
                withAnimation(.spring(duration: 0.38, bounce: 0.12)) { shrunk = true }
            }
        }
        .background(Color.black.opacity(shrunk ? 1 : 0))
        .background { HostPan(start: .leftEdge) { _ in pick(from) } }
        .ignoresSafeArea()
    }

    /// Lands the strip on the card a released drag earns, carrying the finger's speed into the spring
    /// so it decelerates on rather than starting from rest; a longer jump takes a little longer.
    private func settle(_ translation: CGFloat, _ velocity: CGFloat, _ pitch: CGFloat) {
        let to = min(max(index + Switcher.steps(translation: translation, velocity: velocity, pitch: pitch), 0), keys.count - 1)
        // Where the strip has left to go on screen, and the speed as a share of it, which is what the spring takes.
        let left = -CGFloat(to - index) * pitch - drag
        let speed = abs(left) > 1 ? max(0, min(velocity / left, 12)) : 0
        let duration = 0.42 + 0.06 * Double(min(abs(to - index), 5))
        withAnimation(.interpolatingSpring(duration: duration, bounce: 0.04, initialVelocity: speed)) {
            focus = keys[to]
            drag = 0
        }
    }

    private func card(_ k: SessionKey, _ size: CGSize) -> some View {
        Group {
            if k == from, let shot {
                Image(uiImage: shot).resizable()
            } else {
                placeholder(k)
            }
        }
        .frame(width: size.width, height: size.height)
        .clipShape(.rect(cornerRadius: shrunk ? 26 / Self.scale : 0))
        .contentShape(.rect)
        .onTapGesture { pick(k) }
    }

    /// Every card but the open chat's: its face over its name, in the middle. A bot's face is its own; a task's is made from its id, and dimmed.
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
        guard shrunk, !leaving, let i = keys.firstIndex(of: k) else { return }
        leaving = true
        let grow = {
            withAnimation(.spring(duration: 0.32, bounce: 0)) { shrunk = false } completion: {
                done(k == from ? nil : k)
            }
        }
        if index == i && drag == 0 { return grow() }
        withAnimation(.easeOut(duration: 0.22)) { focus = k; drag = 0 } completion: { grow() }
    }
}

/// The open chat, as `shot` shows it, slid left onto black to show the next card's edge, then back; `done` once home.
/// A picture rather than the chat itself, so the bar and its buttons go with it, as they do into the switcher.
struct SwitcherPeek: View {
    let shot: UIImage
    let done: () -> Void
    @State private var offset: CGFloat = 0

    var body: some View {
        GeometryReader { g in
            ZStack(alignment: .leading) {
                Image(uiImage: shot).resizable()
                    .frame(width: g.size.width, height: g.size.height)
                    .clipShape(.rect(cornerRadius: offset == 0 ? 0 : Switcher.peekRadius, style: .continuous))
                    .offset(x: offset)
                RoundedRectangle(cornerRadius: Switcher.peekRadius, style: .continuous)
                    .fill(Theme.card)
                    .frame(width: g.size.width)
                    .offset(x: g.size.width + Switcher.peekGap + offset)
            }
        }
        .background(.black)
        .ignoresSafeArea()
        .accessibilityHidden(true)
        .onAppear {
            withAnimation(.spring(duration: 0.4, bounce: 0)) { offset = -Switcher.peekDistance } completion: {
                withAnimation(.spring(duration: 0.5, bounce: 0).delay(0.15)) { offset = 0 } completion: { done() }
            }
        }
    }
}
