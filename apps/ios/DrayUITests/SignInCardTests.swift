import XCTest

/// The sign-in card (#2288), against a real server with real agents. Wants three tasks,
/// each with a card from `dray secret signin` run under its id:
/// "Sign in code" (GitHub, `--code`), "Sign in link" (Vercel, a long host) and "Sign in paste" (Claude, `--paste`).
///   TEST_RUNNER_DRAY_URL=ws://127.0.0.1:… TEST_RUNNER_DRAY_TOKEN=… TEST_RUNNER_DRAY_SIGNIN=1 xcodebuild test -only-testing:DrayUITests/SignInCardTests
final class SignInCardTests: XCTestCase {
    private var app: XCUIApplication!
    private var env: [String: String] { ProcessInfo.processInfo.environment }

    private func pair() throws {
        // A server without the three cards seeded would fail every step, so the run opts in.
        guard env["DRAY_SIGNIN"] == "1" else { throw XCTSkip("no sign-in fixture") }
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"] else { throw XCTSkip("no server") }
        app = XCUIApplication()
        app.launchArguments = ["-servers", "", "-list.hideSessions", "NO"]
        app.launch()
        XCTAssertTrue(app.buttons["Enter an address"].waitForExistence(timeout: 10), "no empty list")
        app.buttons["Enter an address"].tap()
        for (field, text) in [("Address", url), ("Token", token), ("Name", "Scratch")] {
            XCTAssertTrue(app.textFields[field].waitForExistence(timeout: 5), "no \(field) field")
            app.textFields[field].tap()
            app.textFields[field].typeText(text)
        }
        app.buttons["Add"].tap()
    }

    private func open(_ title: String) {
        let row = app.staticTexts[title].firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 20), "no row \(title)")
        row.tap()
    }

    private func back() { app.navigationBars.buttons.element(boundBy: 0).tap() }

    private func button(_ label: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label == %@ OR label ENDSWITH %@", label, ", \(label)")).firstMatch
    }

    private func waitFor(_ text: String, timeout: TimeInterval = 15) -> Bool {
        app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch.waitForExistence(timeout: timeout)
    }

    func testEachKind() throws {
        try pair()

        open("Sign in code")
        XCTAssertTrue(waitFor("Sign in to GitHub"), "no device-code card")
        XCTAssertTrue(app.buttons["Copy 2F14-494A"].exists, "no code")
        sleep(1)
        attach("device")
        app.buttons["Copy"].tap()
        XCTAssertTrue(app.buttons["Copied"].waitForExistence(timeout: 3), "Copy did not turn Copied")
        attach("device-copied")
        button("Done").tap()
        XCTAssertTrue(waitFor("Signed in to GitHub"), "no Signed in line")
        sleep(1)
        attach("device-done")
        back()

        open("Sign in link")
        XCTAssertTrue(waitFor("Sign in to Vercel"), "no link card")
        XCTAssertTrue(button("Open auth.preview-deployments.vercel.com").exists, "no Open with the whole host")
        sleep(1)
        attach("link")
        app.buttons["Decline"].tap()
        XCTAssertTrue(waitFor("Declined to sign in to Vercel"), "no Declined line")
        sleep(1)
        attach("link-declined")
        back()

        open("Sign in paste")
        XCTAssertTrue(waitFor("Sign in to Claude"), "no paste card")
        sleep(1)
        attach("paste")
        let field = app.secureTextFields["Code from Claude"]
        field.tap()
        field.typeText("dummy-code-123")
        attach("paste-filled")
        button("Send").tap()
        XCTAssertTrue(waitFor("Sent the Claude sign-in code"), "no Sent line")
        sleep(1)
        attach("paste-sent")
    }

    private func attach(_ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
