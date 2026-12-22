import XCTest

/// A server turned off stays off on every route to it (#2177). Three `dray-serve`s,
/// all sharing: "bot-vps" lists the "Mac" and "App Review", the Mac lists App Review,
/// and the phone pairs all three. Each holds one task, titled "Mac task",
/// "VPS task" and "Review task":
///   TEST_RUNNER_MAC_URL=… TEST_RUNNER_MAC_TOKEN=… TEST_RUNNER_VPS_URL=… TEST_RUNNER_VPS_TOKEN=…
///   TEST_RUNNER_REVIEW_URL=… TEST_RUNNER_REVIEW_TOKEN=… xcodebuild test …
final class OffEveryRouteTests: XCTestCase {
    private var env: [String: String] { ProcessInfo.processInfo.environment }

    func testOffHoldsOnEveryRoute() throws {
        guard let mac = env["MAC_URL"], let macToken = env["MAC_TOKEN"], let vps = env["VPS_URL"],
              let vpsToken = env["VPS_TOKEN"], let review = env["REVIEW_URL"], let reviewToken = env["REVIEW_TOKEN"] else {
            throw XCTSkip("set TEST_RUNNER_MAC_, _VPS_ and _REVIEW_ URL and TOKEN")
        }
        let app = XCUIApplication()
        app.launchArguments = ["-servers", ""]
        app.launch()
        for (url, token, name) in [(mac, macToken, "Mac"), (vps, vpsToken, "bot-vps"), (review, reviewToken, "App Review")] {
            link(app, url: url, token: token, name: name)
            allowNotifications()
            app.buttons["Add"].tap()
            allowNotifications()
        }
        XCTAssertTrue(settle(app, mac: 1, review: 1), "paired three ways, not each once")
        shoot(app, "1-all-on")

        flip(app, "Mac")
        XCTAssertTrue(settle(app, mac: 0, review: 1), "the Mac off, and still shown through bot-vps")
        shoot(app, "2-mac-off")

        flip(app, "App Review")
        XCTAssertTrue(settle(app, mac: 0, review: 0), "App Review off, and still shown through bot-vps")
        shoot(app, "3-review-off")

        flip(app, "Mac")
        flip(app, "App Review")
        XCTAssertTrue(settle(app, mac: 1, review: 1, timeout: 40), "both back on, and not each once")
        shoot(app, "4-back-on")
    }

    /// Waits for the list to show each task the given times, the VPS's once, and no copy in Settings.
    private func settle(_ app: XCUIApplication, mac: Int, review: Int, timeout: TimeInterval = 30) -> Bool {
        let end = Date().addingTimeInterval(timeout)
        while Date() < end {
            if rows(app, "Mac task") == mac, rows(app, "Review task") == review, rows(app, "VPS task") == 1 {
                app.buttons["Settings"].tap()
                let copy = app.staticTexts.matching(NSPredicate(format: "label CONTAINS ' · via '")).firstMatch
                let ok = !copy.waitForExistence(timeout: 1) && !app.descendants(matching: .any)["settings.allServers"].exists
                app.buttons["Done"].tap()
                if ok { return true }
            }
            sleep(1)
        }
        return false
    }

    /// Settings' server cards, and the full list when they overflow into All servers.
    private func shoot(_ app: XCUIApplication, _ name: String) {
        snap(app, "\(name)-list")
        app.buttons["Settings"].tap()
        sleep(1)
        snap(app, "\(name)-settings")
        let all = app.descendants(matching: .any)["settings.allServers"]
        if all.exists {
            all.tap()
            sleep(1)
            snap(app, "\(name)-all-servers")
            app.navigationBars.buttons.firstMatch.tap()
        }
        app.buttons["Done"].tap()
    }

    /// Turns a server off, or back on, from its page.
    private func flip(_ app: XCUIApplication, _ server: String) {
        app.buttons["Settings"].tap()
        labelled(app, server).tap()
        let toggle = app.descendants(matching: .any)["server.on"].firstMatch
        XCTAssertTrue(toggle.waitForExistence(timeout: 5), "\(server) has no switch")
        toggle.tap()
        app.navigationBars.buttons.firstMatch.tap()
        app.buttons["Done"].tap()
    }

    /// The first pairing asks for notifications, over whatever is on screen.
    private func allowNotifications() {
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow"]
        if allow.waitForExistence(timeout: 2) { allow.tap() }
    }

    private func rows(_ app: XCUIApplication, _ title: String) -> Int {
        app.staticTexts.matching(NSPredicate(format: "label == %@", title)).count
    }

    private func link(_ app: XCUIApplication, url: String, token: String, name: String) {
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: name)]
        XCUIDevice.shared.system.open(link.url!)
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Open"]
        if allow.waitForExistence(timeout: 2) { allow.tap() }
        XCTAssertTrue(app.navigationBars["Add server"].waitForExistence(timeout: 10), "the link opened no add sheet")
    }

    private func labelled(_ app: XCUIApplication, _ label: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label)).firstMatch
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
