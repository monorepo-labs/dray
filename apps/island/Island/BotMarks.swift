import SwiftUI

/// A bot's face is the iOS app's `BotFace`, compiled here by path.
extension BotFace {
    init(bot: Bot, size: CGFloat = 20) {
        self.init(seed: bot.id, avatar: bot.avatar, size: size)
    }
}

/// The app's `TypingDots`: what a bot shows while it works, in place of the task orb.
struct TypingDots: View {
    @Environment(\.motionPaused) private var hidden
    @Environment(\.accessibilityReduceMotion) private var still

    var body: some View {
        TimelineView(.animation(paused: hidden || still)) { context in
            let t = context.date.timeIntervalSinceReferenceDate
            HStack(spacing: 2) {
                ForEach(0..<3) { i in
                    let k = still ? 0 : Self.lift(t - Double(i) * 0.16)
                    Circle().fill(.white.opacity(0.5))
                        .frame(width: 4, height: 4)
                        .opacity(0.35 + 0.65 * k)
                        .offset(y: -2 * k)
                }
            }
        }
        .accessibilityLabel("Working")
    }

    /// The CSS `typing-dot` keyframes: up at 30% of a 1.2s cycle, back at 60%, rest after.
    private static func lift(_ t: Double) -> Double {
        let p = (t.truncatingRemainder(dividingBy: 1.2) + 1.2).truncatingRemainder(dividingBy: 1.2) / 1.2
        let k = p < 0.3 ? p / 0.3 : p < 0.6 ? (0.6 - p) / 0.3 : 0
        return k * k * (3 - 2 * k)
    }
}
