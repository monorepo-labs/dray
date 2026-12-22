import XCTest

/// #1968: a recording is kept until its words are used. A failed read keeps it for Retry, words
/// keep it for Transcribe again, which swaps its words in place, and discarding the task lets it go.
/// The simulator's microphone hears a quiet room, so a proxy in front of a scratch `dray-serve`
/// says the server dictates and answers each read in turn — fails, then three sets of words:
///   node scripts/dictation_proxy.mjs 64970 <serve-port> fail "Add a dark mode toggle" \
///     "Add a dark mode switch to the settings page" "Rename the sidebar header"
///   xcrun simctl privacy <udid> grant microphone com.yogesh.dray.ios
///   TEST_RUNNER_DRAY_URL=ws://127.0.0.1:64970 TEST_RUNNER_DRAY_TOKEN=… xcodebuild test -only-testing:DrayUITests/DictationAgainTests
/// Then on the phone's own model, which the simulator lacks ("Model not available"), so every
/// read fails and Retry must keep the recording each time.
final class DictationAgainTests: XCTestCase {
    func testRetryThenTranscribeAgain() throws {
        let env = ProcessInfo.processInfo.environment
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"] else {
            throw XCTSkip("set TEST_RUNNER_DRAY_URL and TEST_RUNNER_DRAY_TOKEN")
        }
        let app = XCUIApplication()
        // "" is the first server that can transcribe: the proxy's.
        var orb = launch(app, dictation: "", url: url, token: token)
        record(app, orb)

        // The server's first read fails: the recording stays for Retry.
        let retry = app.buttons["Retry"]
        XCTAssertTrue(retry.waitForExistence(timeout: 30), "no Retry after a failed read")
        XCTAssertTrue(labelled(app, "The model crashed").exists)
        snap(app, "1-failed-retry")
        retry.tap()

        let again = app.buttons["Transcribe again"]
        XCTAssertTrue(labelled(app, "Add a dark mode toggle").waitForExistence(timeout: 30), "Retry's words never landed")
        XCTAssertTrue(again.waitForExistence(timeout: 5), "no Transcribe again under the words")
        XCTAssertFalse(retry.exists)
        sleep(1)
        snap(app, "2-retried-words")

        again.tap()
        XCTAssertTrue(labelled(app, "Add a dark mode switch to the settings page").waitForExistence(timeout: 30), "the second read never landed")
        XCTAssertFalse(labelled(app, "Add a dark mode toggle").exists, "the old words stayed beside the new")
        XCTAssertTrue(again.waitForExistence(timeout: 5), "Transcribe again went after one use")
        sleep(1)
        snap(app, "3-transcribed-again")

        // Discarding the task uses its words up: the kept recording and its link go.
        app.buttons["Cancel"].tap()
        app.buttons["Discard"].tap()
        sleep(2)
        XCTAssertFalse(again.exists, "Transcribe again outlived the task")
        snap(app, "4-discarded")

        // The phone's own model, as Settings › Dictation › iPhone picks it. A launch argument
        // outranks what Settings writes, so the pick rides a relaunch.
        app.terminate()
        orb = launch(app, dictation: "apple", url: url, token: token)
        record(app, orb)
        XCTAssertTrue(retry.waitForExistence(timeout: 120), "no Retry after the phone's model failed")
        snap(app, "5-apple-failed-retry")
        retry.tap()
        // Read again, failed again: the file is still the only copy, so Retry is back.
        XCTAssertTrue(retry.waitForExistence(timeout: 120), "Retry lost the recording")
        XCTAssertTrue(app.buttons["Discard"].exists)
        sleep(1)
        snap(app, "6-apple-retried")
        app.buttons["Discard"].tap()
        sleep(2)
    }

    private func launch(_ app: XCUIApplication, dictation: String, url: String, token: String) -> XCUIElement {
        app.launchArguments = ["-servers", "", "-dictation.server", dictation]
        app.launch()
        var link = URLComponents(string: "dray://connect")!
        link.queryItems = [.init(name: "url", value: url), .init(name: "token", value: token), .init(name: "name", value: "Test Mac")]
        app.open(link.url!)
        XCTAssertTrue(app.buttons["Add"].waitForExistence(timeout: 10), "the link opened no add sheet")
        app.buttons["Add"].tap()
        let orb = app.descendants(matching: .any)["orb"]
        XCTAssertTrue(orb.waitForExistence(timeout: 20), "no orb")
        sleep(2)
        return orb
    }

    private func record(_ app: XCUIApplication, _ orb: XCUIElement) {
        orb.tap()
        let done = app.buttons["Done"]
        XCTAssertTrue(done.waitForExistence(timeout: 10), "recording never started")
        sleep(3)
        done.tap()
    }

    private func labelled(_ app: XCUIApplication, _ text: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
    }

    private func snap(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
