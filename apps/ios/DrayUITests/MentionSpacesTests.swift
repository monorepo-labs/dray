import XCTest

/// #2434: files whose names hold spaces, picked with `@`, sent to a real agent that reads them,
/// and opened from the sent message. Run against a `dray-serve` with a Claude Code session in a
/// folder holding `docs/my file.md`, `docs/Notes 1.54.58\u{202f}PM.txt` and `take #2.ts`, each with one
/// secret word in it:
///   TEST_RUNNER_DRAY_URL=ws://127.0.0.1:… TEST_RUNNER_DRAY_TOKEN=… TEST_RUNNER_DRAY_TASK="Secret words" \
///   TEST_RUNNER_DRAY_PROJECT=/private/tmp/… TEST_RUNNER_DRAY_WORDS=heron,quartz,walnut xcodebuild test …
final class MentionSpacesTests: XCTestCase {
    private var env: [String: String] { ProcessInfo.processInfo.environment }

    func testPickSendReadAndOpen() throws {
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"], let task = env["DRAY_TASK"],
              let project = env["DRAY_PROJECT"], let words = env["DRAY_WORDS"]?.split(separator: ",").map(String.init) else {
            throw XCTSkip("set TEST_RUNNER_DRAY_URL, _TOKEN, _TASK, _PROJECT and _WORDS")
        }
        // A viewer slow to draw would otherwise be read as the next file's.
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-servers", ""]
        app.launch()
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Test server")]
        app.open(link.url!)
        XCTAssertTrue(app.buttons["Add"].waitForExistence(timeout: 60), "the link opened no add sheet")
        app.buttons["Add"].tap()
        let row = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", task)).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 60), "no session row")
        row.tap()
        XCTAssertTrue(app.dock.waitForExistence(timeout: 60), "the session opened no dock")

        app.buttons["Keyboard"].tap()
        let editor = app.textViews.firstMatch
        XCTAssertTrue(editor.waitForExistence(timeout: 20), "the keyboard opened no sheet")
        // A fresh simulator's slide-to-type tip covers the keyboard.
        if app.buttons["Continue"].waitForExistence(timeout: 2) { app.buttons["Continue"].tap() }

        editor.typeText("Read all three files and say the secret word in each: @my")
        pick("my file.md", in: app)
        XCTAssertEqual(editor.value as? String, "Read all three files and say the secret word in each: @\"docs/my file.md\" ")
        // A quote typed by hand searches on past the space, curly as the keyboard makes it.
        editor.typeText("@\"Notes 1.54")
        snap(app, "1-open-quote")
        pick("Notes 1.54.58", in: app)
        XCTAssertEqual(editor.value as? String,
                       "Read all three files and say the secret word in each: @\"docs/my file.md\" @\"docs/Notes 1.54.58\u{202f}PM.txt\" ")
        snap(app, "2-picked")
        editor.typeText("\nAttached file: \(project)/take #2.ts")
        app.buttons["Done"].tap()
        app.buttons["Send"].tap()

        let later = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Don’t Allow"]
        if later.waitForExistence(timeout: 5) { later.tap() }
        for word in words {
            let said = app.staticTexts.matching(NSPredicate(format: "label CONTAINS[c] %@", word)).firstMatch
            XCTAssertTrue(said.waitForExistence(timeout: 60), "the agent never said \(word)")
        }
        // Past three lines the bubble clamps, and the last file is under it.
        if app.buttons["Show more"].exists { app.buttons["Show more"].tap() }
        XCTAssertTrue(app.buttons["Show less"].waitForExistence(timeout: 20))
        snap(app, "3-sent")

        for (i, name) in ["my file.md", "Notes 1.54.58\u{202f}PM.txt", "take #2.ts"].enumerated() {
            let file = app.links["@" + name]
            XCTAssertTrue(file.waitForExistence(timeout: 20), "no link for \(name)")
            file.tap()
            let shown = app.textViews.matching(NSPredicate(format: "label CONTAINS %@", words[i])).firstMatch
            XCTAssertTrue(shown.waitForExistence(timeout: 60), "\(name) did not open on its text")
            snap(app, "4-opened-\(i)")
            app.buttons["QLOverlayDoneButtonAccessibilityIdentifier"].tap()
            XCTAssertTrue(shown.waitForNonExistence(timeout: 20), "\(name) did not close")
        }
    }

    private func pick(_ name: String, in app: XCUIApplication) {
        let row = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", name)).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 60), "no row for \(name)")
        snap(app, "0-rows-\(name)")
        row.tap()
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
