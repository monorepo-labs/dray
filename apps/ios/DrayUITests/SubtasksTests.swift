import XCTest

/// A bot's subtasks (#2158's port, #2175): they sit under their parent in the Tasks
/// sheet, with the orb while working and nothing otherwise, never reach Waiting on
/// you, and one on its parent's branch draws no PR of its own. The parent's chat
/// carries the Subtasks card, and the reader's long prompt stops at three lines.
/// Against `scripts/subtasks_seed.py`'s server behind its proxy, with a turn running
/// in "Fix the export API timeout" (`dray session send` a `sleep 240`):
///   TEST_RUNNER_DRAY_SUBTASKS_URL=ws://127.0.0.1:7461 TEST_RUNNER_DRAY_TOKEN=…
final class SubtasksTests: XCTestCase {
    private var env: [String: String] { ProcessInfo.processInfo.environment }

    func testNestedAndOffTheCard() throws {
        let app = try paired()
        app.staticTexts["Developer"].tap()
        XCTAssertTrue(app.staticTexts["Waiting on you"].waitForExistence(timeout: 20), "no Waiting on you card")
        XCTAssertTrue(row(app, "Build the export page").exists, "the parent is not on the card")
        XCTAssertFalse(row(app, "Test the export page").exists, "a subtask reached Waiting on you")
        snap(app, "1-card")

        app.buttons["Tasks"].tap()
        let tester = app.buttons.matching(identifier: "botTask").matching(NSPredicate(format: "label CONTAINS 'Test the export page'")).firstMatch
        XCTAssertTrue(tester.waitForExistence(timeout: 10), "no subtask row")
        // The parent's #1990 alone: the subtask on its branch shares it. One on its own branch keeps #1879.
        XCTAssertTrue(app.staticTexts["#1879"].waitForExistence(timeout: 10), "a subtask's own PR did not draw")
        XCTAssertEqual(app.staticTexts.matching(identifier: "#1990").count, 1, "a shared PR drew twice")
        XCTAssertFalse(app.buttons["Subtask of Build the export page"].exists, "the subtask still draws the asterisk")
        snap(app, "2-tasks")

        app.buttons.matching(identifier: "botTask").matching(NSPredicate(format: "label BEGINSWITH 'Build the export page'")).firstMatch.tap()
        XCTAssertTrue(app.staticTexts["Subtasks"].waitForExistence(timeout: 10), "the parent drew no Subtasks card")
        XCTAssertTrue(app.buttons["Show more"].firstMatch.waitForExistence(timeout: 10), "the long prompt is not clamped")
        snap(app, "3-clamped")
        app.buttons["Show more"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Show less"].waitForExistence(timeout: 3), "Show more did not open the prompt")
        snap(app, "4-opened")
    }

    private func row(_ app: XCUIApplication, _ title: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", title)).firstMatch
    }

    /// Pairs the server through a link, leaving the list up.
    private func paired() throws -> XCUIApplication {
        guard let url = env["DRAY_SUBTASKS_URL"], let token = env["DRAY_TOKEN"] else { throw XCTSkip("no server") }
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Test Mac")]
        let app = XCUIApplication()
        app.launchArguments = ["-servers", "", "-bot.dismissedStalls", ""]
        app.launch()
        app.open(link.url!)
        XCTAssertTrue(app.buttons["Add"].waitForExistence(timeout: 10), "the link opened no add sheet")
        app.buttons["Add"].tap()
        XCTAssertTrue(app.staticTexts["Developer"].waitForExistence(timeout: 15), "no bot row after pairing")
        return app
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
