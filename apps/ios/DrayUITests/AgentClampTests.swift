import XCTest

/// #2100 against a server seeded with `pnpm seed bot`, plus a bot "Helper Bot", and real
/// `dray bot send` / `dray session send` messages: Seed Bot to Helper Bot, Seed Bot to
/// "Write release notes", "Check checkout on mobile" to its parent "Review the checkout flow",
/// and a 16-line message of the reader's own to "Bump dependencies".
///   TEST_RUNNER_DRAY_CLAMP_URL=ws://127.0.0.1:… TEST_RUNNER_DRAY_TOKEN=…
final class AgentClampTests: XCTestCase {
    private var env: [String: String] { ProcessInfo.processInfo.environment }

    func testAgentMessagesShowOneLine() throws {
        let app = try paired()

        // Bot to bot.
        app.staticTexts["Helper Bot"].tap()
        XCTAssertTrue(app.staticTexts["Message from"].waitForExistence(timeout: 15), "no message from Seed Bot")
        XCTAssertTrue(app.buttons["Show more"].waitForExistence(timeout: 5), "a bot's message did not clamp")
        sleep(1)
        snap(app, "1-bot-to-bot")
        back(app)

        // Bot to task, then a sub-task's report in its parent.
        openTask(app, "Write release notes")
        XCTAssertTrue(app.buttons["Show more"].waitForExistence(timeout: 15), "the bot's message did not clamp")
        sleep(1)
        snap(app, "2-bot-to-task")
        back(app)

        openTask(app, "Review the checkout flow")
        let more = app.buttons["Show more"]
        XCTAssertTrue(more.waitForExistence(timeout: 15), "the sub-task's report did not clamp")
        reveal(app, more)
        snap(app, "3-task-to-task")
        more.tap()
        let less = app.buttons["Show less"]
        XCTAssertTrue(less.waitForExistence(timeout: 5), "Show more opened onto no Show less")
        reveal(app, less)
        snap(app, "4-task-to-task-open")
        back(app)

        // The reader's own: twelve lines, then Show more.
        openTask(app, "Bump dependencies")
        XCTAssertTrue(app.buttons["Show more"].waitForExistence(timeout: 15), "a 16-line message did not clamp")
        reveal(app, app.buttons["Show more"], low: 0.75)
        snap(app, "5-reader-12")
    }

    private func openTask(_ app: XCUIApplication, _ title: String) {
        app.staticTexts["Seed Bot"].tap()
        XCTAssertTrue(app.buttons["Tasks"].waitForExistence(timeout: 15), "Seed Bot's chat did not open")
        app.buttons["Tasks"].tap()
        let row = app.staticTexts[title].firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10), "no task \(title)")
        row.tap()
    }

    /// Drags the chat until `button` sits around `low` of the screen's height, the bubble above it in view.
    private func reveal(_ app: XCUIApplication, _ button: XCUIElement, low: CGFloat = 0.55) {
        let h = app.frame.height
        for _ in 0..<10 {
            let y = button.frame.midY
            if abs(y - h * low) < 60 { break }
            let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            let to = from.withOffset(CGVector(dx: 0, dy: max(-300, min(300, h * low - y))))
            from.press(forDuration: 0.1, thenDragTo: to, withVelocity: .slow, thenHoldForDuration: 0.3)
        }
        sleep(1)
    }

    private func back(_ app: XCUIApplication) {
        app.navigationBars.buttons.firstMatch.tap()
        sleep(1)
    }

    /// Pairs the server through a link, leaving the list up.
    private func paired() throws -> XCUIApplication {
        guard let url = env["DRAY_CLAMP_URL"], let token = env["DRAY_TOKEN"] else { throw XCTSkip("no server") }
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Test Mac")]
        let app = XCUIApplication()
        app.launchArguments = ["-servers", ""]
        app.launch()
        app.open(link.url!)
        XCTAssertTrue(app.buttons["Add"].waitForExistence(timeout: 10), "the link opened no add sheet")
        app.buttons["Add"].tap()
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow"]
        if allow.waitForExistence(timeout: 10) { allow.tap() }
        XCTAssertTrue(app.staticTexts["Seed Bot"].waitForExistence(timeout: 15), "no bot row after pairing")
        return app
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
