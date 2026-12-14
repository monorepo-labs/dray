import SwiftUI

/// What the bot is doing, as its face shows it: `idle` holds still, `alive`
/// breathes, glances and blinks, `working` does the same at half the reach,
/// its eyes turned into three pulsing typing dots.
enum FaceState: Equatable {
    case idle, working, alive

    /// The desktop's `faceOf`: typing while it works, alive at a normal pace while
    /// a card waits on the reader, at its chillest while a reply sits unread.
    static func of(busy: Bool = false, asking: Bool = false, unread: Bool = false) -> (state: FaceState, pace: Double) {
        busy ? (.working, 0.5) : asking ? (.alive, 0.5) : unread ? (.alive, 0) : (.idle, 0.5)
    }
}

/// How a face is painted: the glossy take, which ships, or the palette's flat fill.
enum FaceFinish { case gradient, flat }

/// A bot's face, or a bot task's: the desktop's `BotFace.tsx`, an upright body
/// and two pill eyes in a 100-unit box. Shared with the alert extension and the island.
struct BotFace: View {
    /// A bot's id, or a task's session id: what a face with no pick is seeded from.
    let seed: String
    var avatar: BotAvatar?
    var size: CGFloat = 20
    var state: FaceState = .idle
    /// How lively `alive` is, 0 (chill) to 1 (urgent).
    var pace: Double = 0.5
    var finish: FaceFinish = .gradient

    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var still

    init(seed: String, avatar: BotAvatar? = nil, size: CGFloat = 20, state: FaceState = .idle, pace: Double = 0.5, finish: FaceFinish = .gradient) {
        self.seed = seed
        self.avatar = avatar
        self.size = size
        self.state = state
        self.pace = pace
        self.finish = finish
    }

    var body: some View {
        let face = avatar ?? .seeded(seed)
        let shape = face.shapeName
        let eye = Self.eyes[shape]!
        let k = size / 100
        let gloss = finish == .gradient
        let dark = scheme == .dark
        let name = face.named?.name
        let working = state == .working
        TimelineView(.animation(paused: state == .idle || still)) { tl in
            let now = still || state == .idle ? Pose.rest : pose(at: tl.date.timeIntervalSinceReferenceDate)
            let fill = eyeFill(name, gloss: gloss, dark: dark)
            ZStack {
                Canvas { ctx, _ in paintBody(ctx, Self.paths[shape]!.applying(.init(scaleX: k, y: k)), face, k: k, dark: dark) }
                ZStack {
                    ForEach([-1.0, 1.0], id: \.self) { side in
                        Capsule().fill(fill)
                            .frame(width: eye.width * k, height: eye.height * k)
                            .scaleEffect(x: 1, y: working ? 0.46 : now.blink)
                            .offset(x: working ? side * 2.2 * k : 0)
                            .opacity(working ? 0 : 1)
                            .position(x: (50 + side * (eye.gap + eye.width) / 2) * k, y: eye.centre * k)
                    }
                    dots(eye, fill: fill, k: k, pose: now)
                        .scaleEffect(working ? 1 : 0.6, anchor: UnitPoint(x: 0.5, y: eye.centre / 100))
                        .opacity(working ? 1 : 0)
                }
                .animation(.easeInOut(duration: 0.3), value: working)
                .offset(x: now.glance * k)
            }
            .scaleEffect(now.breathe)
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }

    /// The eyes as a typing indicator: three dots a little wider than an eye, the outer two just past where the eyes were.
    private func dots(_ eye: Eye, fill: AnyShapeStyle, k: CGFloat, pose: Pose) -> some View {
        let side: CGFloat = 2 * eye.width * 0.54 * k
        let step: CGFloat = (eye.gap + eye.width) / 2 + eye.width / 4
        return ZStack {
            ForEach(0..<3, id: \.self) { i in
                let x: CGFloat = (50 + CGFloat(i - 1) * step) * k
                let lift = CGFloat(pose.dots[i].lift) * k
                let y: CGFloat = eye.centre * k
                Circle().fill(fill)
                    .frame(width: side, height: side)
                    .offset(y: lift)
                    .opacity(pose.dots[i].opacity)
                    .position(x: x, y: y)
            }
        }
    }

    /// A glossy face's eyes are dark in the dark theme, and light in the light one
    /// bar on white and yellow; a flat one's are dark, light in the light theme
    /// bar on yellow, as the desktop's `bf-ink`.
    private func eyeFill(_ name: String?, gloss: Bool, dark: Bool) -> AnyShapeStyle {
        let light = AnyShapeStyle(LinearGradient(colors: [.white.opacity(0.95), .white.opacity(0.72)], startPoint: .top, endPoint: .bottom))
        if gloss { return dark || name == "white" || name == "yellow" ? AnyShapeStyle(Self.hex(0x1D2440)) : light }
        return !dark && name != "yellow" ? AnyShapeStyle(Color.white.opacity(0.92)) : AnyShapeStyle(Self.hex(0x202020))
    }

    private func paintBody(_ ctx: GraphicsContext, _ path: Path, _ face: BotAvatar, k: CGFloat, dark: Bool) {
        guard finish == .gradient else {
            // Flat white turns black on a light sheet, and keeps a hairline on a dark one.
            let white = face.named?.name == "white"
            if white && dark { ctx.stroke(path, with: .color(.black.opacity(0.14)), lineWidth: 2 * k) }
            ctx.fill(path, with: .color(white && !dark ? Self.hex(0x1F1F1F) : Self.bodyLab(face).color))
            return
        }
        let stops = Self.stops(face, dark: dark)
        var clipped = ctx
        clipped.clip(to: path)
        // `objectBoundingBox`: the gradient's circle is stretched over the body's own bounds.
        let box = path.boundingRect
        var g = clipped
        g.translateBy(x: box.minX, y: box.minY)
        g.scaleBy(x: box.width, y: box.height)
        g.fill(Path(CGRect(x: 0, y: 0, width: 1, height: 1)),
               with: .radialGradient(Gradient(stops: [.init(color: stops[0], location: 0), .init(color: stops[1], location: 0.55),
                                                      .init(color: stops[2], location: 1)]),
                                     center: CGPoint(x: 0.32, y: 0.22), startRadius: 0, endRadius: 0.95))
        var rim = clipped
        rim.opacity = 0.53
        rim.addFilter(.blur(radius: 3 * k))
        rim.stroke(path, with: .color(stops[3]), lineWidth: 9 * k)
    }

    /// A glossy body's stops, top left first, then its edge glow. White shades to a
    /// pearly grey, deeper on a dark sheet, where its pale tints read as plain white.
    static func stops(_ face: BotAvatar, dark: Bool) -> [Color] {
        if face.named?.name == "white" {
            return dark ? [.white, hex(0xD4D7E7), hex(0x8589A8), hex(0xB295B2)] : [.white, hex(0xE5E7F2), hex(0xACB0CC), hex(0xE5CDE3)]
        }
        let base = bodyLab(face)
        let light = base.mix(.white, 0.34)
        return [light.color, base.color, base.mix(.black, 0.22).color, light.mix(.white, 0.3).color]
    }

    /// The palette's fill, or near its lightness for a bare hue: `bodyColour`.
    private static func bodyLab(_ face: BotAvatar) -> Lab {
        if let c = face.named { return Lab(hex: c.fill) }
        let h = face.hue * .pi / 180
        return Lab(l: 0.68, a: 0.15 * cos(h), b: 0.15 * sin(h))
    }

    static func hex(_ v: UInt32) -> Color {
        Color(red: Double(v >> 16 & 0xFF) / 255, green: Double(v >> 8 & 0xFF) / 255, blue: Double(v & 0xFF) / 255)
    }
}

// MARK: Motion

extension BotFace {
    struct Pose {
        var breathe = 1.0, glance = 0.0, blink = 1.0
        var dots: [(lift: Double, opacity: Double)] = Array(repeating: (0, 0.7), count: 3)
        static let rest = Pose()
    }

