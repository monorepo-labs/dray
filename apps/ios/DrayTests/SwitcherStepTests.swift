import XCTest
@testable import Dray

/// A released drag in the chat switcher moves one card when ordinary, more the further or faster it went (#2110).
final class SwitcherStepTests: XCTestCase {
    /// An iPhone's card travel: 393pt wide, cards 6% apart, scaled to 0.76.
    let pitch: CGFloat = 393 * 1.06 * 0.76

    private func steps(_ t: CGFloat, _ v: CGFloat) -> Int { Switcher.steps(translation: t, velocity: v, pitch: pitch) }

    func testNudgeStays() {
        XCTAssertEqual(steps(-40, -100), 0)
        XCTAssertEqual(steps(30, 200), 0)
    }

    func testOrdinarySwipeMovesOne() {
        XCTAssertEqual(steps(-120, -900), 1)
        XCTAssertEqual(steps(-180, -1400), 1)
        XCTAssertEqual(steps(-60, -1200), 1, "a short quick flick")
        XCTAssertEqual(steps(-150, -200), 1, "a slow drag past a quarter card")
        XCTAssertEqual(steps(140, 1000), -1, "back the other way")
    }

    func testHarderSwipeSkipsMore() {
        XCTAssertEqual(steps(-150, -2800), 2)
        XCTAssertEqual(steps(-150, -3800), 3)
        XCTAssertEqual(steps(-150, -5000), 5)
        XCTAssertEqual(steps(150, 3800), -3)
        // Further alone does it too: most of the screen, slowly.
        XCTAssertEqual(steps(-330, -200), 2)
        // Monotonic in both.
        var last = 0
        for v in stride(from: 0, through: 8000, by: 250) {
            let n = steps(-150, -CGFloat(v))
            XCTAssertGreaterThanOrEqual(n, last)
            last = n
        }
    }

    func testPulledBackStays() {
        XCTAssertEqual(steps(-200, 800), 0)
        XCTAssertEqual(steps(200, -800), 0)
    }

    func testFlickFromStartFollowsSpeed() {
        XCTAssertEqual(steps(20, -1500), 1, "a flick left that wobbled right first")
    }

    func testFollowResistsThenTracks() {
        XCTAssertEqual(Switcher.follow(0), 0)
        XCTAssertLessThan(Switcher.follow(10), 2, "barely moves at first")
        XCTAssertEqual(Switcher.follow(-200), -200 + 28, accuracy: 0.001)
        // Continuous at the ramp, and symmetric.
        XCTAssertEqual(Switcher.follow(56), 28, accuracy: 0.001)
        XCTAssertEqual(Switcher.follow(-30), -Switcher.follow(30))
    }

    func testBandNeverPassesSpan() {
        XCTAssertLessThan(Switcher.band(5000, 393), 393)
        XCTAssertLessThan(Switcher.band(100, 393), 100)
        XCTAssertEqual(Switcher.band(-100, 393), -Switcher.band(100, 393))
    }
}
