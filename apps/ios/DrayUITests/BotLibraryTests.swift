import XCTest

/// A bot's Library in its Tasks sheet (#1753), against a real server holding a bot with more
/// than ten docs and filed items, one doc `Launch plan` and one link `Dray docs`: the list, search,
/// filter, Load more, pin from the long-press menu, a doc read, edited and saved, a link in Safari's
/// view and a text file in Quick Look.
///   TEST_RUNNER_DRAY_URL=ws://127.0.0.1:… TEST_RUNNER_DRAY_TOKEN=… TEST_RUNNER_DRAY_BOT=Librarian xcodebuild test …
final class BotLibraryTests: XCTestCase {
    private var env: [String: String] { ProcessInfo.processInfo.environment }

    func testLibrary() throws {
        guard let name = env["DRAY_BOT"] else { throw XCTSkip("set TEST_RUNNER_DRAY_BOT") }
        let app = try connected()
        let bot = app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", name)).firstMatch
        XCTAssertTrue(bot.waitForExistence(timeout: 20), "no bot row")
        bot.tap()
        XCTAssertTrue(app.buttons["Tasks"].waitForExistence(timeout: 10))
        app.buttons["Tasks"].tap()

        let rows = app.buttons.matching(identifier: "libraryRow")
        XCTAssertTrue(rows.firstMatch.waitForExistence(timeout: 10), "no Library listed")
        XCTAssertEqual(rows.count, 10, "ten at a time")
        app.swipeUp()
        sleep(1)
        snap(app, "list")

        app.buttons["Load more"].tap()
        XCTAssertGreaterThan(rows.count, 10, "Load more added none")
        sleep(1)
        snap(app, "load-more")

        app.buttons["Search"].firstMatch.tap()
        let field = app.textFields["Search the library"]
        XCTAssertTrue(field.waitForExistence(timeout: 5), "no search field")
        field.typeText("launch")
        sleep(1)
        XCTAssertEqual(rows.count, 1, "search left more than the plan")
        snap(app, "search")
        app.buttons["Cancel"].tap()

        app.buttons["Filter"].tap()
        let links = app.buttons["Links"]
        XCTAssertTrue(links.waitForExistence(timeout: 5), "no Links in the filter")
        snap(app, "filter-menu")
        links.tap()
        sleep(1)
        XCTAssertTrue(app.staticTexts["· Links"].exists, "the pick isn't named")
        snap(app, "filter-links")

        let link = rows.matching(NSPredicate(format: "label BEGINSWITH 'Dray docs'")).firstMatch
        XCTAssertTrue(link.exists, "no Dray docs link")
        link.press(forDuration: 1.2)
        let pin = app.buttons["Pin"]
        XCTAssertTrue(pin.waitForExistence(timeout: 5), "no Pin in the menu")
        XCTAssertTrue(app.buttons["Copy link"].exists && app.buttons["Remove"].exists)
        snap(app, "row-menu")
        pin.tap()
        XCTAssertTrue(app.images["Pinned"].waitForExistence(timeout: 10) || app.otherElements["Pinned"].exists, "no pin mark")
        sleep(1)
        // Pinned first, then newest first; a row names its item and nothing more.
        XCTAssertEqual(rows.allElementsBoundByIndex.map(\.label), ["Dray docs, Pinned", "posthog.com", "Dev dashboard", "Open pull requests"])
        snap(app, "pinned")

        link.tap()
        XCTAssertTrue(app.webViews.firstMatch.waitForExistence(timeout: 15), "Safari's view didn't open")
        sleep(10)
        snap(app, "safari")
        app.buttons.matching(identifier: "Close").firstMatch.tap()
        XCTAssertTrue(app.webViews.firstMatch.waitForNonExistence(timeout: 10), "Safari's view didn't close")
        XCTAssertTrue(app.buttons["Filter"].waitForExistence(timeout: 5), "closing Safari took the sheet with it")
        // And again: a cover whose binding stayed set would open nothing the second time.
        link.tap()
        XCTAssertTrue(app.webViews.firstMatch.waitForExistence(timeout: 15), "Safari's view didn't open again")
        app.buttons.matching(identifier: "Close").firstMatch.tap()
        XCTAssertTrue(app.webViews.firstMatch.waitForNonExistence(timeout: 10))
        sleep(1)

        app.buttons["Filter"].tap()
        app.buttons["Docs"].tap()
        sleep(1)
        rows.matching(NSPredicate(format: "label BEGINSWITH 'Launch plan'")).firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Launch plan"].waitForExistence(timeout: 10), "the doc didn't open")
        sleep(1)
        snap(app, "doc-read")
        app.buttons["Edit"].tap()
        let text = app.textViews["Doc text"]
        XCTAssertTrue(text.waitForExistence(timeout: 5))
        text.tap()
        text.typeText("\nEdited on the phone.")
        let save = app.navigationBars.buttons["Save"]
        XCTAssertTrue(save.waitForExistence(timeout: 5), "no Save on an edit")
        snap(app, "doc-edit")
        save.tap()
        XCTAssertTrue(save.waitForNonExistence(timeout: 10), "Save stayed up")
        app.buttons["Read"].tap()
        sleep(1)
        snap(app, "doc-saved")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        sleep(1)

        let notes = rows.matching(NSPredicate(format: "label BEGINSWITH 'standup'")).firstMatch
        XCTAssertTrue(notes.waitForExistence(timeout: 5), "no standup notes")
        notes.tap()
        sleep(8)
        snap(app, "quick-look")
        app.buttons["QLOverlayDoneButtonAccessibilityIdentifier"].tap()
        sleep(2)
        XCTAssertTrue(app.buttons["Filter"].waitForExistence(timeout: 5), "closing Quick Look took the sheet with it")
        app.buttons["Filter"].tap()
        XCTAssertTrue(app.buttons["Images"].waitForExistence(timeout: 5))
        app.buttons["Images"].tap()
        sleep(1)
        rows.firstMatch.tap()
        sleep(8)
        snap(app, "quick-look-image")
    }

    private func connected() throws -> XCUIApplication {
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"] else {
            throw XCTSkip("set TEST_RUNNER_DRAY_URL and TEST_RUNNER_DRAY_TOKEN")
        }
        let app = XCUIApplication()
        app.launchArguments = ["-servers", ""]
        app.launch()
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Test Mac")]
        app.open(link.url!)
        let add = app.buttons["Add"]
        XCTAssertTrue(add.waitForExistence(timeout: 10), "the link opened no add sheet")
        add.tap()
        return app
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
