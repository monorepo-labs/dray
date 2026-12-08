import XCTest

/// #1921: Antigravity and OpenCode in the agent picker with their marks, models and efforts off
/// the server, their tool rows read as verbs, and an OpenCode subagent's report in its chat.
/// Needs a server holding an Antigravity task "Flaky upload test" and an OpenCode task "Count TODOs"
/// whose `task` call "Find TODOs" has answered, with `agy` and `opencode` on its PATH:
///   TEST_RUNNER_DRAY_URL=ws://… TEST_RUNNER_DRAY_TOKEN=… xcodebuild test -only-testing:DrayUITests/AgentPortTests
final class AgentPortTests: XCTestCase {
    private var env: [String: String] { ProcessInfo.processInfo.environment }

    func testAntigravityAndOpenCode() throws {
        let app = try paired()

        open(app, "Flaky upload test")
        snap(app, "1-antigravity-task")
        app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH '6 tool calls'")).firstMatch.tap()
        XCTAssertTrue(app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH 'Ran 2 commands'")).firstMatch
            .waitForExistence(timeout: 5), "agy's run_command reads no verb")
        let wireNames = NSPredicate(format: "label CONTAINS 'run_command' OR label CONTAINS 'view_file' OR label CONTAINS 'grep_search' OR label CONTAINS 'replace_file_content'")
        XCTAssertFalse(app.staticTexts.matching(wireNames).firstMatch.exists, "a tool row reads as its wire name")
        sleep(1)
        snap(app, "1b-antigravity-tools")

        app.buttons["Model"].tap()
        let agy = app.buttons["Antigravity"]
        XCTAssertTrue(agy.waitForExistence(timeout: 10), "the picker offers no Antigravity")
        XCTAssertTrue(agy.isSelected)
        XCTAssertTrue(app.buttons["Gemini 4 Hydrogen"].waitForExistence(timeout: 10), "Antigravity's models never came")
        XCTAssertTrue(app.buttons["row.Effort"].exists, "no effort for Antigravity")
        XCTAssertFalse(app.descendants(matching: .any)["Fast mode"].exists, "Antigravity offers fast mode")
        sleep(1)
        snap(app, "2-antigravity-picker")
        app.buttons["row.Effort"].tap()
        XCTAssertTrue(app.buttons["Extra High"].waitForExistence(timeout: 5))
        snap(app, "3-antigravity-effort")
        app.buttons["Extra High"].tap()
        dismissSheet(app)
        app.navigationBars.buttons.element(boundBy: 0).tap()

        open(app, "Count TODOs")
        snap(app, "4-opencode-task")
        app.buttons["Model"].tap()
        XCTAssertTrue(app.buttons["OpenCode"].waitForExistence(timeout: 10), "the picker offers no OpenCode")
        XCTAssertTrue(app.buttons["OpenCode"].isSelected)
        sleep(1)
        snap(app, "5-opencode-picker")
        dismissSheet(app)

        app.staticTexts["Find TODOs"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Find TODOs"].waitForExistence(timeout: 5), "the subagent chat did not open")
        XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'auth refresh'")).firstMatch
            .waitForExistence(timeout: 5), "OpenCode's report is not drawn")
        snap(app, "6-opencode-subagent")
    }

    private func paired() throws -> XCUIApplication {
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"] else { throw XCTSkip("no server") }
        let app = XCUIApplication()
        app.launchArguments = ["-servers", ""]
        app.launch()
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Test Mac")]
        app.open(link.url!)
        XCTAssertTrue(app.buttons["Add"].waitForExistence(timeout: 10), "the link opened no add sheet")
        app.buttons["Add"].tap()
        return app
    }

    private func open(_ app: XCUIApplication, _ row: String) {
        let item = app.staticTexts[row].firstMatch
        XCTAssertTrue(item.waitForExistence(timeout: 20), "no row \(row)")
        item.tap()
        XCTAssertTrue(app.dock.waitForExistence(timeout: 15))
        sleep(2)
    }

    private func dismissSheet(_ app: XCUIApplication) {
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.12)).tap()
        sleep(1)
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
