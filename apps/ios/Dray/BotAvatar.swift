/// A bot's face: a shape name, hue degrees and, from #2034, a colour name,
/// which wins over the hue. The desktop's `botAvatar.ts`. Its own file so the
/// alert extension and the island can draw a face without the rest of the wire.
struct BotAvatar: Codable, Hashable {
    let shape: String
    let hue: Double
    var colour: String? = nil

    /// A colour in the picker: its name, the hue an older build draws it with, and its flat fill.
    struct Colour: Hashable {
        let name: String
        let label: String
        let hue: Double
        let fill: UInt32
    }

    /// Every shape a face can take, in picker order.
    static let shapes = ["round", "boxy", "capsule", "nub", "cloud", "hexagon", "triangle", "clover", "ghost", "brain"]

    /// Shapes no longer drawn, and the one a bot saved with them now takes.
    private static let retired = ["organic": "round", "sun": "nub"]

    static let colours = [
        Colour(name: "white", label: "White", hue: 250, fill: 0xFFFFFF),
        Colour(name: "brown", label: "Brown", hue: 50, fill: 0x996E42),
        Colour(name: "red", label: "Red", hue: 25, fill: 0xE84447),
        Colour(name: "orange", label: "Orange", hue: 50, fill: 0xE87031),
        Colour(name: "amber", label: "Amber", hue: 80, fill: 0xE9993A),
        Colour(name: "yellow", label: "Yellow", hue: 80, fill: 0xF8D648),
        Colour(name: "green", label: "Green", hue: 145, fill: 0x5AC078),
        Colour(name: "teal", label: "Teal", hue: 185, fill: 0x55B5A4),
        Colour(name: "blue", label: "Blue", hue: 250, fill: 0x3E82F4),
        Colour(name: "purple", label: "Purple", hue: 295, fill: 0x895DF3),
        Colour(name: "pink", label: "Pink", hue: 340, fill: 0xE74897),
        Colour(name: "grey", label: "Grey", hue: 250, fill: 0x777777),
    ]

    /// The colours a bare hue stands for: the eight a face could be before colour names.
    private static let byHue: Set = ["red", "orange", "amber", "green", "teal", "blue", "purple", "pink"]

    static let standard = BotAvatar(shape: "round", hue: 250, colour: "white")

    /// The shape drawn: its own, its heir's if retired, or round for a name this build cannot draw.
    var shapeName: String { Self.shapes.contains(shape) ? shape : Self.retired[shape] ?? "round" }

    /// Its colour by name, else the one its hue was picked as; none for a hue given in degrees.
    var named: Colour? {
        Self.colours.first { $0.name == colour } ?? Self.colours.first { Self.byHue.contains($0.name) && $0.hue == hue }
    }

    /// What picking `c` writes: its name, and its hue for older builds.
    func with(_ c: Colour) -> BotAvatar { BotAvatar(shape: shape, hue: c.hue, colour: c.name) }

    /// A face for something with no pick of its own, such as a bot's task: `seededAvatar`, hash for hash.
    static func seeded(_ seed: String) -> BotAvatar {
        var hash: UInt32 = 0
        for s in seed.unicodeScalars {
            // JS's `charCodeAt(0)` on a code point: its high surrogate past the BMP.
            let unit = s.value > 0xFFFF ? 0xD800 + ((s.value - 0x10000) >> 10) : s.value
            hash = hash &* 31 &+ unit
        }
        hash = (hash ^ (hash >> 16)) &* 0x45D9F3B
        hash ^= hash >> 16
        let c = colours[Int((hash >> 8) % UInt32(colours.count))]
        return BotAvatar(shape: shapes[Int(hash % UInt32(shapes.count))], hue: c.hue, colour: c.name)
    }
}
