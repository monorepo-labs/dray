import XCTest

/// A passphrase, secret or code field keeps focus and the keyboard through a try (#2565 on the
/// desktop). Against a real `dray-serve` with a passphrase vault, behind `scripts/freeze_proxy.py`,
/// whose `/slow` holds a try open long enough to look at.
///
/// One test a run, since the wrong tries of one count against the next: before each, delete
/// `<DRAY_HOME>/secrets/vault-tries.json` and restart the server, which locks the vault too.
/// `testAddSecret` alone starts with it open: call `unlock_vault` first, then `lock_vault` once the
/// test prints READY.
///   TEST_RUNNER_DRAY_URL=ws://127.0.0.1:<proxy> TEST_RUNNER_DRAY_TOKEN=… TEST_RUNNER_DRAY_SLOW=http://127.0.0.1:<control>
/// Three tasks with a card each: "Vault" asks for the saved DEMO_KEY, "Code" to sign in with `--paste`,
/// and "Group" for GROUP_ID, GROUP_SECRET and DEMO_KEY at once. `DRAY_BOAT_API` names a Boat that refuses keys.
final class SecretFocusTests: XCTestCase {
    private var app: XCUIApplication!
    private var env: [String: String] { ProcessInfo.processInfo.environment }

    private func pair(_ args: [String] = []) throws {
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"], env["DRAY_SLOW"] != nil else { throw XCTSkip("no server") }
        slow(0)
        continueAfterFailure = false
        app = XCUIApplication()
        app.launchArguments = ["-servers", "", "-list.hideSessions", "NO"] + args
        app.launch()
        XCTAssertTrue(app.buttons["Enter an address"].waitForExistence(timeout: 10), "no empty list")
        app.buttons["Enter an address"].tap()
        for (field, text) in [("Address", url), ("Token", token), ("Name", "Scratch")] {
            XCTAssertTrue(app.textFields[field].waitForExistence(timeout: 5), "no \(field) field")
            app.textFields[field].tap()
            app.textFields[field].typeText(text)
        }
        app.buttons["Add"].tap()
        let row = app.staticTexts.matching(NSPredicate(format: "label IN %@", ["Vault", "Code", "Group"])).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 20), "never connected")
        continueAfterFailure = true
    }

    private func open(_ title: String) throws {
        try pair()
        let row = app.staticTexts[title].firstMatch
        for _ in 0..<4 where !(row.exists && row.frame.maxY < app.frame.height * 0.6) { app.swipeUp(velocity: .slow) }
        row.tap()
    }

    /// Holds every frame the server sends, so a try stays out for `ms`.
    private func slow(_ ms: Int) {
        let done = expectation(description: "slow")
        URLSession.shared.dataTask(with: URL(string: "\(env["DRAY_SLOW"]!)/slow?ms=\(ms)")!) { _, _, _ in done.fulfill() }.resume()
        wait(for: [done], timeout: 5)
    }

    private func count(_ field: XCUIElement) -> Int { (field.value as? String)?.filter { $0 == "•" }.count ?? 0 }

    /// The field has the caret, the keyboard is up, and it holds `n` characters.
    private func held(_ field: XCUIElement, _ n: Int, _ when: String) {
        let focus = field.value(forKey: "hasKeyboardFocus") as? Bool ?? false
        let up = app.keyboards.firstMatch.exists
        print("HELD \(when): focus=\(focus) keyboard=\(up) count=\(count(field))")
        XCTAssertTrue(focus, "\(when): lost focus")
        XCTAssertTrue(up, "\(when): the keyboard went")
        XCTAssertEqual(count(field), n, "\(when): characters")
        attach(when)
    }

    /// Above the keyboard and on the screen.
    private func inView(_ text: XCUIElement, _ when: String) {
        guard app.keyboards.firstMatch.exists else { return }
        // The keyboard is drawn from 17pt above the frame it gives.
        let top = app.keyboards.firstMatch.frame.minY - 17
        print("VIEW \(when): error=\(text.frame) keyboard=\(top)")
        XCTAssertLessThanOrEqual(text.frame.maxY, top, "\(when): the error is under the keyboard")
        XCTAssertGreaterThanOrEqual(text.frame.minY, 100, "\(when): the error is off the top")
    }

    private func says(_ text: String) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label CONTAINS[c] %@", text)).firstMatch
    }

    /// Wrong tries by Return and by `button` in turn, `byKey` saying which is first, typing on after each: the fifth starts the wait, and the sixth is made into it.
    private func tries(_ field: XCUIElement, _ button: String, byKey first: Bool) {
        XCTAssertTrue(field.waitForExistence(timeout: 15), "no field")
        field.tap()
        field.typeText("not it")
        var n = 6
        for i in 1...6 {
            let byKey = (i % 2 == 1) == first
            slow(i <= 2 ? 3000 : 400)
            if byKey { app.typeText("\n") } else { app.buttons[button].firstMatch.tap() }
            if i <= 2 {
                held(field, n, "try \(i), out")
                // Typing on while it is out is turned down, and leaves nothing behind.
                app.typeText("zz")
            }
            let answer = i < 5 ? app.images["Wrong passphrase"] : says("too many")
            XCTAssertTrue(answer.waitForExistence(timeout: 15), "try \(i): no answer")
            slow(0)
            sleep(1)
            held(field, n, "try \(i), \(byKey ? "Return" : "button")")
            inView(answer, "try \(i)")
            app.typeText("x")
            n += 1
            held(field, n, "typing on after try \(i)")
        }
    }

    func testSecretCard() throws {
        try open("Vault")
        tries(app.secureTextFields["Vault passphrase"], "Unlock and share", byKey: true)
    }

    func testSettingsVault() throws {
        try pair()
        app.buttons["Settings"].firstMatch.tap()
        app.buttons["Vault"].firstMatch.tap()
        // In a scroll view, which the list behind the sheet, with a card's own field, is not.
        tries(app.scrollViews.secureTextFields["Vault passphrase"], "Unlock", byKey: false)
    }

    /// A code out for the agent, by Return: nothing is typed into it meanwhile, and the card closes with its keyboard.
    func testCode() throws {
        try open("Code")
        let field = app.secureTextFields["Code from Claude"]
        XCTAssertTrue(field.waitForExistence(timeout: 15), "no code card")
        field.tap()
        field.typeText("abc123")
        slow(3000)
        app.typeText("\n")
        held(field, 6, "code, out")
        app.typeText("zz")
        held(field, 6, "code, typed on")
        slow(0)
        XCTAssertTrue(field.waitForNonExistence(timeout: 15), "the card stayed")
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 5), "the keyboard stayed with no field")
    }

    /// Return goes on to a field still empty; then wrong passphrases into the wait, whose words sit under Share.
    func testGroup() throws {
        try open("Group")
        group()
    }

    /// The same card under its row in the list, whose foot the dock covers.
    func testGroupInList() throws {
        try pair()
        let pass = app.secureTextFields["GROUP_SECRET"]
        for _ in 0..<4 where !(pass.exists && pass.frame.maxY < app.frame.height * 0.6) { app.swipeUp(velocity: .slow) }
        group()
    }

    private func group() {
        let id = app.secureTextFields["GROUP_ID"], secret = app.secureTextFields["GROUP_SECRET"]
        XCTAssertTrue(id.waitForExistence(timeout: 15), "no group card")
        id.tap()
        id.typeText("one\n")
        held(secret, 0, "Return in the first")
        app.typeText("three")
        held(secret, 5, "typed in the second")
        let card = app.secureTextFields.matching(identifier: "Vault passphrase")
        let pass = card.element(boundBy: card.count - 1)
        pass.tap()
        pass.typeText("not it")
        for i in 1...5 {
            app.typeText("\n")
            let answer = i < 5 ? app.images["Wrong passphrase"] : says("too many")
            XCTAssertTrue(answer.waitForExistence(timeout: 15), "group \(i): no answer")
            sleep(1)
            held(pass, 5 + i, "group, try \(i)")
            inView(answer, "group, try \(i)")
            app.typeText("x")
        }
        held(pass, 11, "group, typed on")
    }

    /// A Boat key refused, by the button and by Return.
    func testSandboxKey() throws {
        try pair()
        app.buttons["Settings"].firstMatch.tap()
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Sandboxes'")).firstMatch.tap()
        let boat = app.switches["switch.boat"]
        XCTAssertTrue(boat.waitForExistence(timeout: 15), "no Boat")
        sleep(2)
        boat.tap()
        let field = app.scrollViews.secureTextFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5), "no Connect sheet")
        sleep(1)
        field.typeText("bk_no")
        for (i, byKey) in [false, true].enumerated() {
            slow(3000)
            if byKey { app.typeText("\n") } else { app.navigationBars.buttons["Connect"].tap() }
            held(field, 5 + i, "key \(i + 1), out")
            slow(0)
            XCTAssertTrue(app.navigationBars.buttons["Connect"].waitForExistence(timeout: 20), "no answer")
            sleep(1)
            held(field, 5 + i, "key \(i + 1), refused")
            app.typeText("x")
            held(field, 6 + i, "key \(i + 1), typed on")
        }
    }

    /// Settings' Add secret, refused: the vault is open until READY, when the script locks it under the sheet.
    func testAddSecret() throws {
        try pair()
        app.buttons["Settings"].firstMatch.tap()
        app.buttons["Vault"].firstMatch.tap()
        app.buttons["Add secret"].firstMatch.tap()
        let name = app.textFields["Name"], field = app.secureTextFields["Value"]
        XCTAssertTrue(name.waitForExistence(timeout: 5), "no sheet")
        name.tap()
        name.typeText("OTHER_KEY")
        field.tap()
        field.typeText("abc")
        print("READY")
        sleep(5)
        slow(3000)
        app.navigationBars.buttons["Save"].tap()
        held(field, 3, "add, out")
        slow(0)
        let answer = says("is locked")
        XCTAssertTrue(answer.waitForExistence(timeout: 15), "no answer")
        sleep(1)
        held(field, 3, "add, refused")
        inView(answer, "add")
        app.typeText("x")
        held(field, 4, "add, typed on")
    }

    /// A Linear key refused.
    func testLinearKey() throws {
        try pair(["-issues.tracker", "linear"])
        app.buttons["Issues"].firstMatch.tap()
        let field = app.secureTextFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 20), "no Connect Linear")
        field.tap()
        field.typeText("lin_no")
        slow(3000)
        app.buttons["Connect"].firstMatch.tap()
        held(field, 6, "Linear, out")
        slow(0)
        let connect = app.buttons["Connect"].firstMatch
        XCTAssertTrue(connect.waitForExistence(timeout: 20), "no answer")
        sleep(1)
        held(field, 6, "Linear, refused")
        app.typeText("x")
        held(field, 7, "Linear, typed on")
    }

    private func attach(_ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
