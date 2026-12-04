import XCTest

/// A bot's Delete, its Auto merge strip and switch, and opening and undoing a Learned row (#1828),
/// against a real server holding two bots: one whose chat has a Learned row and a merge card on
/// an open PR, and one to delete.
///   TEST_RUNNER_DRAY_URL=ws://127.0.0.1:… TEST_RUNNER_DRAY_TOKEN=… TEST_RUNNER_DRAY_BOT=… TEST_RUNNER_DRAY_SPARE=…
final class BotPortTests: XCTestCase {
    private var env: [String: String] { ProcessInfo.processInfo.environment }

    func testBotPort() throws {
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"] else { throw XCTSkip("no server") }
        let bot = env["DRAY_BOT"] ?? "Port Bot"
        let spare = env["DRAY_SPARE"] ?? "Spare Bot"
        let app = XCUIApplication()
        app.launchArguments = ["-servers", "", "-dray.autoMergeHintHidden", "NO"]
        app.launch()
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Test Mac")]
        app.open(link.url!)
        XCTAssertTrue(app.buttons["Add"].waitForExistence(timeout: 10), "the link opened no add sheet")
        app.buttons["Add"].tap()

        // Delete: the long press, the confirm, the row gone.
        let spareRow = app.staticTexts[spare].firstMatch
        XCTAssertTrue(spareRow.waitForExistence(timeout: 20), "no \(spare) row")
        sleep(2)
        snap(app, "1-list")
        spareRow.press(forDuration: 1.2)
        XCTAssertTrue(app.buttons["Delete bot…"].waitForExistence(timeout: 5), "no Delete bot… in the menu")
        snap(app, "2-menu")
        app.buttons["Delete bot…"].tap()
        XCTAssertTrue(app.staticTexts["Its instructions and memory go with it, and its chat is settled."].waitForExistence(timeout: 5),
                      "no confirm")
        snap(app, "3-confirm")
        app.buttons["Delete"].tap()
        let gone = expectation(for: NSPredicate(format: "exists == false"), evaluatedWith: spareRow)
        wait(for: [gone], timeout: 20)
        sleep(1)
        snap(app, "4-deleted")

        // The chat: the strip under the merge card, off then on.
        app.staticTexts[bot].firstMatch.tap()
        XCTAssertTrue(app.buttons["Tasks"].waitForExistence(timeout: 15), "the bot's chat did not open")
        let hint = app.descendants(matching: .any)["autoMergeHint"].firstMatch
        XCTAssertTrue(hint.waitForExistence(timeout: 30), "no Auto merge strip under the card")
        sleep(2)
        snap(app, "5-strip-off")
        hint.tap()
        // The switch's text is its label, so it is read there rather than found as its own element.
        let on = expectation(for: NSPredicate(format: "label BEGINSWITH 'Next time'"), evaluatedWith: hint)
        wait(for: [on], timeout: 15)
        sleep(1)
        snap(app, "6-strip-on")

        // Learned: opens on a tap, Undo under it, then Undone.
        // The newest, which a rerun has not undone yet.
        let lessons = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Rule'"))
        XCTAssertTrue(lessons.firstMatch.waitForExistence(timeout: 10), "no Learned row")
        let lesson = lessons.element(boundBy: lessons.count - 1)
        lesson.tap()
        XCTAssertTrue(app.buttons["Undo"].waitForExistence(timeout: 15), "the row opened no diff")
        sleep(1)
        snap(app, "7-learned-open")
        app.buttons["Undo"].tap()
        XCTAssertTrue(app.staticTexts["Undone"].waitForExistence(timeout: 20), "Undo did not land")
        sleep(1)
        snap(app, "8-learned-undone")

        // Settings › Auto merge holds the same switch, on.
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(app.buttons["Settings"].waitForExistence(timeout: 10))
        app.buttons["Settings"].tap()
        let row = app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", bot)).firstMatch
        XCTAssertTrue(app.staticTexts["Auto merge"].waitForExistence(timeout: 10), "no Auto merge group in Settings")
        XCTAssertTrue(row.exists)
        sleep(1)
        snap(app, "9-settings-on")
        row.tap()
        sleep(3)
        snap(app, "10-settings-off")
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
