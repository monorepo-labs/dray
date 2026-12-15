import XCTest

/// The new faces (#2034) against a seeded server: the bot list in each state,
/// the new-bot sheet, and Seed Bot's Waiting on you card. Shots only.
///   `pnpm seed bot --home <home> --no-restart`, `python3 scripts/face_bots_seed.py <home>`,
///   `DRAY_HOME=<home> dray-serve --port <port>` with a token in `<home>/serve-token`, then
///   TEST_RUNNER_DRAY_URL=ws://127.0.0.1:… TEST_RUNNER_DRAY_TOKEN=… xcodebuild test -only-testing:DrayUITests/BotFaceShotsTests
final class BotFaceShotsTests: XCTestCase {
    private var env: [String: String] { ProcessInfo.processInfo.environment }

    func testFaces() throws {
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"] else {
            throw XCTSkip("set TEST_RUNNER_DRAY_URL and TEST_RUNNER_DRAY_TOKEN")
        }
        let app = XCUIApplication()
        app.launchArguments = ["-servers", ""]
        app.launch()
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Faces")]
        app.open(link.url!)
        XCTAssertTrue(app.buttons["Add"].waitForExistence(timeout: 10), "the link opened no add sheet")
        app.buttons["Add"].tap()

        let newBot = app.buttons["New bot"]
        XCTAssertTrue(newBot.waitForExistence(timeout: 20), "no New bot button")
        sleep(3)
        snap(app, "list")
        app.swipeUp()
        sleep(1)
        snap(app, "list-more")
        app.swipeDown()

        newBot.tap()
        XCTAssertTrue(app.textFields["Bot name"].waitForExistence(timeout: 5), "no name field")
        sleep(2)
        snap(app, "new-bot")
        app.buttons["ghost"].tap()
        app.buttons["Pink"].tap()
        sleep(1)
        snap(app, "new-bot-picked")
        app.buttons["Cancel"].tap()

        let seed = app.staticTexts["Seed Bot"].firstMatch
        XCTAssertTrue(seed.waitForExistence(timeout: 5), "no Seed Bot row")
        seed.tap()
        XCTAssertTrue(app.staticTexts["Waiting on you"].waitForExistence(timeout: 20), "no Waiting on you card")
        sleep(3)
        snap(app, "waiting")
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