    /// BotFace.css's keyframes at time `t`. Pace runs alive from half speed through
    /// Grok Bot's own (5s breath, 2s blink) to double, its reach 0.6 to 1.4 of his;
    /// working is his speed at half reach. Row sizes move at 0.4 of the reach.
    private func pose(at t: Double) -> Pose {
        let amp = size <= 20 ? 0.4 : 1
        let working = state == .working
        let speed = working ? 1 : pow(2, 2 * (pace - 0.5))
        let reach = (working ? 0.5 : 0.6 + 0.8 * pace) * amp
        // Faces side by side must not breathe and blink in step.
        let t = t + Double(Self.hashSeed(seed) % 5000) / 1000
        let cycle = (t / (5 / speed)).truncatingRemainder(dividingBy: 1)
        let peak = 1 + 0.075 * reach
        var p = Pose()
        p.breathe = Self.frames(cycle, [(0, 1), (0.15, 1), (0.42, peak), (0.5, peak), (0.77, 1), (1, 1)])
        p.glance = Self.frames(cycle, [(0, 0), (0.3, 0), (0.38, -6 * reach), (0.55, -6 * reach), (0.62, 4 * reach), (0.72, 4 * reach), (0.82, 0), (1, 0)])
        p.blink = Self.frames((t / (2 / speed)).truncatingRemainder(dividingBy: 1), [(0, 1), (0.4, 1), (0.455, 0.12), (0.47, 0.12), (0.545, 1), (1, 1)])
        // Only a working face shows its dots; an idle one's moved unseen (#2142).
        for i in 0..<3 where working {
            // A chat app's "typing…": 1.2s a round, each 0.15s behind the last.
            let d = ((t - 0.15 * Double(i)) / 1.2).truncatingRemainder(dividingBy: 1)
            let d1 = d < 0 ? d + 1 : d
            p.dots[i] = (Self.frames(d1, [(0, 0), (0.3, -4), (0.6, 0), (1, 0)]), Self.frames(d1, [(0, 0.7), (0.3, 1), (0.6, 0.7), (1, 0.7)]))
        }
        return p
    }

    /// A keyframe track at `p` (0–1), eased in and out between frames.
    private static func frames(_ p: Double, _ keys: [(Double, Double)]) -> Double {
        guard let i = keys.firstIndex(where: { $0.0 >= p }), i > 0 else { return keys[0].1 }
        let (a, b) = (keys[i - 1], keys[i])
        let x = (p - a.0) / (b.0 - a.0)
        return a.1 + (b.1 - a.1) * x * x * (3 - 2 * x)
    }

    private static func hashSeed(_ seed: String) -> UInt32 {
        seed.utf16.reduce(UInt32(0)) { $0 &* 31 &+ UInt32($1) }
    }
}

// MARK: Colour

/// OKLab, which the desktop mixes its gradient stops in (`color-mix(in oklab, …)`).
private struct Lab {
    var l: Double, a: Double, b: Double

