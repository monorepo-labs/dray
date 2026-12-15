import XCTest

/// Replies and open questions (#1937), against a live server holding a task titled "CSV export"
/// with two open questions and a bot named "Developer" with two of its own and a reply to swipe:
///   TEST_RUNNER_DRAY_URL=ws://127.0.0.1:… TEST_RUNNER_DRAY_TOKEN=… xcodebuild test -only-testing:DrayUITests/RepliesTests
/// Real agent turns answer the replies, so each waits on one.
final class RepliesTests: XCTestCase {
    private var env: [String: String] { ProcessInfo.processInfo.environment }

    /// A task's card: a question opened in place, Reply from it, the sent quote and its jump,
    /// Dismiss, and a swipe on the agent's words.
    func testTaskChat() throws {
        let app = try paired()
        row(app, "CSV export").tap()

        let card = app.staticTexts["Waiting on you"]
        XCTAssertTrue(card.waitForExistence(timeout: 20), "no card for the task's questions")
        let cap = question(app, "Keep the 10k-row cap")
        XCTAssertTrue(cap.waitForExistence(timeout: 5), "the filed question is not on the card")
        sleep(1)
        snap(app, "task-1-card")

        cap.tap()
        XCTAssertTrue(app.buttons["questionDismiss"].waitForExistence(timeout: 3), "the question did not open in place")
        sleep(1)
        snap(app, "task-2-expanded")

        app.buttons["questionReply"].tap()
        XCTAssertTrue(app.buttons["Stop replying"].waitForExistence(timeout: 3), "Reply put no strip in the dock")
        sleep(1)
        snap(app, "task-3-replying")

        let quotes = app.buttons.matching(identifier: "Replying to: Keep the 10k-row cap on CSV export, or stream exports of any size?")
        let before = quotes.count
        send(app, "Stream exports of any size, and email a link past 10k rows.")
        // The newest: a rerun against the same chat holds the earlier ones too.
        expectation(for: NSPredicate(format: "count > %d", before), evaluatedWith: quotes)
        waitForExpectations(timeout: 10)
        let quote = quotes.element(boundBy: quotes.count - 1)
        // The reply closes the question it answered, and the strip goes once the send lands.
        let closed = NSPredicate(format: "exists == false")
        expectation(for: closed, evaluatedWith: app.buttons["Stop replying"])
        expectation(for: closed, evaluatedWith: cap)
        waitForExpectations(timeout: 30)
        waitForTurn(app)
        snap(app, "task-4-sent")

        quote.tap()
        usleep(400_000)
        snap(app, "task-5-jumped")
        sleep(2)
        app.scrollViews.firstMatch.swipeUp()
        app.scrollViews.firstMatch.swipeUp()
        sleep(1)

        let zone = question(app, "Should exported dates")
        if zone.waitForExistence(timeout: 5) {
            zone.tap()
            app.buttons["questionDismiss"].tap()
            expectation(for: closed, evaluatedWith: zone)
            waitForExpectations(timeout: 5)
        }

        // The agent's last words swipe to reply.
        let said = try XCTUnwrap(agentWords(app), "no agent message to swipe")
        drag(app, said)
        XCTAssertTrue(app.buttons["Stop replying"].waitForExistence(timeout: 3), "a swipe on \"\(said.label.prefix(40))\" at \(said.frame) put no strip in the dock")
        sleep(1)
        snap(app, "task-6-swiped")
    }

    /// A bot's chat: a swipe on its reply, the long press with reactions alone, and its questions.
    func testBotChat() throws {
        let app = try paired()
        row(app, "Developer").tap()

        let card = app.staticTexts["Waiting on you"]
        XCTAssertTrue(card.waitForExistence(timeout: 20), "no card for the bot's questions")
        sleep(2)
        snap(app, "bot-1-card")

        let said = try XCTUnwrap(agentWords(app), "no bot reply to swipe")
        sleep(1)
        said.press(forDuration: 1.2)
        XCTAssertTrue(app.buttons["Like"].waitForExistence(timeout: 3), "the long press on \"\(said.label.prefix(40))\" opened no reactions")
        XCTAssertFalse(app.buttons["Reply"].exists, "Reply is in the long-press set")
        snap(app, "bot-2-longpress")
        app.buttons["Like"].tap()
        sleep(1)

        drag(app, said)
        XCTAssertTrue(app.buttons["Stop replying"].waitForExistence(timeout: 3), "a swipe on the bot's reply put no strip in the dock")
        sleep(1)
        snap(app, "bot-3-swiped")
        send(app, "Check the SPF record first.")
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Replying to:")).firstMatch.waitForExistence(timeout: 10),
                      "the sent bubble carries no quote")
        waitForTurn(app)
        snap(app, "bot-4-sent")

