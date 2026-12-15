import XCTest

/// Claude Code's guess at the next prompt (#1894) sits over the resting orb, led by a sparkle, and a
/// swipe left to right or a tap makes it the draft; in the keyboard's sheet it is the placeholder, and the sparkle key fills it in. Against a server
/// holding a Claude Code chat whose last turn left a suggestion, named by `DRAY_CHAT`, with the
/// microphone granted so the orb stays:
///   xcrun simctl privacy <udid> grant microphone com.yogesh.dray.ios
///   TEST_RUNNER_DRAY_URL=ws://127.0.0.1:… TEST_RUNNER_DRAY_TOKEN=… TEST_RUNNER_DRAY_CHAT=<title>
///   xcodebuild test -only-testing:DrayUITests/SuggestionTests
final class SuggestionTests: XCTestCase {
    func testTapTakesTheSuggestion() throws {
        let env = ProcessInfo.processInfo.environment
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"], let chat = env["DRAY_CHAT"] else {
            throw XCTSkip("set TEST_RUNNER_DRAY_URL, TEST_RUNNER_DRAY_TOKEN and TEST_RUNNER_DRAY_CHAT")
        }
        let app = XCUIApplication()
        app.launchArguments = ["-servers", "", "-dictation.server", ""]
        app.launch()
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Test server")]
        app.open(link.url!)
        let add = app.buttons["Add"]
        XCTAssertTrue(add.waitForExistence(timeout: 10), "the link opened no add sheet")
        add.tap()

        let row = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", chat)).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 20), "no row for \(chat)")
        row.tap()

        let ghost = app.buttons["suggestion"]
        XCTAssertTrue(ghost.waitForExistence(timeout: 20), "no suggestion over the orb")
        let words = ghost.label
        XCTAssertFalse(words.isEmpty)
        sleep(1)
        snap(app, "1-ghost-over-orb")

        let send = app.buttons.matching(NSPredicate(format: "label == 'Send' AND isEnabled == true")).firstMatch
        let from = ghost.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.5))
        from.press(forDuration: 0.05, thenDragTo: from.withOffset(CGVector(dx: 160, dy: 0)), withVelocity: .slow, thenHoldForDuration: 0)
        XCTAssertTrue(send.waitForExistence(timeout: 5), "the swipe made no draft to send")
        sleep(1)
        snap(app, "2-swipe-accepts")
        app.buttons["Cancel"].tap()
        app.buttons["Discard"].tap()
        XCTAssertTrue(ghost.waitForExistence(timeout: 5), "discarding the draft didn't bring the ghost back")

        ghost.tap()
        XCTAssertTrue(send.waitForExistence(timeout: 5), "the tap made no draft to send")
        XCTAssertTrue(app.descendants(matching: .any)[words].exists, "the bubble doesn't hold the suggestion")
        XCTAssertFalse(ghost.exists, "the ghost stayed over a draft")
        sleep(1)
        snap(app, "2b-tap-accepts")

        app.buttons["Cancel"].tap()
        app.buttons["Discard"].tap()
        XCTAssertTrue(ghost.waitForExistence(timeout: 5), "discarding the draft didn't bring the ghost back")

        app.buttons["Keyboard"].tap()
        let key = app.buttons["useSuggestion"]
        XCTAssertTrue(key.waitForExistence(timeout: 5), "no sparkle key in the sheet")
        sleep(1)
        snap(app, "3-sheet-ghost")
        key.tap()
        let editor = app.textViews.firstMatch
        XCTAssertEqual(editor.value as? String, words, "the key didn't fill the box")
        XCTAssertFalse(key.exists, "the key stayed over words")
        sleep(1)
        snap(app, "4-sheet-filled")
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