    static let white = Lab(hex: 0xFFFFFF)
    static let black = Lab(l: 0, a: 0, b: 0)

    init(l: Double, a: Double, b: Double) { (self.l, self.a, self.b) = (l, a, b) }

    init(hex: UInt32) {
        func lin(_ c: UInt32) -> Double {
            let v = Double(c & 0xFF) / 255
            return v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4)
        }
        let (r, g, bl) = (lin(hex >> 16), lin(hex >> 8), lin(hex))
        let l_ = cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * bl)
        let m_ = cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * bl)
        let s_ = cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * bl)
        l = 0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_
        a = 1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_
        b = 0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_
    }

    /// `other` mixed in by `share`, 0–1.
    func mix(_ other: Lab, _ share: Double) -> Lab {
        Lab(l: l + (other.l - l) * share, a: a + (other.a - a) * share, b: b + (other.b - b) * share)
    }

    var color: Color {
        let l_ = pow(l + 0.3963377774 * a + 0.2158037573 * b, 3)
        let m_ = pow(l - 0.1055613458 * a - 0.0638541728 * b, 3)
        let s_ = pow(l - 0.0894841775 * a - 1.2914855480 * b, 3)
        let clamp = { (v: Double) in max(0, min(1, v)) }
        // Linear sRGB; the .sRGBLinear space applies the transfer curve itself.
        return Color(.sRGBLinear,
                     red: clamp(4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_),
                     green: clamp(-1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_),
                     blue: clamp(-0.0041960863 * l_ - 0.7034186147 * m_ + 1.7076147010 * s_))
    }
}

// MARK: Shapes

extension BotFace {
    struct Eye { let width: Double, height: Double, gap: Double, centre: Double }

    /// `botShapes.ts`'s `EYES`, copied as it is.
    static let eyes: [String: Eye] = [
        "round": Eye(width: 12, height: 26.1, gap: 15.5, centre: 50.2),
        "boxy": Eye(width: 12, height: 26.1, gap: 15.5, centre: 50.2),
        "capsule": Eye(width: 10.8, height: 23.5, gap: 14, centre: 51),
        "nub": Eye(width: 8.6, height: 18.8, gap: 11.2, centre: 50),
        "cloud": Eye(width: 10.8, height: 23.5, gap: 14, centre: 52.4),
        "hexagon": Eye(width: 10.1, height: 21.9, gap: 13.1, centre: 56.4),
        "triangle": Eye(width: 9.6, height: 20.9, gap: 12.4, centre: 58.2),
        "clover": Eye(width: 10.5, height: 23, gap: 13.7, centre: 49.1),
        "ghost": Eye(width: 10.8, height: 23.5, gap: 14, centre: 46),
        "brain": Eye(width: 10.1, height: 21.9, gap: 13.1, centre: 46.3),
    ]

    static let paths: [String: Path] = shapePaths.mapValues(path)

