import XCTest

/// Settings' Add server opens on the scanner and its Cancel lands on the form; a Cloud
/// pairing link fills the name "Cloud"; connected servers lead Settings' list (#1972).
///   TEST_RUNNER_DRAY_URL=ws://127.0.0.1:… TEST_RUNNER_DRAY_TOKEN=… xcodebuild test -only-testing:DrayUITests/AddServerFlowTests
final class AddServerFlowTests: XCTestCase {
    func testScanFirstCloudNameConnectedOnTop() throws {
        let env = ProcessInfo.processInfo.environment
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"] else {
            throw XCTSkip("set TEST_RUNNER_DRAY_URL and TEST_RUNNER_DRAY_TOKEN")
        }
        let app = XCUIApplication()
        app.launchArguments = ["-servers", ""]
        app.launch()

        // Added first, at a port nothing listens on, so it stays offline and saved ahead of Cloud.
        app.buttons["Settings"].tap()
        app.descendants(matching: .any).matching(NSPredicate(format: "label == 'Add server'")).firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Scan QR code"].waitForExistence(timeout: 5), "Add server opened no scanner")
        sleep(1)
        snap(app, "1-scanner")
        app.navigationBars["Scan QR code"].buttons["Cancel"].tap()
        let address = app.textFields["Address"]
        XCTAssertTrue(address.waitForExistence(timeout: 5), "cancelling the scanner left no form")
        sleep(1)
        snap(app, "2-form")
        address.tap()
        address.typeText("ws://127.0.0.1:9 \(String(repeating: "ab", count: 32))")
        app.textFields["Name"].tap()
        app.textFields["Name"].typeText("Offline box")
        app.buttons["Add"].tap()
        XCTAssertTrue(app.staticTexts["Offline box"].waitForExistence(timeout: 5))
        app.buttons["Done"].tap()

        // The link a Cloud bots machine's QR carries. Not `app.open`, which relaunches with `-servers ""`.
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Cloud")]
        XCUIDevice.shared.system.open(link.url!)
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Open"]
        if allow.waitForExistence(timeout: 2) { allow.tap() }
        XCTAssertTrue(app.navigationBars["Add server"].waitForExistence(timeout: 10), "the link opened no add sheet")
        sleep(1)
        snap(app, "3-cloud")
        // A filled field draws its text elided and hides the field; focus shows it.
        app.staticTexts["Name"].tap()
        XCTAssertEqual(app.textFields["Name"].value as? String, "Cloud")
        app.buttons["Add"].tap()

        app.buttons["Settings"].tap()
        let cloud = app.staticTexts["Cloud"].firstMatch, offline = app.staticTexts["Offline box"].firstMatch
        XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Connected'")).firstMatch.waitForExistence(timeout: 20), "Cloud never connected")
        XCTAssertTrue(offline.exists)
        XCTAssertLessThan(cloud.frame.minY, offline.frame.minY, "the connected server is not first")
        sleep(1)
        snap(app, "4-order")
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