        // A question row swipes to reply as well.
        let q = question(app, "Should failed-payment emails")
        if q.waitForExistence(timeout: 5) {
            drag(app, q)
            XCTAssertTrue(app.buttons["Stop replying"].waitForExistence(timeout: 3), "a swipe on a question put no strip in the dock")
            sleep(1)
            snap(app, "bot-5-question-swiped")
            app.buttons["Stop replying"].tap()
        }
        // A waiting task's row has no Reply button and swipes to reply, once the task has sat a while; questions come first.
        XCTAssertFalse(app.buttons["taskReply"].exists, "a task row carries a Reply button")
        let more = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Show ")).firstMatch
        if more.exists { more.tap() }
        let task = app.buttons["taskRow"].firstMatch
        if task.waitForExistence(timeout: 3) {
            drag(app, task)
            XCTAssertTrue(app.buttons["Stop replying"].waitForExistence(timeout: 3), "a swipe on a task put no strip in the dock")
            sleep(1)
            snap(app, "bot-6-task-swiped")
            send(app, "Net refunds out of the chart.")
            waitForTurn(app)
            snap(app, "bot-7-task-sent")
        }
    }

    private func paired() throws -> XCUIApplication {
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"] else { throw XCTSkip("set TEST_RUNNER_DRAY_URL and _TOKEN") }
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Test Mac")]
        let app = XCUIApplication()
        app.launchArguments = ["-servers", ""]
        app.launch()
        app.open(link.url!)
        XCTAssertTrue(app.buttons["Add"].waitForExistence(timeout: 10), "the link opened no add sheet")
        app.buttons["Add"].tap()
        XCTAssertTrue(row(app, "Developer").waitForExistence(timeout: 20), "no bot row after pairing")
        return app
    }

    /// A question's row on the card, not the same words in the agent's message.
    private func question(_ app: XCUIApplication, _ start: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", start)).firstMatch
    }

    /// The agent's newest words on screen: text on the leading side, clear of the bar and the card.
    private func agentWords(_ app: XCUIApplication) -> XCUIElement? {
        let header = app.staticTexts["Waiting on you"]
        // Above the card where there is one, else above the dock.
        let card = header.exists ? header.frame.minY : app.frame.height - 300
        return app.staticTexts.allElementsBoundByIndex.last {
            $0.frame.minX < 40 && $0.frame.width > 150 && $0.frame.height > 30 && $0.frame.minY > 140 && $0.frame.maxY < card - 10 && $0.isHittable
        }
    }

    private func row(_ app: XCUIApplication, _ label: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", label)).firstMatch
    }

    /// A finger's swipe left to right across `el`, slow enough to read as a drag rather than a fling.
    private func drag(_ app: XCUIApplication, _ el: XCUIElement) {
        let from = el.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.5))
        let to = from.withOffset(CGVector(dx: 140, dy: 0))
        from.press(forDuration: 0.05, thenDragTo: to, withVelocity: 400, thenHoldForDuration: 0.2)
    }

    private func send(_ app: XCUIApplication, _ words: String) {
        app.buttons["Keyboard"].tap()
        let field = app.textViews.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5), "no text sheet")
        field.typeText(words)
        app.buttons["Send"].firstMatch.tap()
    }

    /// The agent's answer: Stop shows while its turn runs and goes when it ends.
    private func waitForTurn(_ app: XCUIApplication) {
        _ = app.buttons["Stop"].waitForExistence(timeout: 10)
        let done = NSPredicate(format: "exists == false")
        expectation(for: done, evaluatedWith: app.buttons["Stop"])
        waitForExpectations(timeout: 90)
        sleep(2)
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
