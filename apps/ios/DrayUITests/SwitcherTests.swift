import XCTest

/// A swipe in from the right edge of a chat opens the switcher; a card tapped there opens its chat,
/// the current one tapped or a swipe back leaves it. Needs a live server holding bots "Ops" and "Writer":
///   TEST_RUNNER_DRAY_URL=ws://127.0.0.1:… TEST_RUNNER_DRAY_TOKEN=… xcodebuild test -only-testing:DrayUITests/SwitcherTests
final class SwitcherTests: XCTestCase {
    private var env: [String: String] { ProcessInfo.processInfo.environment }

    func testSwitch() throws {
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"] else { throw XCTSkip("set TEST_RUNNER_DRAY_URL and TEST_RUNNER_DRAY_TOKEN") }
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Test Mac")]
        let app = XCUIApplication()
        app.launchArguments = ["-servers", ""]
        app.launch()
        app.open(link.url!)
        XCTAssertTrue(app.buttons["Add"].waitForExistence(timeout: 10), "the link opened no add sheet")
        app.buttons["Add"].tap()

        let ops = app.staticTexts["Ops"].firstMatch
        XCTAssertTrue(ops.waitForExistence(timeout: 15), "no bot row after pairing")
        ops.tap()
        XCTAssertTrue(app.buttons["Tasks"].waitForExistence(timeout: 10), "Ops did not open")
        sleep(3)
        shot(app, "1-ops-chat")

        let at = { (x: CGFloat) in app.coordinate(withNormalizedOffset: CGVector(dx: x, dy: 0.5)) }
        let swipeIn = { at(0.995).press(forDuration: 0.02, thenDragTo: at(0.55)) }

        swipeIn()
        sleep(2)
        XCTAssertFalse(app.navigationBars["Tasks"].exists, "the swipe opened the Tasks sheet")
        shot(app, "2-switcher")
        // Sideways through the cards, in the list's order: Writer, Scout, then the tasks. A title counts
        // when it sits centred under its card, since the list's row behind the switcher carries the same text.
        let centred = { (title: String) in app.staticTexts.matching(identifier: title).allElementsBoundByIndex
            .contains { abs($0.frame.midX - app.frame.midX) < 20 } }
        // A slow drag moves one card, a fling several.
        at(0.75).press(forDuration: 0.05, thenDragTo: at(0.25), withVelocity: .slow, thenHoldForDuration: 0)
        sleep(2)
        XCTAssertTrue(centred("Writer"), "a slow drag did not move one card")
        at(0.7).press(forDuration: 0.01, thenDragTo: at(0.3), withVelocity: 4000, thenHoldForDuration: 0)
        sleep(2)
        shot(app, "3-flung")
        XCTAssertFalse(centred("Writer") || centred("Scout"), "a fling moved one card or none")
        for i in 0..<6 where !centred("Bump dependencies") {
            i < 3 ? at(0.75).press(forDuration: 0.02, thenDragTo: at(0.25)) : at(0.25).press(forDuration: 0.02, thenDragTo: at(0.75))
            sleep(1)
        }
        XCTAssertTrue(centred("Bump dependencies"), "never reached Bump dependencies")
        shot(app, "3-scrolled")
        // The centred card opens full screen.
        at(0.5).tap()
        sleep(3)
        XCTAssertFalse(app.buttons["Tasks"].exists, "still on a bot")
        shot(app, "4-opened")

        // Tapping the current card leaves the switcher where it was.
        swipeIn()
        sleep(2)
        at(0.5).tap()
        sleep(2)
        // Swiping back from the left edge leaves it too.
        swipeIn()
        sleep(2)
        at(0.005).press(forDuration: 0.02, thenDragTo: at(0.5))
        sleep(2)
        shot(app, "5-back")

        // A bot's task, which the list hides, opens no switcher.
        app.navigationBars.buttons.element(boundBy: 0).tap()
        app.staticTexts["Ops"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Tasks"].waitForExistence(timeout: 10), "Ops did not open")
        app.buttons["Tasks"].tap()
        let botTask = app.buttons.matching(identifier: "botTask").firstMatch
        XCTAssertTrue(botTask.waitForExistence(timeout: 5), "no task on Ops' sheet")
        botTask.tap()
        sleep(3)
        swipeIn()
        sleep(2)
        XCTAssertFalse(app.staticTexts["Writer"].exists, "a bot's task opened the switcher")
        shot(app, "6-bot-task")
    }

    private func shot(_ app: XCUIApplication, _ name: String) {
        let a = XCTAttachment(screenshot: app.screenshot())
        a.name = name
        a.lifetime = .keepAlways
        add(a)
    }
}
