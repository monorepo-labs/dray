import XCTest

/// A passphrase vault on the phone (#2284), against a real `dray-serve` on a home of its own.
/// Each test opens the task `TEST_RUNNER_DRAY_TITLE`, whose card the script before it raised with
/// `dray secret request` under that task's id, the vault set or locked first as the test names.
///   TEST_RUNNER_DRAY_URL=ws://127.0.0.1:… TEST_RUNNER_DRAY_TOKEN=… TEST_RUNNER_DRAY_PASS=<throwaway passphrase>
final class VaultTests: XCTestCase {
    private var app: XCUIApplication!
    private var env: [String: String] { ProcessInfo.processInfo.environment }
    private var pass: String { env["DRAY_PASS"] ?? "" }

    private func pair() throws {
        guard let url = env["DRAY_URL"], let token = env["DRAY_TOKEN"], !pass.isEmpty else { throw XCTSkip("no server") }
        continueAfterFailure = false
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

    private func openTask() throws {
        try pair()
        let row = app.staticTexts[env["DRAY_TITLE"] ?? "Vault"].firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 20), "no task row")
        row.tap()
    }

    /// Types over whatever the field holds.
    private func fill(_ label: String, _ text: String) {
        let field = app.secureTextFields[label]
        XCTAssertTrue(field.waitForExistence(timeout: 15), "no \(label) field")
        field.tap()
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 40) + text)
    }

    private func button(_ label: String) -> XCUIElement { app.buttons[label].firstMatch }

    private func says(_ text: String, timeout: TimeInterval = 15) -> Bool {
        app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch.waitForExistence(timeout: timeout)
    }

    private func saveToVault() { app.switches["Save to Vault"].firstMatch.tap() }

    /// No passphrase yet: a one-time value asks for none, a kept one for a new passphrase and its repeat.
    func testFirstSave() throws {
        try openTask()
        fill("DEMO_KEY", "made-up-value-1")
        XCTAssertFalse(app.secureTextFields["New vault passphrase"].exists, "a one-time value asked for a passphrase")
        XCTAssertTrue(button("Share").isEnabled)
        attach("one-time")
        saveToVault()
        XCTAssertTrue(app.secureTextFields["New vault passphrase"].waitForExistence(timeout: 5), "no New passphrase")
        XCTAssertFalse(button("Share").isEnabled, "Share before a passphrase")
        attach("first-save")
        fill("New vault passphrase", pass + "\n")
        app.typeText("something else")
        XCTAssertTrue(says("Passphrases differ", timeout: 5), "Return did not reach Repeat, or no word on the difference")
        XCTAssertFalse(button("Share").isEnabled, "Share with passphrases that differ")
        attach("passphrases-differ")
        fill("Repeat passphrase", pass)
        XCTAssertTrue(button("Share").isEnabled)
        button("Share").tap()
        XCTAssertTrue(says("on this machine"), "no Saved line")
        sleep(1)
        attach("first-saved")
    }

    /// Locked, saving a pasted one: a wrong passphrase, then the right one.
    func testSaveLocked() throws {
        try openTask()
        fill("NEW_KEY", "made-up-value-2")
        XCTAssertFalse(app.secureTextFields["Vault passphrase"].exists, "a one-time value asked for a passphrase")
        saveToVault()
        XCTAssertTrue(app.secureTextFields["Vault passphrase"].waitForExistence(timeout: 5), "no passphrase field")
        attach("locked-saving")
        fill("Vault passphrase", "not the passphrase")
        button("Share").tap()
        XCTAssertTrue(app.images["Wrong passphrase"].waitForExistence(timeout: 15), "no wrong mark")
        attach("locked-saving-wrong")
        fill("Vault passphrase", pass)
        button("Share").tap()
        XCTAssertTrue(says("on this machine"), "no Saved line")
    }

    /// Locked, with DEMO_KEY saved behind it: a wrong passphrase, then Unlock and share.
    func testSavedLocked() throws {
        try openTask()
        XCTAssertTrue(button("Unlock and share").waitForExistence(timeout: 15), "no Unlock and share")
        XCTAssertFalse(app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Use saved")).firstMatch.exists, "Use saved behind a lock")
        XCTAssertEqual(button("Unlock and share").frame.midY, button("Paste a new one").frame.midY, accuracy: 1, "the buttons left one row")
        sleep(1)
        attach("locked-saved")
        fill("Vault passphrase", "not the passphrase")
        button("Unlock and share").tap()
        XCTAssertTrue(app.images["Wrong passphrase"].waitForExistence(timeout: 15), "no wrong mark")
        attach("wrong-passphrase")
        fill("Vault passphrase", pass)
        button("Unlock and share").tap()
        XCTAssertTrue(says("Used saved"), "no Used saved line")
        sleep(1)
        attach("unlocked-shared")
    }

    /// Locked, asked for `DEMO` with DEMO_KEY the nearest saved and NEW_KEY beside it: the card
    /// says which it shares, and another can be picked first.
    func testNearMatchLocked() throws {
        try openTask()
        let pick = button("Use saved DEMO_KEY, or pick another")
        XCTAssertTrue(pick.waitForExistence(timeout: 15), "the card does not say which one it shares")
        sleep(1)
        attach("near-match-locked")
        pick.tap()
        button("NEW_KEY").tap()
        XCTAssertTrue(button("Use saved NEW_KEY, or pick another").waitForExistence(timeout: 5), "the pick did not move")
        fill("Vault passphrase", pass)
        button("Unlock and share").tap()
        XCTAssertTrue(says("Used saved"), "no Used saved line")
        sleep(1)
        attach("near-match-shared")
    }

    /// Locked, three names in one card, DEMO_KEY among them saved: one passphrase for all.
    func testSeveralNames() throws {
        try openTask()
        fill("GROUP_ID", "made-up-id")
        fill("GROUP_SECRET", "made-up-secret")
        XCTAssertEqual(app.secureTextFields.matching(NSPredicate(format: "label == %@", "Vault passphrase")).count, 1, "asked more than once")
        attach("several-names")
        fill("Vault passphrase", pass)
        // The field's Return, so the keyboard over Share is no matter.
        app.typeText("\n")
        XCTAssertTrue(says("Used saved"), "card did not close")
        sleep(1)
        attach("several-shared")
    }

    /// An Unlock vault card an older build left behind.
    func testUnlockCard() throws {
        try openTask()
        XCTAssertTrue(says("Unlock vault"), "no Unlock vault card")
        sleep(1)
        attach("unlock-card")
        fill("Vault passphrase", "not the passphrase")
        button("Unlock").tap()
        XCTAssertTrue(app.images["Wrong passphrase"].waitForExistence(timeout: 15), "no wrong mark")
        attach("unlock-card-wrong")
        fill("Vault passphrase", pass)
        button("Unlock").tap()
        XCTAssertTrue(app.staticTexts["Unlock vault"].waitForNonExistence(timeout: 15), "the card stayed")
        sleep(1)
        attach("unlock-card-closed")
    }

    /// Locked: the server's row and page say so, Vault dims its names and unlocks.
    func testSettings() throws {
        try pair()
        XCTAssertTrue(app.staticTexts[env["DRAY_TITLE"] ?? "Vault"].firstMatch.waitForExistence(timeout: 20), "never connected")
        button("Settings").tap()
        XCTAssertTrue(says("Vault locked", timeout: 10), "the server's row does not say it")
        sleep(1)
        attach("settings-server-row")
        app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "Vault locked")).firstMatch.tap()
        XCTAssertTrue(app.secureTextFields["Vault passphrase"].waitForExistence(timeout: 5), "no field on the server's page")
        sleep(1)
        attach("settings-server-page")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        button("Vault").tap()
        XCTAssertTrue(app.staticTexts["DEMO_KEY"].waitForExistence(timeout: 10), "names hidden while locked")
        XCTAssertFalse(app.buttons["DEMO_KEY options"].exists, "a locked name still has its menu")
        XCTAssertFalse(button("Add secret").isEnabled, "Add while locked")
        sleep(1)
        attach("settings-vault-locked")
        fill("Vault passphrase", pass)
        button("Unlock").tap()
        XCTAssertTrue(app.buttons["DEMO_KEY options"].waitForExistence(timeout: 15), "the names stayed dim")
        sleep(1)
        attach("settings-vault-open")
    }

    /// A vault with no passphrase, first saved into from Settings › Vault. No card may be open: the
    /// list behind the sheet would hold the same fields.
    func testFirstSaveFromSettings() throws {
        try pair()
        XCTAssertTrue(app.staticTexts[env["DRAY_TITLE"] ?? "Vault"].firstMatch.waitForExistence(timeout: 20), "never connected")
        button("Settings").tap()
        button("Vault").tap()
        XCTAssertTrue(says("None saved yet.", timeout: 10), "the vault is not empty")
        button("Add secret").tap()
        let name = app.textFields["Name"]
        XCTAssertTrue(name.waitForExistence(timeout: 5), "no Name field")
        name.typeText("DEMO_KEY")
        fill("Value", "made-up-value-1")
        fill("New vault passphrase", pass)
        XCTAssertFalse(app.navigationBars.buttons["Save"].isEnabled, "Save before the repeat")
        fill("Repeat passphrase", pass)
        sleep(1)
        attach("settings-first-save")
        app.navigationBars.buttons["Save"].tap()
        XCTAssertTrue(app.buttons["DEMO_KEY options"].waitForExistence(timeout: 15), "not saved")
    }

    /// `TEST_RUNNER_DRAY_URL` a `ws://` address that is not loopback by the rule, like `[::ffff:127.0.0.1]`:
    /// the passphrase never leaves. iOS itself blocks `0.0.0.0`.
    func testPlainAddressRefused() throws {
        try openTask()
        XCTAssertTrue(button("Unlock and share").waitForExistence(timeout: 15), "no Unlock and share")
        fill("Vault passphrase", pass)
        button("Unlock and share").tap()
        XCTAssertTrue(says("unencrypted address"), "sent over plain text")
        sleep(1)
        attach("plain-address")
    }

    private func attach(_ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