    /// Absolute M, L, H, V, C, A and Z: all `botShapes.ts` writes. Its arcs are
    /// circles, so `ry` and the rotation are read past.
    static func path(_ d: String) -> Path {
        let tokens = d.matches(of: #/[A-Za-z]|-?(?:\d+\.?\d*|\.\d+)/#).map { String($0.output) }
        var p = Path()
        var i = 0
        var cmd = "M"
        var at = CGPoint.zero
        func num() -> CGFloat {
            defer { i += 1 }
            return i < tokens.count ? CGFloat(Double(tokens[i]) ?? 0) : 0
        }
        func point() -> CGPoint { CGPoint(x: num(), y: num()) }
        while i < tokens.count {
            if tokens[i].first!.isLetter {
                cmd = tokens[i]
                i += 1
                if cmd == "Z" { p.closeSubpath(); continue }
            }
            switch cmd {
            case "M": at = point(); p.move(to: at); cmd = "L"
            case "L": at = point(); p.addLine(to: at)
            case "H": at.x = num(); p.addLine(to: at)
            case "V": at.y = num(); p.addLine(to: at)
            case "C":
                let (c1, c2, q) = (point(), point(), point())
                p.addCurve(to: q, control1: c1, control2: c2)
                at = q
            case "A":
                let r = num()
                i += 2
                let (large, sweep, to) = (num() != 0, num() != 0, point())
                // SVG's endpoint-to-centre conversion (F.6.5), for a circle.
                let (hx, hy) = ((at.x - to.x) / 2, (at.y - to.y) / 2)
                let k = (large != sweep ? 1 : -1) * sqrt(max(0, (r * r - hx * hx - hy * hy) / (hx * hx + hy * hy)))
                let c = CGPoint(x: k * hy + (at.x + to.x) / 2, y: -k * hx + (at.y + to.y) / 2)
                let radius = max(r, hypot(hx, hy))
                p.addArc(center: c, radius: radius, startAngle: .radians(atan2(at.y - c.y, at.x - c.x)),
                         endAngle: .radians(atan2(to.y - c.y, to.x - c.x)), clockwise: !sweep)
                at = to
            default: i += 1
            }
        }
        return p
    }

    /// `botShapes.ts`'s `SHAPE_PATHS`, copied as it is: every body in a 100-unit box.
    static let shapePaths: [String: String] = [
        "round": "M50 4A46 46 0 1 1 50 96A46 46 0 1 1 50 4Z",
        "boxy": "M26 8.6H74A17.4 17.4 0 0 1 91.4 26V74A17.4 17.4 0 0 1 74 91.4H26A17.4 17.4 0 0 1 8.6 74V26A17.4 17.4 0 0 1 26 8.6Z",
        "capsule": "M33.6 20.4H66.4A29.6 29.6 0 0 1 66.4 79.6H33.6A29.6 29.6 0 0 1 33.6 20.4Z",
        "nub": "M96 50C96 51.3 95.7 52.7 95.2 54C94.7 55.2 93.8 56.4 92.8 57.5C91.8 58.6 90.5 59.6 89.3 60.5C88 61.4 86.6 62.2 85.2 62.8C83.9 63.5 82.5 64 81.2 64.5C79.9 65 78.6 65.5 77.4 65.8C76.2 66.2 75 66.5 73.9 66.8C72.9 67 71.8 67.3 70.9 67.5C69.9 67.8 68.8 67.7 68.2 68.2C67.7 68.8 67.8 69.9 67.5 70.9C67.3 71.8 67 72.9 66.8 73.9C66.5 75 66.2 76.2 65.8 77.4C65.5 78.6 65 79.9 64.5 81.2C64 82.5 63.5 83.9 62.8 85.2C62.2 86.6 61.4 88 60.5 89.3C59.6 90.5 58.6 91.8 57.5 92.8C56.4 93.8 55.2 94.7 54 95.2C52.7 95.7 51.3 96 50 96C48.7 96 47.3 95.7 46 95.2C44.8 94.7 43.6 93.8 42.5 92.8C41.4 91.8 40.4 90.5 39.5 89.3C38.6 88 37.8 86.6 37.2 85.2C36.5 83.9 36 82.5 35.5 81.2C35 79.9 34.5 78.6 34.2 77.4C33.8 76.2 33.5 75 33.2 73.9C33 72.9 32.7 71.8 32.5 70.9C32.2 69.9 32.3 68.8 31.8 68.2C31.2 67.7 30.1 67.8 29.1 67.5C28.2 67.3 27.1 67 26.1 66.8C25 66.5 23.8 66.2 22.6 65.8C21.4 65.5 20.1 65 18.8 64.5C17.5 64 16.1 63.5 14.8 62.8C13.4 62.2 12 61.4 10.7 60.5C9.5 59.6 8.2 58.6 7.2 57.5C6.2 56.4 5.3 55.2 4.8 54C4.3 52.7 4 51.3 4 50C4 48.7 4.3 47.3 4.8 46C5.3 44.8 6.2 43.6 7.2 42.5C8.2 41.4 9.5 40.4 10.7 39.5C12 38.6 13.4 37.8 14.8 37.2C16.1 36.5 17.5 36 18.8 35.5C20.1 35 21.4 34.5 22.6 34.2C23.8 33.8 25 33.5 26.1 33.2C27.1 33 28.2 32.7 29.1 32.5C30.1 32.2 31.2 32.3 31.8 31.8C32.3 31.2 32.2 30.1 32.5 29.1C32.7 28.2 33 27.1 33.2 26.1C33.5 25 33.8 23.8 34.2 22.6C34.5 21.4 35 20.1 35.5 18.8C36 17.5 36.5 16.1 37.2 14.8C37.8 13.4 38.6 12 39.5 10.7C40.4 9.5 41.4 8.2 42.5 7.2C43.6 6.2 44.8 5.3 46 4.8C47.3 4.3 48.7 4 50 4C51.3 4 52.7 4.3 54 4.8C55.2 5.3 56.4 6.2 57.5 7.2C58.6 8.2 59.6 9.5 60.5 10.7C61.4 12 62.2 13.4 62.8 14.8C63.5 16.1 64 17.5 64.5 18.8C65 20.1 65.5 21.4 65.8 22.6C66.2 23.8 66.5 25 66.8 26.1C67 27.1 67.3 28.2 67.5 29.1C67.8 30.1 67.7 31.2 68.2 31.8C68.8 32.3 69.9 32.2 70.9 32.5C71.8 32.7 72.9 33 73.9 33.2C75 33.5 76.2 33.8 77.4 34.2C78.6 34.5 79.9 35 81.2 35.5C82.5 36 83.9 36.5 85.2 37.2C86.6 37.8 88 38.6 89.3 39.5C90.5 40.4 91.8 41.4 92.8 42.5C93.8 43.6 94.7 44.8 95.2 46C95.7 47.3 96 48.7 96 50Z",
        "cloud": "M94.4 50.6C94.9 51.9 95.3 53.3 95.6 54.6C95.9 56 96 57.4 96 58.7C96 60.1 95.7 61.5 95.5 62.8C95.2 64.1 94.9 65.5 94.3 66.8C93.8 68 93.1 69.2 92.3 70.4C91.6 71.5 90.7 72.6 89.7 73.6C88.8 74.6 87.7 75.5 86.6 76.2C85.4 77 84.2 77.7 83 78.3C81.7 78.8 80.3 79.3 78.9 79.6C77.6 79.9 76.2 80.1 74.8 80.2C73.3 80.2 71.7 79.8 70.3 79.7C69 79.5 67.7 79.2 66.7 79.5C65.7 79.8 65.1 80.7 64.3 81.3C63.5 81.9 62.6 82.5 61.8 82.9C60.9 83.4 59.9 83.8 59 84.2C58.1 84.6 57.1 84.9 56.1 85.2C55.1 85.5 54.1 85.7 53.1 85.8C52.1 85.9 51 86 50 86C49 86 47.9 85.9 46.9 85.8C45.9 85.7 44.9 85.5 43.9 85.2C42.9 84.9 41.9 84.6 41 84.2C40.1 83.8 39.1 83.4 38.2 82.9C37.4 82.5 36.5 81.9 35.7 81.3C34.9 80.7 34.3 79.8 33.3 79.5C32.3 79.2 31 79.5 29.7 79.7C28.3 79.8 26.7 80.2 25.2 80.2C23.8 80.1 22.4 79.9 21.1 79.6C19.7 79.3 18.3 78.8 17 78.3C15.8 77.7 14.6 77 13.4 76.2C12.3 75.5 11.2 74.6 10.3 73.6C9.3 72.6 8.4 71.5 7.7 70.4C6.9 69.2 6.2 68 5.7 66.8C5.1 65.5 4.8 64.1 4.5 62.8C4.3 61.5 4 60.1 4 58.7C4 57.4 4.1 56 4.4 54.6C4.7 53.3 5.1 51.9 5.6 50.6C6.1 49.3 6.7 48.1 7.4 46.9C8.2 45.7 9.1 44.6 10.1 43.6C11 42.6 12.3 41.7 13.1 40.8C14 39.8 14.6 38.9 15 37.9C15.3 36.8 15.2 35.6 15.4 34.5C15.6 33.4 15.8 32.2 16.1 31C16.4 29.9 16.8 28.8 17.3 27.8C17.8 26.7 18.4 25.7 19.1 24.7C19.8 23.7 20.5 22.8 21.3 21.9C22.1 21.1 23 20.2 23.9 19.5C24.8 18.8 25.9 18.2 26.9 17.7C28 17.1 29 16.6 30.1 16.2C31.2 15.8 32.3 15.4 33.5 15.2C34.6 15 35.8 15 37 14.9C38.2 14.9 39.3 15.1 40.5 15C41.6 15 42.6 15 43.7 14.8C44.7 14.7 45.8 14.4 46.8 14.3C47.9 14.1 48.9 14.1 50 14.1C51.1 14.1 52.1 14.1 53.2 14.3C54.2 14.4 55.3 14.7 56.3 14.8C57.4 15 58.4 15 59.5 15C60.7 15.1 61.8 14.9 63 14.9C64.2 15 65.4 15 66.5 15.2C67.7 15.4 68.8 15.8 69.9 16.2C71 16.6 72 17.1 73.1 17.7C74.1 18.2 75.2 18.8 76.1 19.5C77 20.2 77.9 21.1 78.7 21.9C79.5 22.8 80.2 23.7 80.9 24.7C81.6 25.7 82.2 26.7 82.7 27.8C83.2 28.8 83.6 29.9 83.9 31C84.2 32.2 84.4 33.4 84.6 34.5C84.8 35.6 84.7 36.8 85 37.9C85.4 38.9 86 39.8 86.9 40.8C87.7 41.7 89 42.6 89.9 43.6C90.9 44.6 91.8 45.7 92.6 46.9C93.3 48.1 93.9 49.3 94.4 50.6Z",
        "hexagon": "M84.6 50C84.6 51.1 86.8 52.1 87.8 53.3C88.7 54.5 89.7 55.8 90.4 57.1C91 58.4 91.5 59.8 91.8 61.2C92.1 62.6 92.1 64 92.1 65.3C92 66.7 91.8 68 91.4 69.3C91.1 70.6 90.5 71.8 89.8 73C89.2 74.2 88.4 75.3 87.5 76.2C86.5 77.2 85.5 78.1 84.3 78.8C83.2 79.5 81.9 80.1 80.6 80.6C79.3 81 77.8 81.3 76.4 81.4C74.9 81.5 73.3 81.3 71.8 81.1C70.2 80.8 68.3 79.4 67.3 80C66.4 80.5 66.6 82.9 66 84.4C65.5 85.8 64.8 87.3 64 88.5C63.2 89.8 62.2 90.8 61.2 91.8C60.2 92.7 59 93.5 57.8 94.1C56.6 94.7 55.3 95.2 54 95.6C52.7 95.9 51.3 96 50 96C48.7 96 47.3 95.9 46 95.6C44.7 95.2 43.4 94.7 42.2 94.1C41 93.5 39.8 92.7 38.8 91.8C37.8 90.8 36.8 89.8 36 88.5C35.2 87.3 34.5 85.8 34 84.4C33.4 82.9 33.6 80.5 32.7 80C31.7 79.4 29.8 80.8 28.2 81.1C26.7 81.3 25.1 81.5 23.6 81.4C22.2 81.3 20.7 81 19.4 80.6C18.1 80.1 16.8 79.5 15.7 78.8C14.5 78.1 13.5 77.2 12.5 76.2C11.6 75.3 10.8 74.2 10.2 73C9.5 71.8 8.9 70.6 8.6 69.3C8.2 68 8 66.7 7.9 65.3C7.9 64 7.9 62.6 8.2 61.2C8.5 59.8 9 58.4 9.6 57.1C10.3 55.8 11.3 54.5 12.2 53.3C13.2 52.1 15.4 51.1 15.4 50C15.4 48.9 13.2 47.9 12.2 46.7C11.3 45.5 10.3 44.2 9.6 42.9C9 41.6 8.5 40.2 8.2 38.8C7.9 37.4 7.9 36 7.9 34.7C8 33.3 8.2 32 8.6 30.7C8.9 29.4 9.5 28.2 10.2 27C10.8 25.8 11.6 24.7 12.5 23.8C13.5 22.8 14.5 21.9 15.7 21.2C16.8 20.5 18.1 19.9 19.4 19.4C20.7 19 22.2 18.7 23.6 18.6C25.1 18.5 26.7 18.7 28.2 18.9C29.8 19.2 31.7 20.6 32.7 20C33.6 19.5 33.4 17.1 34 15.6C34.5 14.2 35.2 12.7 36 11.5C36.8 10.2 37.8 9.2 38.8 8.2C39.8 7.3 41 6.5 42.2 5.9C43.4 5.3 44.7 4.8 46 4.4C47.3 4.1 48.7 4 50 4C51.3 4 52.7 4.1 54 4.4C55.3 4.8 56.6 5.3 57.8 5.9C59 6.5 60.2 7.3 61.2 8.2C62.2 9.2 63.2 10.2 64 11.5C64.8 12.7 65.5 14.2 66 15.6C66.6 17.1 66.4 19.5 67.3 20C68.3 20.6 70.2 19.2 71.8 18.9C73.3 18.7 74.9 18.5 76.4 18.6C77.8 18.7 79.3 19 80.6 19.4C81.9 19.9 83.2 20.5 84.3 21.2C85.5 21.9 86.5 22.8 87.5 23.8C88.4 24.7 89.2 25.8 89.8 27C90.5 28.2 91.1 29.4 91.4 30.7C91.8 32 92 33.3 92.1 34.7C92.1 36 92.1 37.4 91.8 38.8C91.5 40.2 91 41.6 90.4 42.9C89.7 44.2 88.7 45.5 87.8 46.7C86.8 47.9 84.6 48.9 84.6 50Z",
        "triangle": "M87.8 58.5C88.5 59.8 89.4 61.2 90.2 62.7C91.1 64.2 92.1 65.9 93 67.6C93.8 69.4 94.6 71.3 95.1 73.2C95.6 75 96.1 77.2 96 79C95.9 80.8 95.3 82.7 94.3 84.1C93.3 85.5 91.6 86.6 89.9 87.5C88.2 88.3 86.1 88.8 84.1 89.2C82.2 89.6 80.1 89.7 78.2 89.8C76.3 89.9 74.4 89.8 72.8 89.8C71.1 89.8 69.5 89.8 68.1 89.8C66.6 89.8 65.3 89.8 63.9 89.8C62.6 89.8 61.4 89.8 60.2 89.8C59 89.8 57.8 89.8 56.7 89.8C55.5 89.8 54.4 89.8 53.3 89.8C52.2 89.8 51.1 89.8 50 89.8C48.9 89.8 47.8 89.8 46.7 89.8C45.6 89.8 44.5 89.8 43.3 89.8C42.2 89.8 41 89.8 39.8 89.8C38.6 89.8 37.4 89.8 36.1 89.8C34.7 89.8 33.4 89.8 31.9 89.8C30.5 89.8 28.9 89.8 27.2 89.8C25.6 89.8 23.7 89.9 21.8 89.8C19.9 89.7 17.8 89.6 15.9 89.2C13.9 88.8 11.8 88.3 10.1 87.5C8.4 86.6 6.7 85.5 5.7 84.1C4.7 82.7 4.1 80.8 4 79C3.9 77.2 4.4 75 4.9 73.2C5.4 71.3 6.2 69.4 7 67.6C7.9 65.9 8.9 64.2 9.8 62.7C10.6 61.2 11.5 59.8 12.2 58.5C13 57.2 13.7 55.9 14.4 54.8C15.1 53.6 15.7 52.4 16.4 51.3C17 50.2 17.6 49.2 18.2 48.2C18.8 47.1 19.4 46.1 20 45.1C20.5 44.1 21.1 43.1 21.6 42.1C22.2 41.1 22.8 40.2 23.4 39.2C24 38.2 24.6 37.2 25.2 36.1C25.7 35.1 26.3 34 27 32.9C27.6 31.8 28.3 30.7 29 29.5C29.7 28.3 30.3 27.1 31.1 25.8C31.9 24.5 32.7 23.2 33.7 21.9C34.6 20.5 35.6 19.1 36.8 17.8C37.9 16.5 39.2 15.1 40.6 14C41.9 13 43.5 12 45 11.3C46.6 10.7 48.3 10.2 50 10.2C51.7 10.2 53.4 10.7 55 11.3C56.5 12 58.1 13 59.4 14C60.8 15.1 62.1 16.5 63.2 17.8C64.4 19.1 65.4 20.5 66.3 21.9C67.3 23.2 68.1 24.5 68.9 25.8C69.7 27.1 70.3 28.3 71 29.5C71.7 30.7 72.4 31.8 73 32.9C73.7 34 74.3 35.1 74.8 36.1C75.4 37.2 76 38.2 76.6 39.2C77.2 40.2 77.8 41.1 78.4 42.1C78.9 43.1 79.5 44.1 80 45.1C80.6 46.1 81.2 47.1 81.8 48.2C82.4 49.2 83 50.2 83.6 51.3C84.3 52.4 84.9 53.6 85.6 54.8C86.3 55.9 87 57.2 87.8 58.5Z",
        "clover": "M89.6 50C89.6 51.2 91.2 52.4 91.9 53.7C92.6 55 93.4 56.3 93.9 57.7C94.5 59.2 95 60.6 95.3 62.1C95.7 63.6 95.9 65.2 96 66.7C96.1 68.3 96 69.8 95.8 71.4C95.6 72.9 95.3 74.4 94.9 75.9C94.5 77.4 93.9 78.9 93.3 80.3C92.6 81.7 91.8 83 90.8 84.3C89.9 85.5 88.8 86.6 87.7 87.7C86.6 88.8 85.5 89.9 84.3 90.8C83 91.8 81.7 92.6 80.3 93.3C78.9 93.9 77.4 94.5 75.9 94.9C74.4 95.3 72.9 95.6 71.4 95.8C69.8 96 68.3 96.1 66.7 96C65.2 95.9 63.6 95.7 62.1 95.3C60.6 95 59.2 94.5 57.7 93.9C56.3 93.4 55 92.6 53.7 91.9C52.4 91.2 51.2 89.6 50 89.6C48.8 89.6 47.6 91.2 46.3 91.9C45 92.6 43.7 93.4 42.3 93.9C40.8 94.5 39.4 95 37.9 95.3C36.4 95.7 34.8 95.9 33.3 96C31.7 96.1 30.2 96 28.6 95.8C27.1 95.6 25.6 95.3 24.1 94.9C22.6 94.5 21.1 93.9 19.7 93.3C18.3 92.6 17 91.8 15.7 90.8C14.5 89.9 13.4 88.8 12.3 87.7C11.2 86.6 10.1 85.5 9.2 84.3C8.2 83 7.4 81.7 6.7 80.3C6.1 78.9 5.5 77.4 5.1 75.9C4.7 74.4 4.4 72.9 4.2 71.4C4 69.8 3.9 68.3 4 66.7C4.1 65.2 4.3 63.6 4.7 62.1C5 60.6 5.5 59.2 6.1 57.7C6.6 56.3 7.4 55 8.1 53.7C8.8 52.4 10.4 51.2 10.4 50C10.4 48.8 8.8 47.6 8.1 46.3C7.4 45 6.6 43.7 6.1 42.3C5.5 40.8 5 39.4 4.7 37.9C4.3 36.4 4.1 34.8 4 33.3C3.9 31.7 4 30.2 4.2 28.6C4.4 27.1 4.7 25.6 5.1 24.1C5.5 22.6 6.1 21.1 6.7 19.7C7.4 18.3 8.2 17 9.2 15.7C10.1 14.5 11.2 13.4 12.3 12.3C13.4 11.2 14.5 10.1 15.7 9.2C17 8.2 18.3 7.4 19.7 6.7C21.1 6.1 22.6 5.5 24.1 5.1C25.6 4.7 27.1 4.4 28.6 4.2C30.2 4 31.7 3.9 33.3 4C34.8 4.1 36.4 4.3 37.9 4.7C39.4 5 40.8 5.5 42.3 6.1C43.7 6.6 45 7.4 46.3 8.1C47.6 8.8 48.8 10.4 50 10.4C51.2 10.4 52.4 8.8 53.7 8.1C55 7.4 56.3 6.6 57.7 6.1C59.2 5.5 60.6 5 62.1 4.7C63.6 4.3 65.2 4.1 66.7 4C68.3 3.9 69.8 4 71.4 4.2C72.9 4.4 74.4 4.7 75.9 5.1C77.4 5.5 78.9 6.1 80.3 6.7C81.7 7.4 83 8.2 84.3 9.2C85.5 10.1 86.6 11.2 87.7 12.3C88.8 13.4 89.9 14.5 90.8 15.7C91.8 17 92.6 18.3 93.3 19.7C93.9 21.1 94.5 22.6 94.9 24.1C95.3 25.6 95.6 27.1 95.8 28.6C96 30.2 96.1 31.7 96 33.3C95.9 34.8 95.7 36.4 95.3 37.9C95 39.4 94.5 40.8 93.9 42.3C93.4 43.7 92.6 45 91.9 46.3C91.2 47.6 89.6 48.8 89.6 50Z",
        "ghost": "M11.4 85.8V42.6A38.6 38.6 0 0 1 88.6 42.6V85.8A10.2 10.2 0 0 1 68.2 85.8A4 4 0 0 0 60.2 85.8A10.2 10.2 0 0 1 39.8 85.8A4 4 0 0 0 31.8 85.8A10.2 10.2 0 0 1 11.4 85.8Z",
        "brain": "M93.4 49.4C93.3 50.2 93.9 51 94.1 51.7C94.2 52.5 94.4 53.3 94.4 54.1C94.4 54.9 94.4 55.7 94.3 56.5C94.2 57.2 93.9 58 93.7 58.7C93.4 59.5 93.1 60.2 92.6 60.9C92.2 61.5 91.6 62.2 91 62.7C90.3 63.3 89.7 63.9 88.9 64.4C88.1 64.9 87.2 65.3 86.2 65.6C85.2 65.9 83.5 65.8 82.7 66.1C81.9 66.5 81.8 67 81.4 67.6C81.1 68.1 81 68.8 80.7 69.4C80.5 70 80.1 70.5 79.8 71.1C79.4 71.6 79 72.1 78.6 72.6C78.1 73 77.6 73.4 77.1 73.8C76.6 74.2 76 74.5 75.4 74.8C74.8 75.1 74.2 75.4 73.5 75.6C72.9 75.8 72.2 75.9 71.5 76C70.8 76 70.1 76.1 69.3 76C68.6 75.9 67.7 75.8 66.9 75.5C66.1 75.2 65.2 74.7 64.4 74.3C63.6 74 62.5 72.9 62.1 73.2C61.7 73.6 62 75.1 62 76.5C62.1 77.9 62.4 80.1 62.3 81.5C62.3 83 62 84.4 61.7 85.3C61.3 86.2 60.6 86.5 60 86.9C59.5 87.3 58.8 87.6 58.1 87.7C57.5 87.7 56.7 87.7 56 87.5C55.3 87.3 54.6 87.5 53.9 86.4C53.1 85.2 52.3 81.7 51.6 80.6C51 79.5 50.5 79.9 50 79.7C49.5 79.6 48.9 79.7 48.4 79.6C47.9 79.6 47.4 79.5 46.9 79.3C46.3 79.2 45.8 79 45.3 78.8C44.9 78.6 44.4 78.4 43.9 78.1C43.5 77.8 43 77.4 42.6 77.1C42.2 76.7 41.8 76.3 41.4 75.9C41 75.5 40.7 75 40.4 74.6C40 74.1 39.8 73.4 39.5 73C39.2 72.6 39.1 71.9 38.4 72.1C37.8 72.3 36.5 73.8 35.6 74.3C34.7 74.9 33.9 75.2 33.1 75.5C32.3 75.8 31.4 75.9 30.7 76C29.9 76.1 29.2 76 28.5 76C27.8 75.9 27.1 75.8 26.5 75.6C25.8 75.4 25.2 75.1 24.6 74.8C24 74.5 23.4 74.2 22.9 73.8C22.4 73.4 21.9 73 21.4 72.6C21 72.1 20.6 71.6 20.2 71.1C19.9 70.5 19.5 70 19.3 69.4C19 68.8 18.9 68.1 18.6 67.6C18.2 67 18.1 66.5 17.3 66.1C16.5 65.8 14.8 65.9 13.8 65.6C12.8 65.3 11.9 64.9 11.1 64.4C10.3 63.9 9.7 63.3 9 62.7C8.4 62.2 7.8 61.5 7.4 60.9C6.9 60.2 6.6 59.5 6.3 58.7C6.1 58 5.8 57.2 5.7 56.5C5.6 55.7 5.6 54.9 5.6 54.1C5.6 53.3 5.8 52.5 5.9 51.7C6.1 51 6.7 50.2 6.6 49.4C6.5 48.7 5.7 47.9 5.4 47.1C5 46.3 4.7 45.5 4.5 44.7C4.2 43.8 4.1 43 4 42.2C4 41.3 4 40.5 4.1 39.7C4.2 38.9 4.3 38 4.5 37.3C4.8 36.5 5.2 35.7 5.6 35C6 34.3 6.5 33.6 7 32.9C7.5 32.3 8.1 31.7 8.8 31.1C9.5 30.6 10.3 30 11.1 29.6C12 29.2 13 28.9 13.9 28.6C14.8 28.3 16 28.2 16.6 27.7C17.1 27.2 17 26.3 17.2 25.6C17.5 24.9 17.7 24.2 18.1 23.6C18.4 23 18.9 22.4 19.3 21.8C19.8 21.2 20.2 20.6 20.7 20.1C21.2 19.6 21.8 19.2 22.4 18.8C23 18.4 23.7 18.1 24.4 17.8C25 17.5 25.8 17.2 26.5 17.1C27.2 16.9 28 16.7 28.7 16.7C29.5 16.6 30.3 16.6 31.1 16.7C31.9 16.8 32.8 17 33.6 17.3C34.4 17.5 35.4 18.1 36.2 18.4C37 18.7 37.8 19.4 38.4 19.2C39 19 39.2 17.9 39.6 17.4C40 16.8 40.5 16.3 41 15.8C41.5 15.3 42 14.9 42.6 14.5C43.1 14.1 43.7 13.8 44.3 13.6C44.9 13.3 45.5 13 46.1 12.8C46.8 12.6 47.4 12.5 48.1 12.4C48.7 12.3 49.4 12.3 50 12.3C50.6 12.3 51.3 12.3 51.9 12.4C52.6 12.5 53.2 12.6 53.9 12.8C54.5 13 55.1 13.3 55.7 13.6C56.3 13.8 56.9 14.1 57.4 14.5C58 14.9 58.5 15.3 59 15.8C59.5 16.3 60 16.8 60.4 17.4C60.8 17.9 61 19 61.6 19.2C62.2 19.4 63 18.7 63.8 18.4C64.6 18.1 65.6 17.5 66.4 17.3C67.2 17 68.1 16.8 68.9 16.7C69.7 16.6 70.5 16.6 71.3 16.7C72 16.7 72.8 16.9 73.5 17.1C74.2 17.2 75 17.5 75.6 17.8C76.3 18.1 77 18.4 77.6 18.8C78.2 19.2 78.8 19.6 79.3 20.1C79.8 20.6 80.2 21.2 80.7 21.8C81.1 22.4 81.6 23 81.9 23.6C82.3 24.2 82.5 24.9 82.8 25.6C83 26.3 82.9 27.2 83.4 27.7C84 28.2 85.2 28.3 86.1 28.6C87 28.9 88 29.2 88.9 29.6C89.7 30 90.5 30.6 91.2 31.1C91.9 31.7 92.5 32.3 93 32.9C93.5 33.6 94 34.3 94.4 35C94.8 35.7 95.2 36.5 95.5 37.3C95.7 38 95.8 38.9 95.9 39.7C96 40.5 96 41.3 96 42.2C95.9 43 95.8 43.8 95.5 44.7C95.3 45.5 95 46.3 94.6 47.1C94.3 47.9 93.5 48.7 93.4 49.4Z",
    ]
}
