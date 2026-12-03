import XCTest

/// Three desktop features on a real session (#1831): the auto-continue switch, `/` and `@`
/// in the reply sheet, and Cancel on the newest queued message. Run against a `dray-serve`
/// holding a Claude Code session in a repo with `src/main.ts` and a `build.sh` taking 45s, its
/// index entry given a `continueAt` an hour or more away before the server started, and an fx
/// session in the same repo:
///   TEST_RUNNER_DRAY_URL=ws://127.0.0.1:… TEST_RUNNER_DRAY_TOKEN=… TEST_RUNNER_DRAY_TASK="Read the main file" \
///   TEST_RUNNER_DRAY_QUEUE_TASK="Queue on fx" xcodebuild test …
final class ComposerAssistTests: XCTestCase {
    private var env: [String: String] { ProcessInfo.processInfo.environment }

    func testAutoContinueSlashMentionAndCancelQueued() throws {
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"], let task = env["DRAY_TASK"],
              let queueTask = env["DRAY_QUEUE_TASK"] else {
            throw XCTSkip("set TEST_RUNNER_DRAY_URL, _TOKEN, _TASK and _QUEUE_TASK")
        }
        let app = XCUIApplication()
        app.launchArguments = ["-servers", ""]
        app.launch()
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Test server")]
        app.open(link.url!)
        let add = app.buttons["Add"]
        XCTAssertTrue(add.waitForExistence(timeout: 10), "the link opened no add sheet")
        add.tap()
        func any(_ label: String) -> XCUIElement {
            app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", label)).firstMatch
        }
        let row = any(task)
        XCTAssertTrue(row.waitForExistence(timeout: 20), "no session row")
        row.tap()
        XCTAssertTrue(app.dock.waitForExistence(timeout: 15), "the session opened no dock")

        // Auto-continue: on, cancelled, back on.
        XCTAssertTrue(any("Continues automatically at").waitForExistence(timeout: 10), "no auto-continue line")
        snap(app, "1-auto-continue-on")
        app.buttons["Cancel"].tap()
        XCTAssertTrue(app.buttons["Continue when limit resets"].waitForExistence(timeout: 10), "Cancel did not turn it off")
        snap(app, "2-auto-continue-off")
        app.buttons["Continue when limit resets"].tap()
        XCTAssertTrue(any("Continues automatically at").waitForExistence(timeout: 10), "it did not come back on")

        // `/` lists the session's commands, filtered as typed; a pick replaces the word.
        app.buttons["Keyboard"].tap()
        let editor = app.textViews.firstMatch
        XCTAssertTrue(editor.waitForExistence(timeout: 5), "the keyboard opened no sheet")
        // A fresh simulator's slide-to-type tip covers the keyboard.
        if app.buttons["Continue"].waitForExistence(timeout: 2) { app.buttons["Continue"].tap() }
        editor.typeText("/")
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label BEGINSWITH '/'")).firstMatch.waitForExistence(timeout: 20),
                      "no command rows")
        snap(app, "3-slash-open")
        editor.typeText("comp")
        let compact = app.buttons.matching(NSPredicate(format: "label BEGINSWITH '/compact'")).firstMatch
        XCTAssertTrue(compact.waitForExistence(timeout: 5), "no /compact row")
        snap(app, "4-slash-filtered")
        compact.tap()
        XCTAssertEqual(editor.value as? String, "/compact ")
        editor.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 9))

        // `@` searches the project's files; a pick writes the path.
        editor.typeText("Look at @mai")
        let file = app.buttons.matching(NSPredicate(format: "label CONTAINS 'main.ts'")).firstMatch
        XCTAssertTrue(file.waitForExistence(timeout: 10), "no file row")
        snap(app, "5-mention-open")
        file.tap()
        XCTAssertEqual(editor.value as? String, "Look at @src/main.ts ")
        snap(app, "6-mention-picked")
        editor.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 21))
        app.buttons["Done"].tap()

        // Two prompts queued behind a 45s build; Cancel takes the newest back into the reply. On fx:
        // Claude Code takes a mid-turn prompt at once, so its queue is never held long enough to cancel.
        app.navigationBars.buttons.element(boundBy: 0).tap()
        let queueRow = any(queueTask)
        XCTAssertTrue(queueRow.waitForExistence(timeout: 10), "no queue session row")
        queueRow.tap()
        XCTAssertTrue(app.dock.waitForExistence(timeout: 15), "the queue session opened no dock")
        app.reply("Run ./build.sh in the foreground and tell me its last line.")
        XCTAssertTrue(app.buttons["Stop"].waitForExistence(timeout: 30), "the turn never started")
        sleep(3)
        app.reply("Then tell me what util.ts exports.")
        app.reply("And count the lines in README.md.")
        let cancel = app.buttons["Cancel queued message"]
        XCTAssertTrue(cancel.waitForExistence(timeout: 10), "no Cancel on the queued message")
        XCTAssertEqual(app.buttons.matching(identifier: "Cancel queued message").count, 1, "Cancel shows on more than the newest")
        snap(app, "7-queued")
        cancel.tap()
        XCTAssertTrue(any("And count the lines").waitForExistence(timeout: 5))
        sleep(1)
        XCTAssertEqual(app.staticTexts.matching(NSPredicate(format: "label == 'Queued'")).count, 1, "the newest is still queued")
        snap(app, "8-cancelled")
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
