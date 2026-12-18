import XCTest

/// Several sandbox accounts (#2259): Add sandbox, account rows and pages, a key already held
/// refused, New task's Sandbox pick naming accounts that share a provider, and Remove. Against a
/// scratch `dray-serve` whose first Boat key was connected the old way (`dray sandbox connect boat`),
/// with `DRAY_BOAT_API` on a fake Boat that takes `bk_dray_one`, `bk_dray_two` (both org "Dray")
/// and `bk_acme`, and a project whose remote is on GitHub. A second server, paired last, holds
/// `bk_beta` (org "Beta") as its own `boat`, the id the first server's account has too:
///   TEST_RUNNER_DRAY_URL=ws://… TEST_RUNNER_DRAY_TOKEN=… TEST_RUNNER_DRAY_URL2=… TEST_RUNNER_DRAY_TOKEN2=…
///   xcodebuild test -only-testing:DrayUITests/SandboxAccountsTests
final class SandboxAccountsTests: XCTestCase {
    private let acme = "Acme Robotics International"

    func testSeveralAccounts() throws {
        let app = try pair()
        openSandboxes(app)
        XCTAssertTrue(app.buttons["row.boat"].waitForExistence(timeout: 20), "the single-key account is not listed")
        XCTAssertFalse(app.switches["switch.boat"].exists, "the provider list stays beside a connected account")
        snap(app, "1-one-account")

        add(app, key: "bk_dray_two")
        XCTAssertTrue(labelled(app, "Dray 2").waitForExistence(timeout: 20), "the second account is not listed")
        add(app, key: "bk_acme")
        XCTAssertTrue(labelled(app, acme).waitForExistence(timeout: 20), "the third account is not listed")
        sleep(1)
        snap(app, "2-three-accounts")

        app.buttons["add-sandbox"].tap()
        snap(app, "3-add-menu")
        app.buttons["Boat"].tap()
        connect(app, key: "bk_dray_one")
        let refused = app.staticTexts.matching(NSPredicate(format: "label CONTAINS[c] 'already'")).firstMatch
        XCTAssertTrue(refused.waitForExistence(timeout: 20), "a key the server already holds was not refused")
        snap(app, "4-duplicate-refused")
        app.buttons["Cancel"].tap()

        labelled(app, "Dray 2").tap()
        XCTAssertTrue(app.navigationBars["Dray 2"].waitForExistence(timeout: 10), "the account page is not titled by its name")
        sleep(2)
        snap(app, "5-account-page")
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Sandboxes"].waitForExistence(timeout: 5))
        app.navigationBars.buttons.firstMatch.tap()
        app.buttons["Done"].firstMatch.tap()

        openRunWith(app)
        app.buttons["row.Sandbox"].tap()
        XCTAssertTrue(app.buttons["Boat · Dray 2"].waitForExistence(timeout: 5), "the pick does not name the second account")
        XCTAssertTrue(app.buttons["Boat · \(acme)"].exists)
        snap(app, "6-sandbox-menu")
        app.buttons["Boat · \(acme)"].tap()
        XCTAssertTrue(app.buttons["row.Sandbox"].staticTexts["Boat · \(acme)"].waitForExistence(timeout: 5))
        snap(app, "7-run-with-long")
        app.buttons["row.Sandbox"].tap()
        app.buttons["Boat · Dray 2"].tap()
        XCTAssertTrue(app.buttons["row.Sandbox"].staticTexts["Boat · Dray 2"].waitForExistence(timeout: 5))
        app.buttons["Done"].firstMatch.tap()
        sleep(1)
        snap(app, "8-main-bar")

        app.buttons["Settings"].tap()
        openSandboxes(app)
        remove(app, "Dray 2")
        remove(app, acme)
        XCTAssertTrue(app.buttons["row.boat"].waitForExistence(timeout: 10))
        snap(app, "9-after-remove")
        app.navigationBars.buttons.firstMatch.tap()
        app.buttons["Done"].firstMatch.tap()

        openRunWith(app)
        app.buttons["row.Sandbox"].tap()
        XCTAssertTrue(app.buttons["Boat"].waitForExistence(timeout: 5), "one Boat account is not called just Boat")
        snap(app, "10-menu-after-remove")

        let env = ProcessInfo.processInfo.environment
        guard let url2 = env["DRAY_URL2"], let token2 = env["DRAY_TOKEN2"] else { return }
        app.buttons["Off"].firstMatch.tap()
        XCTAssertTrue(app.buttons["row.Sandbox"].staticTexts["Off"].waitForExistence(timeout: 5), "Off left the sandbox picked")
        app.buttons["Done"].firstMatch.tap()
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url2), .init(name: "token", value: token2), .init(name: "name", value: "Second")]
        // Not `app.open`, which relaunches the app with `-servers ""` and forgets the first server.
        XCUIDevice.shared.system.open(link.url!)
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Open"]
        if allow.waitForExistence(timeout: 2) { allow.tap() }
        XCTAssertTrue(app.buttons["Add"].waitForExistence(timeout: 10), "the link opened no add sheet")
        app.buttons["Add"].tap()
        sleep(3)
        app.buttons["Settings"].tap()
        openSandboxes(app)
        XCTAssertTrue(labelled(app, "Beta").waitForExistence(timeout: 20), "the second server's boat is hidden behind the first's")
        XCTAssertTrue(labelled(app, "Dray").waitForExistence(timeout: 20), "the first server's boat is hidden behind the second's")
        snap(app, "11-two-servers")
        app.navigationBars.buttons.firstMatch.tap()
        app.buttons["Done"].firstMatch.tap()
        // A new server is New task's pick; the GitHub project is on the first.
        app.buttons["Project"].firstMatch.tap()
        app.buttons["row.Server"].tap()
        app.buttons["127.0.0.1"].tap()
        XCTAssertTrue(app.buttons["row.Sandbox"].waitForExistence(timeout: 15), "Run with offers no Sandbox")
        app.buttons["row.Sandbox"].tap()
        XCTAssertTrue(app.buttons["Boat · Beta"].waitForExistence(timeout: 5), "the pick does not list the second server's boat")
        XCTAssertTrue(app.buttons["Boat · Dray"].exists)
        snap(app, "12-two-servers-menu")
        app.buttons["Boat · Beta"].tap()
        XCTAssertTrue(app.buttons["row.Sandbox"].staticTexts["Boat · Beta"].waitForExistence(timeout: 5))
        app.buttons["row.Sandbox"].tap()
        app.buttons["Off"].firstMatch.tap()
        XCTAssertTrue(app.buttons["row.Sandbox"].staticTexts["Off"].waitForExistence(timeout: 5), "Off left the sandbox picked")
    }

    private func pair() throws -> XCUIApplication {
        let env = ProcessInfo.processInfo.environment
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"] else {
            throw XCTSkip("set TEST_RUNNER_DRAY_URL and TEST_RUNNER_DRAY_TOKEN")
        }
        let app = XCUIApplication()
        app.launchArguments = ["-servers", ""]
        app.launch()
        app.buttons["Enter an address"].tap()
        let address = app.textFields["Address"]
        address.tap()
        address.typeText(url)
        let secret = app.textFields["Token"]
        secret.tap()
        secret.typeText(token)
        app.buttons["Add"].tap()
        XCTAssertTrue(app.buttons["Keyboard"].waitForExistence(timeout: 30))
        app.buttons["Settings"].tap()
        return app
    }

    private func openSandboxes(_ app: XCUIApplication) {
        let row = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Sandboxes'")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10), "no Sandboxes row")
        row.tap()
        XCTAssertTrue(app.navigationBars["Sandboxes"].waitForExistence(timeout: 5))
    }

    private func add(_ app: XCUIApplication, key: String) {
        app.buttons["add-sandbox"].tap()
        app.buttons["Boat"].tap()
        connect(app, key: key)
        XCTAssertTrue(app.navigationBars["Sandboxes"].waitForExistence(timeout: 20))
    }

    private func connect(_ app: XCUIApplication, key: String) {
        XCTAssertTrue(app.navigationBars["Connect Boat"].waitForExistence(timeout: 5), "Add sandbox opened no Connect")
        let field = app.secureTextFields.firstMatch
        field.tap()
        field.typeText(key)
        app.navigationBars["Connect Boat"].buttons["Connect"].tap()
    }

    private func remove(_ app: XCUIApplication, _ name: String) {
        labelled(app, name).tap()
        let options = app.buttons["\(name) options"]
        XCTAssertTrue(options.waitForExistence(timeout: 10))
        options.tap()
        app.buttons["Remove"].tap()
        app.buttons["Disconnect"].tap()
        XCTAssertTrue(app.navigationBars["Sandboxes"].waitForExistence(timeout: 15), "the removed account's page stayed open")
        XCTAssertTrue(labelled(app, name).waitForNonExistence(timeout: 10), "\(name) is still listed")
    }

    private func openRunWith(_ app: XCUIApplication) {
        XCTAssertTrue(app.buttons["Project"].firstMatch.waitForExistence(timeout: 10))
        app.buttons["Project"].firstMatch.tap()
        XCTAssertTrue(app.buttons["row.Sandbox"].waitForExistence(timeout: 15), "Run with offers no Sandbox")
    }

    private func labelled(_ app: XCUIApplication, _ label: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", label)).firstMatch
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
