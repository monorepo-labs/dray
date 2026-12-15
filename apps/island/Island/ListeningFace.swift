import SwiftUI

/// The orb's place when a bot is the target: its own face, still at rest and
/// listening while the microphone is open. Eased by the orb's own driver, so
/// it hears the voice exactly as the orb would.
struct ListeningFace: View {
    let bot: Bot
    let size: CGFloat
    let level: Float
    let state: Dictation

    var body: some View {
        OrbDriver(size: size, level: level, state: state) { ListeningPose(bot: bot, frame: $0) }
    }
}

/// One eased frame of a listening face.
struct ListeningPose: View {
    let bot: Bot
    let frame: OrbFrame
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let f = frame, size = frame.size
        let face = bot.avatar ?? .seeded(bot.id)
        let shape = face.shapeName
        let eye = BotFace.eyes[shape]!
        let k = size / 100
        let dark = scheme == .dark
        let painter = BotFace(seed: bot.id, avatar: bot.avatar, size: size)
        let fill = painter.eyeFill(face.named?.name, gloss: true, dark: dark)
        // `rec` opens the face up, `level` is the voice now, `energy` the voice lately.
        let on = f.rec, v = f.level, w = f.work
        let blink = 1 - on * (1 - Self.blink(f.t))
        // Quiet with the mic open: energy falls about a second after the voice does.
        let quiet = on * max(0, 1 - f.energy * 3)
        let around = Self.lookAround(f.t)
        // Turning words into text: eyes up and pondering, now up-left, now up, now up-right.
        let ponder = Self.ponder(f.t)
        let eyeX = quiet * around.x + w * ponder
        let eyeY = quiet * around.y - w * (10 + sin(f.t * 2))
        let eyeH = 1 - 0.25 * w
        let tilt = w * ponder * 0.8
        let grow = 1 + on * (0.02 + 0.1 * v)

        return ZStack {
            Canvas { ctx, _ in painter.paintBody(ctx, BotFace.paths[shape]!.applying(.init(scaleX: k, y: k)), face, k: k, dark: dark) }
            ForEach([-1.0, 1.0], id: \.self) { side in
                Capsule().fill(fill)
                    .frame(width: eye.width * k, height: eye.height * k)
                    .scaleEffect(x: 1, y: eyeH * blink)
                    .position(x: (50 + side * (eye.gap + eye.width) / 2 + eyeX) * k, y: (eye.centre + eyeY) * k)
            }
        }
        .frame(width: size, height: size)
        .scaleEffect(grow)
        .rotationEffect(.degrees(tilt))
    }

    /// Eyes left, hold, right, hold, home: where a quiet listener looks, in face units.
    private static func lookAround(_ t: Double) -> (x: Double, y: Double) {
        let p = (t / 4).truncatingRemainder(dividingBy: 1)
        return (track(p, [(0, 0), (0.1, -7), (0.35, -7), (0.45, 6), (0.7, 6), (0.8, 0), (1, 0)]),
                track(p, [(0, 0), (0.45, 0), (0.5, -3), (0.7, -3), (0.8, 0), (1, 0)]))
    }

    /// Where pondering eyes sit across, in face units: right, centre, left, centre.
    private static func ponder(_ t: Double) -> Double {
        track((t / 3.6).truncatingRemainder(dividingBy: 1), [(0, 0), (0.1, 6), (0.35, 6), (0.45, 0), (0.6, 0), (0.7, -6), (0.9, -6), (1, 0)])
    }

    /// A keyframe track at `p` (0–1), eased between frames.
    private static func track(_ p: Double, _ keys: [(Double, Double)]) -> Double {
        guard let i = keys.firstIndex(where: { $0.0 >= p }), i > 0 else { return keys[0].1 }
        let (a, b) = (keys[i - 1], keys[i])
        let x = (p - a.0) / (b.0 - a.0)
        return a.1 + (b.1 - a.1) * x * x * (3 - 2 * x)
    }

    /// Open at 1, shut at 0.12: a quick blink every ~3.5 beats of the driver's clock.
    private static func blink(_ t: Double) -> Double {
        let p = (t / 3.5).truncatingRemainder(dividingBy: 1)
        guard p > 0.9 else { return 1 }
        return 0.12 + 0.88 * abs(p - 0.95) / 0.05
    }
}
