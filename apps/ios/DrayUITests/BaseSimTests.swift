import XCTest

/// The base simulator `scripts/base-sim.sh` saves for tasks to clone. Not a regular test:
/// `testPair` pairs the device with a server for good, which is the point there and a mess anywhere else.
///   TEST_RUNNER_DRAY_URL=ws://127.0.0.1:… TEST_RUNNER_DRAY_TOKEN=… xcodebuild test -only-testing:DrayUITests/BaseSimTests/testPair
final class BaseSimTests: XCTestCase {
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    /// Pairs through a `dray://connect` link and answers the notification prompt the first connect raises.
    func testPair() throws {
        let env = ProcessInfo.processInfo.environment
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"] else {
            throw XCTSkip("set TEST_RUNNER_DRAY_URL and TEST_RUNNER_DRAY_TOKEN")
        }
        let app = XCUIApplication()
        // No `-servers ""`: what this saves is what every clone starts with.
        app.launch()
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Dev server")]
        XCUIDevice.shared.system.open(link.url!)
        let open = springboard.buttons["Open"]
        if open.waitForExistence(timeout: 3) { open.tap() }
        XCTAssertTrue(app.navigationBars["Add server"].waitForExistence(timeout: 10), "the link opened no add sheet")
        app.buttons["Add"].tap()
        let allow = springboard.buttons["Allow"]
        if allow.waitForExistence(timeout: 15) { allow.tap() }
        try testReady()
    }

    /// A clone's first launch: connected, nothing to set up.
    func testReady() throws {
        let app = XCUIApplication()
        if app.state != .runningForeground { app.launch() }
        app.buttons["Settings"].tap()
        let connected = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Connected'")).firstMatch
        XCTAssertTrue(connected.waitForExistence(timeout: 20), "never connected")
    }
}
