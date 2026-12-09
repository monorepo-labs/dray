import XCTest

extension XCUIApplication {
    /// The session dock's reply by keyboard: open the sheet, type, back to the dock, Send.
    func reply(_ text: String) {
        buttons["Keyboard"].tap()
        let editor = textViews.firstMatch
        XCTAssertTrue(editor.waitForExistence(timeout: 5), "the keyboard opened no sheet")
        editor.typeText(text)
        buttons["Done"].tap()
        buttons["Send"].tap()
    }

    /// Settings' Add server opens on the scanner; its Cancel lands on the form.
    func skipScanner() {
        XCTAssertTrue(navigationBars["Scan QR code"].waitForExistence(timeout: 5), "Add server opened no scanner")
        navigationBars["Scan QR code"].buttons["Cancel"].tap()
        XCTAssertTrue(textFields["Address"].waitForExistence(timeout: 5), "cancelling the scanner left no form")
    }

    /// The session dock, drawn once the session is open.
    var dock: XCUIElement { buttons["Keyboard"] }
}
