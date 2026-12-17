import XCTest

/// New task on a machine without the project (#2251's port): the Server menu names every paired
/// machine, one lacking the GitHub project reads "Project not here yet", and a send there clones
/// it first. Against two live servers the first holding `yogesh` (private) and
/// `yogesharc` (public), the second holding neither:
///   TEST_RUNNER_DRAY_A_URL=ws://… TEST_RUNNER_DRAY_B_URL=ws://… TEST_RUNNER_DRAY_TOKEN=… TEST_RUNNER_DRAY_B_TOKEN=… (each server its own, or the app reads one server)
///   TEST_RUNNER_DRAY_ATTACH=blocked (the second's gh signed out) or clone (signed in) xcodebuild test …
final class AttachOnSendTests: XCTestCase {
    func testMachineWithoutTheProject() throws {
        let env = ProcessInfo.processInfo.environment
        guard let a = env["DRAY_A_URL"], let b = env["DRAY_B_URL"], let token = env["DRAY_TOKEN"], let tokenB = env["DRAY_B_TOKEN"], let mode = env["DRAY_ATTACH"] else {
            throw XCTSkip("set TEST_RUNNER_DRAY_A_URL, _B_URL, _TOKEN and _ATTACH")
        }
        let app = XCUIApplication()
        app.launchArguments = ["-servers", "", "-new.project", "yogesh", "-new.harness", "claude_code",
                               "-new.models", "{claude_code = haiku;}", "-new.efforts", "{haiku = low;}", "-new.worktree", "NO"]
        app.launch()
        XCTAssertTrue(app.staticTexts["Connect a server"].waitForExistence(timeout: 30))
        pair(app, a, "Mac", token)
        XCTAssertTrue(app.staticTexts["yogesh"].firstMatch.waitForExistence(timeout: 30), "Mac never connected")
        let later = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Don’t Allow"]
        if later.waitForExistence(timeout: 5) { later.tap() }
        // Typed in, not a second link: opening one relaunches the app, which drops the first server.
        app.buttons["Settings"].tap()
        app.staticTexts["Add server"].tap()
        app.skipScanner()
        for (field, text) in [("Address", b), ("Token", tokenB), ("Name", "devbox")] {
            app.textFields[field].tap()
            app.textFields[field].typeText(text)
        }
        app.buttons["Add"].tap()
        XCTAssertTrue(app.staticTexts["devbox"].waitForExistence(timeout: 10), "devbox was not added")
        sleep(3)
        app.buttons["Done"].tap()
        sleep(1)

        app.buttons["Machine"].firstMatch.tap()
        let server = app.buttons["row.Server"].firstMatch
        XCTAssertTrue(server.waitForExistence(timeout: 10))
        server.tap()
        let devbox = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'devbox'")).firstMatch
        XCTAssertTrue(devbox.waitForExistence(timeout: 5), "no devbox in the Server menu")
        snap(app, "1-menu")
        devbox.tap()
        XCTAssertTrue(app.staticTexts["Project not here yet"].waitForExistence(timeout: 5))
        sleep(2)
        snap(app, "2-picked")

        if mode == "blocked" {
            let signIn = app.buttons["Sign in to GitHub"].firstMatch
            XCTAssertTrue(signIn.waitForExistence(timeout: 15), "no sign-in on a signed-out machine")
            signIn.tap()
            XCTAssertTrue(app.staticTexts["Waiting for GitHub"].waitForExistence(timeout: 60), "the sign-in never started")
            snap(app, "3-signin")
            app.buttons["Close"].tap()
            sleep(2)
            // A public repo clones over plain https, so a signed-out machine takes it.
            app.buttons["row.Server"].firstMatch.tap()
            app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Mac'")).firstMatch.tap()
            app.buttons["row.Project"].firstMatch.tap()
            app.buttons["yogesharc"].firstMatch.tap()
            app.buttons["row.Server"].firstMatch.tap()
            app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'devbox'")).firstMatch.tap()
            XCTAssertTrue(app.staticTexts["Project not here yet"].waitForExistence(timeout: 5))
            sleep(3)
            XCTAssertFalse(app.buttons["Sign in to GitHub"].exists, "a public repo was blocked")
            snap(app, "4-public")
            app.buttons["Done"].firstMatch.tap()
            app.buttons["Keyboard"].tap()
            app.typeText("hi")
            app.buttons["Done"].firstMatch.tap()
            sleep(1)
            snap(app, "5-dock-public")
            return
        }

        app.buttons["Done"].firstMatch.tap()
        app.buttons["Keyboard"].tap()
        let prompt = "Reply with the single word hi."
        app.typeText(prompt)
        app.buttons["Done"].firstMatch.tap()
        let start = app.buttons["Start task"].firstMatch
        XCTAssertTrue(start.waitForExistence(timeout: 10))
        XCTAssertTrue(start.isEnabled, "Start held on a machine that can clone")
        snap(app, "3-ready")
        start.tap()
        snap(app, "4-cloning")
        XCTAssertTrue(app.staticTexts[prompt].firstMatch.waitForExistence(timeout: 180), "the task never opened")
        sleep(15)
        snap(app, "5-task")
    }

    private func pair(_ app: XCUIApplication, _ url: String, _ name: String, _ token: String) {
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: name)]
        app.open(link.url!)
        XCTAssertTrue(app.buttons["Add"].waitForExistence(timeout: 10), "the link opened no add sheet")
        app.buttons["Add"].tap()
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
