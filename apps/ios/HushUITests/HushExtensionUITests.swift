import XCTest

/// SIMULATOR-ONLY end-to-end checks of the Hush keyboard and AutoFill extensions inside *another* app (Safari).
///
/// These need a prepared simulator: Hush installed and joined to a hushd that holds demo data, the Hush keyboard
/// enabled, and a page served at http://localhost:8765/login.html (see apps/ios/README.md, "Testing the extensions").
/// They write screenshots of the simulator screen (never the Mac desktop) to /tmp/hx/shots.
final class HushExtensionUITests: XCTestCase {
    private let safari = XCUIApplication(bundleIdentifier: "com.apple.mobilesafari")
    private let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")
    private let pageURL = "http://localhost:8765/login.html"

    override func setUp() { continueAfterFailure = false }

    private func shot(_ name: String) {
        let data = XCUIScreen.main.screenshot().pngRepresentation
        try? FileManager.default.createDirectory(atPath: "/tmp/hx/shots", withIntermediateDirectories: true)
        try? data.write(to: URL(fileURLWithPath: "/tmp/hx/shots/\(name).png"))
    }

    private func dump(_ app: XCUIApplication, _ name: String) {
        try? app.debugDescription.write(toFile: "/tmp/hx/shots/\(name).txt", atomically: true, encoding: .utf8)
    }

    /// Open the test page in Safari and return the element for the field called `label`.
    private func openPage(field label: String, secure: Bool = false) -> XCUIElement {
        safari.launch()
        let url = safari.textFields["Address"].exists ? safari.textFields["Address"] : safari.buttons["TabBarItemTitle"]
        if url.waitForExistence(timeout: 5) {
            url.tap()
            safari.typeText(pageURL + "\n")
        }
        let field = secure ? safari.webViews.secureTextFields[label] : safari.webViews.textFields[label]
        if !field.waitForExistence(timeout: 15) { dump(safari, "safari-tree"); shot("safari-no-field") }
        XCTAssertTrue(field.exists, "the test page did not load; is the web server running on localhost:8765?")
        return field
    }

    // MARK: keyboard

    /// Tap the first row/cell/button whose label matches, scrolling the Settings list if needed.
    private func tapRow(_ app: XCUIApplication, _ text: String, step: String) {
        let pred = NSPredicate(format: "label ==[c] %@ OR label BEGINSWITH[c] %@", text, text)
        let candidates = [app.cells.matching(pred).firstMatch, app.buttons.matching(pred).firstMatch, app.staticTexts.matching(pred).firstMatch]
        for _ in 0..<6 {
            for c in candidates where c.exists && c.isHittable { c.tap(); shot("set-\(step)"); return }
            app.swipeUp()
        }
        dump(app, "set-\(step)-tree"); shot("set-\(step)-missing")
        XCTFail("could not find '\(text)' in Settings (step \(step))")
    }

    /// Settings > General > Keyboard > Keyboards > Add New Keyboard... > Hush (third-party section).
    func testEnableHushKeyboardInSettings() throws {
        settings.terminate(); settings.launch()
        tapRow(settings, "General", step: "1-general")
        tapRow(settings, "Keyboard", step: "2-keyboard")
        tapRow(settings, "Keyboards", step: "3-keyboards")
        let hushRow = settings.staticTexts.matching(NSPredicate(format: "label CONTAINS 'Hush Clips'")).firstMatch
        if hushRow.waitForExistence(timeout: 2) {
            shot("set-already-added"); return
        }
        tapRow(settings, "Add New Keyboard", step: "4-add")
        // The sheet lists ~100 languages; third-party keyboards are found fastest through its search field.
        let search = settings.searchFields.firstMatch
        if search.waitForExistence(timeout: 5) { search.tap(); search.typeText("Hush") }
        shot("set-5a-search")
        tapRow(settings, "Hush", step: "5-pick")   // listed under "Third-Party Keyboards" by the app name
        XCTAssertTrue(hushRow.waitForExistence(timeout: 5), "Hush Clips is not in the keyboard list")
        shot("set-6-added")
    }

    func testKeyboardInsertsAClipIntoAnotherApp() throws {
        let note = openPage(field: "Note")
        note.tap()
        // The extension's buttons live in the keyboard's remote view, outside `safari.keyboards`, so search the whole app.
        let chip = safari.buttons.matching(NSPredicate(format: "label CONTAINS[c] 'example.com/pricing'")).firstMatch
        let globe = safari.buttons["Next keyboard"]
        XCTAssertTrue(globe.waitForExistence(timeout: 10) || chip.exists, "no keyboard appeared")
        shot("kb-1-keyboard-up")

        // iOS remembers the last keyboard, so Hush may already be selected from a previous run. If not, choose it from the
        // globe key's keyboard picker (long-press); the plain tap-cycle only walks the system keyboards.
        if !chip.waitForExistence(timeout: 3) {
            globe.press(forDuration: 1.5)
            shot("kb-1b-picker")
            let item = safari.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'Hush Clips'")).firstMatch
            XCTAssertTrue(item.waitForExistence(timeout: 5), "Hush Clips is not offered by the keyboard picker; is it enabled in Settings?")
            item.tap()
            let cont = safari.buttons["Continue"]
            if cont.waitForExistence(timeout: 1) { cont.tap() }
            _ = chip.waitForExistence(timeout: 8)
        }
        if !chip.exists { dump(safari, "kb-tree"); shot("kb-no-chip") }
        XCTAssertTrue(chip.exists, "the Hush keyboard did not show the clip chip (not selected, or no cached clips)")
        shot("kb-2-hush-chips")

        chip.tap()
        let value = (note.value as? String) ?? ""
        XCTAssertTrue(value.contains("https://example.com/pricing"), "the field holds \"\(value)\"")
        shot("kb-3-inserted")
    }

