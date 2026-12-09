import XCTest

/// A bot chat while its Cloud machine sleeps (#1978), in two runs with the server stopped
/// between them. `scripts/cloud_sleep_plane.py` seeds the server and fakes the site's
/// /api/cloud/resume, which starts it again; `scripts/cloud_sleep_bot.mjs` starts the bot's chat.
///   1. testSleep1Open, server up: pair, open the Ops bot's chat.
///   2. curl localhost:47199/_stop
///   3. testSleep2Asleep, server down: a cold launch draws the chat from cache, a never-opened
///      session says Couldn't load, and a send wakes the machine and goes once.
///   TEST_RUNNER_DRAY_URL=ws://127.0.0.1:47198 TEST_RUNNER_DRAY_TOKEN=…
final class CloudSleepTests: XCTestCase {
    private var env: [String: String] { ProcessInfo.processInfo.environment }
    /// Dray's own question after a bot's kickoff, the same words every time.
    private let asked = "What should I call you?"

    func testSleep1Open() throws {
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"] else { throw XCTSkip("no server") }
        let app = XCUIApplication()
        app.launchArguments = ["-servers", ""]
        app.launch()
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Cloud")]
        app.open(link.url!)
        // A fresh simulator asks once whether the link may open Dray.
        let open = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Open"]
        if open.waitForExistence(timeout: 5) { open.tap() }
        XCTAssertTrue(app.buttons["Add"].waitForExistence(timeout: 10), "the link opened no add sheet")
        app.buttons["Add"].tap()
        let ops = app.staticTexts["Ops"].firstMatch
        XCTAssertTrue(ops.waitForExistence(timeout: 20), "no Ops row")
        ops.tap()
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", asked)).firstMatch
            .waitForExistence(timeout: 20), "the chat drew no kickoff")
        sleep(2)
        snap(app, "1-chat-up")
    }

    func testSleep2Asleep() throws {
        let app = XCUIApplication()
        app.launch()
        let ops = app.staticTexts["Ops"].firstMatch
        XCTAssertTrue(ops.waitForExistence(timeout: 20), "no Ops row from the cached list")
        snap(app, "2-list-down")

        // Never opened here, nothing cached: says so once the server counts as lost.
        app.staticTexts["Fix login redirect"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["Couldn't load this session"].waitForExistence(timeout: 30), "no Couldn't load")
        sleep(1)
        snap(app, "3-never-opened")
        app.navigationBars.buttons.firstMatch.tap()

        ops.tap()
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", asked)).firstMatch
            .waitForExistence(timeout: 10), "the cached chat drew nothing")
        sleep(2)
        snap(app, "4-chat-from-cache")

        let words = "Woken by a send \(Int(Date().timeIntervalSince1970))"
        app.reply(words)
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", words)).firstMatch
            .waitForExistence(timeout: 30), "the sent words never drew")
        // Delivered: the bot's answer, read back over the woken connection.
        sleep(30)
        snap(app, "5-sent-after-wake")
        print("SENT_WORDS=\(words)")
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        // The push prompt lands over whatever is open once a server connects.
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow"]
        if allow.exists { allow.tap(); sleep(1) }
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
