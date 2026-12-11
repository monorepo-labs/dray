import XCTest
@testable import Dray

/// Faces pick and seed as the desktop's `botAvatar.ts` does (#2034).
final class BotFaceTests: XCTestCase {
    func testSeedsAsTheDesktop() {
        // node, on botAvatar.ts's seededAvatar.
        let want: [(String, String, String)] = [
            ("new-bot", "cloud", "purple"), ("5b2f0c1e-8d7a-4e43-9a10-0c8e2f1d3a77", "nub", "pink"),
            ("dray", "nub", "yellow"), ("a", "cloud", "red"), ("日本😀", "brain", "blue"),
        ]
        for (seed, shape, colour) in want {
            let face = BotAvatar.seeded(seed)
            XCTAssertEqual([face.shape, face.colour], [shape, colour], seed)
        }
    }

    func testOldPicksMapOn() {
        XCTAssertEqual(BotAvatar(shape: "organic", hue: 25).shapeName, "round")
        XCTAssertEqual(BotAvatar(shape: "sun", hue: 25).shapeName, "nub")
        XCTAssertEqual(BotAvatar(shape: "blob", hue: 25).shapeName, "round")
        XCTAssertEqual(BotAvatar(shape: "round", hue: 25).named?.name, "red")
        XCTAssertEqual(BotAvatar(shape: "round", hue: 250).named?.name, "blue")
        XCTAssertEqual(BotAvatar(shape: "round", hue: 250, colour: "grey").named?.name, "grey")
        XCTAssertNil(BotAvatar(shape: "round", hue: 30).named)
    }

    func testEveryShapeDraws() {
        for shape in BotAvatar.shapes {
            let box = BotFace.paths[shape]!.boundingRect
            XCTAssert(box.minX >= 3 && box.maxX <= 97 && box.width > 50, "\(shape) \(box)")
        }
    }
}
