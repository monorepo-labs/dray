import XCTest

/// #1846's parity: a bot's stance is picked in New bot and Edit bot alone, so its chat's
/// This task sheet draws no Permissions row, while a task's still does.
///   TEST_RUNNER_DRAY_URL=ws://… TEST_RUNNER_DRAY_TOKEN=… xcodebuild test -only-testing:DrayUITests/BotStanceTests
/// The server holds a task "Stance task".
final class BotStanceTests: XCTestCase {
    private var env: [String: String] { ProcessInfo.processInfo.environment }

    func testStanceOnlyInBotSheet() throws {
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"] else {
            throw XCTSkip("set TEST_RUNNER_DRAY_URL and TEST_RUNNER_DRAY_TOKEN")
        }
        let app = XCUIApplication()
        app.launchArguments = ["-servers", ""]
        app.launch()
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Test Mac")]
        app.open(link.url!)
        XCTAssertTrue(app.buttons["Add"].waitForExistence(timeout: 10), "the link opened no add sheet")
        app.buttons["Add"].tap()

        let newBot = app.buttons["New bot"]
        XCTAssertTrue(newBot.waitForExistence(timeout: 20), "no New bot button")
        sleep(2)
        newBot.tap()
        let field = app.textFields["Bot name"]
        XCTAssertTrue(field.waitForExistence(timeout: 5), "no name field")
        field.tap()
        field.typeText("Warden \(Int(Date().timeIntervalSince1970) % 100_000)")
        let haiku = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Haiku'")).firstMatch
        if haiku.waitForExistence(timeout: 5) { haiku.tap() }
        let permissions = app.buttons["row.Permissions"]
        XCTAssertTrue(permissions.waitForExistence(timeout: 5), "New bot has no Permissions pick")
        XCTAssertTrue(permissions.label == "Permissions, Auto", "New bot does not open on Auto")
        permissions.tap()
        app.buttons["Ask every time"].tap()
        sleep(1)
        snap(app, "new-bot")
        app.buttons["Create"].tap()

        let chip = app.buttons["botChip"]
        XCTAssertTrue(chip.waitForExistence(timeout: 60), "the new bot's chat did not open")
        sleep(5)
        app.buttons["More picks"].tap()
        XCTAssertTrue(app.staticTexts["This task"].waitForExistence(timeout: 5), "no This task sheet")
        sleep(1)
        XCTAssertFalse(app.buttons["row.Permissions"].exists, "a bot chat's sheet offers Permissions")
        snap(app, "bot-chat-sheet")
        dismissSheet(app)

        chip.tap()
        XCTAssertTrue(app.staticTexts["Runs on"].waitForExistence(timeout: 5), "the chip opened no sheet")
        XCTAssertTrue(app.buttons["row.Permissions"].exists, "Edit bot has no Permissions pick")
        XCTAssertEqual(app.buttons["row.Permissions"].label, "Permissions, Ask every time", "Edit bot does not open on the chat's stance")
        snap(app, "edit-bot")
        // Save writes a moved stance onto the chat, and the next edit opens on it.
        app.buttons["row.Permissions"].tap()
        app.buttons["Plan"].tap()
        app.buttons["Save"].tap()
        sleep(3)
        chip.tap()
        XCTAssertTrue(app.staticTexts["Runs on"].waitForExistence(timeout: 5), "the chip opened no sheet")
        XCTAssertEqual(app.buttons["row.Permissions"].label, "Permissions, Plan", "Edit bot's Save did not keep the stance")
        app.buttons["Cancel"].tap()
        sleep(1)

        // Back to the list, then a task: its sheet keeps the row.
        app.navigationBars.buttons.firstMatch.tap()
        let task = app.staticTexts["Stance task"].firstMatch
        XCTAssertTrue(task.waitForExistence(timeout: 20), "no task row")
        task.tap()
        XCTAssertTrue(app.dock.waitForExistence(timeout: 15))
        sleep(2)
        app.buttons["More picks"].tap()
        XCTAssertTrue(app.buttons["row.Permissions"].waitForExistence(timeout: 5), "a task's sheet lost Permissions")
        sleep(1)
        snap(app, "task-sheet")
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