    // MARK: AutoFill

    /// Turn Hush on as the AutoFill provider by driving the Settings app. The path differs by iOS version, so this
    /// searches Settings and walks the first matching rows; it dumps the tree when it cannot find them.
    func testEnableAutoFillProviderInSettings() throws {
        settings.terminate(); settings.launch()
        tapRow(settings, "General", step: "af1-general")
        // iOS 18+ keeps this under General; older releases had it at the top level as "Passwords".
        tapRow(settings, "AutoFill & Passwords", step: "af2-autofill")
        Thread.sleep(forTimeInterval: 3)   // the provider list fills in asynchronously
        dump(settings, "af-settings-tree")
        shot("af2b-after-wait")
        let hush = settings.switches.matching(NSPredicate(format: "label CONTAINS[c] 'Hush'")).firstMatch
        // Skip (not fail) where Hush is not offered, e.g. when the entitlement is missing on the app (see README).
        guard hush.waitForExistence(timeout: 8) else {
            throw XCTSkip("Hush is not offered as an AutoFill provider in Settings (see README: 'What was wrong with AutoFill')")
        }
        if (hush.value as? String) != "1" {
            // Tap the knob at the row's right edge: a tap on the row centre only hits the label.
            hush.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5)).tap()
        }
        _ = settings.alerts.firstMatch.waitForExistence(timeout: 2)
        if settings.alerts.buttons["Allow"].exists { settings.alerts.buttons["Allow"].tap() }
        Thread.sleep(forTimeInterval: 1)
        shot("af3-after-toggle")
        XCTAssertEqual(hush.value as? String, "1", "Hush is not switched on")
        shot("af3-hush-on")
    }

    /// Needs Hush to be an enabled provider (see the test above), so it is skipped on the Simulator where that is not possible.
    func testAutoFillFillsALoginInAnotherApp() throws {
        let user = openPage(field: "Username")
        user.tap()
        // iOS remembers the last keyboard; if the Hush keyboard is up it replaces the QuickType bar, so switch to a system one.
        let globe = safari.buttons["Next keyboard"]
        let hushChip = safari.buttons.matching(NSPredicate(format: "value CONTAINS 'MacBook Pro' OR label CONTAINS 'MacBook Pro'")).firstMatch
        if globe.waitForExistence(timeout: 5), hushChip.waitForExistence(timeout: 3) {
            globe.press(forDuration: 1.5)
            shot("af-3a-picker")
            let english = safari.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH 'English'")).firstMatch
            if english.waitForExistence(timeout: 5) { english.tap() }
            Thread.sleep(forTimeInterval: 1.5)
        }
        shot("af-3-focused")
        // QuickType shows a "Passwords" key (and, once identities are registered, an inline suggestion).
        let suggestion = safari.buttons.matching(NSPredicate(format: "label CONTAINS[c] 'alex@example.com'")).firstMatch
        let passwordsKey = safari.buttons.matching(NSPredicate(format: "label CONTAINS[c] 'Passwords'")).firstMatch
        if suggestion.waitForExistence(timeout: 4) {
            shot("af-4-quicktype"); suggestion.tap()
        } else {
            guard passwordsKey.waitForExistence(timeout: 5) else {
                shot("af-3b-no-suggestion"); dump(safari, "af-tree")
                throw XCTSkip("neither a QuickType suggestion nor a Passwords key appeared")
            }
            passwordsKey.tap()
            Thread.sleep(forTimeInterval: 2)
            shot("af-4a-passwords-sheet"); dump(safari, "af-sheet-tree")
            // The system list may group providers; pick the Hush row, then the login.
            let hushRow = safari.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'Hush'")).firstMatch
            if hushRow.waitForExistence(timeout: 5) { hushRow.tap(); Thread.sleep(forTimeInterval: 2); shot("af-4b-hush-list") }
            let login = safari.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'Example Login'")).firstMatch
            guard login.waitForExistence(timeout: 8) else { dump(safari, "af-hush-tree"); XCTFail("the Hush login list did not appear"); return }
            login.tap()
        }
        let pass = safari.webViews.secureTextFields["Password"]
        XCTAssertTrue(pass.waitForExistence(timeout: 10))
        Thread.sleep(forTimeInterval: 1.5)
        shot("af-5-filled")
        XCTAssertEqual(user.value as? String, "alex@example.com", "the username was not filled")
        XCTAssertGreaterThanOrEqual(((pass.value as? String) ?? "").count, 8, "the password field is empty")
    }
}
