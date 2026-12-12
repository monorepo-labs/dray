import XCTest

/// A bot's task that started subtasks (#2005's port): the Tasks sheet marks each subtask
/// with the asterisk, or the orb while it works, and spins one on the parent while a
/// subtask works; the mark opens the parent, whose chat carries the Subtasks card.
/// Against a live server holding a session "Tidy the docs" with a hidden working
/// subtask, and a bot "Builder" whose task "Ship the README" started
/// "Long check" (working) and "Quick check" (idle):
///   TEST_RUNNER_DRAY_SUBTASKS_URL=ws://127.0.0.1:47120 TEST_RUNNER_DRAY_TOKEN=2005…
final class SubtasksTests: XCTestCase {
    private var env: [String: String] { ProcessInfo.processInfo.environment }

    func testMarksAndCard() throws {
        let app = try paired()
        // A list row whose hidden subtask works spins the mark; it has no row to nest under it.
        XCTAssertTrue(app.staticTexts["Tidy the docs"].waitForExistence(timeout: 15), "no list row")
        XCTAssertTrue(app.descendants(matching: .any)["Subtasks working"].exists, "no spinner on the list row")
        snap(app, "0-list")

        app.staticTexts["Builder"].tap()
        XCTAssertTrue(app.buttons["Tasks"].waitForExistence(timeout: 15), "the bot's chat did not open")
        app.buttons["Tasks"].tap()
        XCTAssertTrue(app.buttons["Subtask of Ship the README"].firstMatch.waitForExistence(timeout: 10), "no subtask mark")
        XCTAssertTrue(app.descendants(matching: .any)["Subtasks working"].exists, "no spinner on the parent")
        snap(app, "1-tasks")

        // The mark opens the parent, not the subtask whose row it sits on.
        app.buttons["Subtask of Ship the README"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["Subtasks"].waitForExistence(timeout: 10), "the parent drew no Subtasks card")
        XCTAssertEqual(app.buttons.matching(identifier: "subtaskRow").count, 2, "the card does not list both subtasks")
        snap(app, "2-card")

        app.buttons.matching(identifier: "subtaskRow").matching(NSPredicate(format: "label CONTAINS 'Quick check'")).firstMatch.tap()
        // The parent's card goes with it: a task with no subtasks draws none.
        XCTAssertTrue(app.staticTexts["Subtasks"].waitForNonExistence(timeout: 5), "a card row did not open its subtask")
        XCTAssertTrue(app.staticTexts["Reply ok. Do nothing else."].waitForExistence(timeout: 10), "not the subtask's chat")
        snap(app, "3-subtask")
    }

    /// Pairs the server through a link, leaving the list up.
    private func paired() throws -> XCUIApplication {
        guard let url = env["DRAY_SUBTASKS_URL"], let token = env["DRAY_TOKEN"] else { throw XCTSkip("no server") }
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Test Mac")]
        let app = XCUIApplication()
        app.launchArguments = ["-servers", ""]
        app.launch()
        app.open(link.url!)
        XCTAssertTrue(app.buttons["Add"].waitForExistence(timeout: 10), "the link opened no add sheet")
        app.buttons["Add"].tap()
        XCTAssertTrue(app.staticTexts["Builder"].waitForExistence(timeout: 15), "no bot row after pairing")
        return app
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
