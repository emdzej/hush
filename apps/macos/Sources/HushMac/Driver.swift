#if DEBUG
import AppKit
import ApplicationServices
import HushKit

/// Hidden verification driver (`--drive create,join,restore,manage --out DIR`).
///
/// It exercises the real window: it finds controls through the accessibility tree (by their identifiers), presses
/// them with AXPress, types with real key events, and then checks what the daemon says happened. Screenshots are
/// rendered from the app's own window, so nothing else on the desktop is captured. External actors (other devices)
/// are driven through the `hush` CLI named in HUSHMAC_CLI; their data directories come from HUSHMAC_DIR_<NAME>.
@MainActor
final class Driver {
    let app: AppDelegate
    var model: AppModel { app.model }
    var client: HushClient { app.client }
    let out: String
    var failures = 0
    var checks = 0
    /// The phrase shown at creation, kept only inside this test process so the saved file can be compared with it.
    var createdPhrase = ""
    let env = ProcessInfo.processInfo.environment

    init(app: AppDelegate) {
        self.app = app
        out = app.flags.out ?? NSTemporaryDirectory() + "hushmac-driver"
        try? FileManager.default.createDirectory(atPath: out, withIntermediateDirectories: true)
    }

    // MARK: reporting

    func check(_ name: String, _ ok: Bool, _ detail: String = "") {
        checks += 1
        if !ok { failures += 1 }
        print("\(ok ? "PASS" : "FAIL")  \(name)\(detail.isEmpty ? "" : "  (\(detail))")")
        fflush(stdout)
    }

    func note(_ s: String) { print("NOTE  \(s)"); fflush(stdout) }
    func sleep(_ ms: UInt64) async { try? await Task.sleep(nanoseconds: ms * 1_000_000) }

    func snap(_ name: String) async {
        await sleep(500)   // let SwiftUI settle
        app.main.snapshot(to: "\(out)/\(name).png")
        note("screenshot \(name).png")
    }

    // MARK: accessibility

    var root: AXUIElement { AXUIElementCreateApplication(getpid()) }

    func kids(_ el: AXUIElement) -> [AXUIElement] { (AX.attr(el, kAXChildrenAttribute) as? [AXUIElement]) ?? [] }
    func str(_ el: AXUIElement, _ attr: String) -> String? { AX.attr(el, attr) as? String }
    func ident(_ el: AXUIElement) -> String? { str(el, "AXIdentifier") }
    func role(_ el: AXUIElement) -> String { str(el, kAXRoleAttribute as String) ?? "" }
    func text(_ el: AXUIElement) -> String {
        for a in [kAXValueAttribute, kAXTitleAttribute, kAXDescriptionAttribute] { if let s = str(el, a as String), !s.isEmpty { return s } }
        return ""
    }

    /// The app's windows (sheets are their children). The menu bar is deliberately out of reach.
    var windows: [AXUIElement] { (AX.attr(root, kAXWindowsAttribute) as? [AXUIElement]) ?? [] }

    func find(_ match: (AXUIElement) -> Bool) -> AXUIElement? {
        for w in windows { if let f = search(w, match, 0) { return f } }
        return nil
    }

    /// Popup menus open outside the windows; look there too, but still never in the menu bar.
    func findPopup(_ match: (AXUIElement) -> Bool) -> AXUIElement? {
        for c in kids(root) where role(c) != "AXMenuBar" { if let f = search(c, match, 0) { return f } }
        return nil
    }

    private func search(_ e: AXUIElement, _ match: (AXUIElement) -> Bool, _ depth: Int) -> AXUIElement? {
        if depth > 40 { return nil }
        if match(e) { return e }
        for c in kids(e) { if let f = search(c, match, depth + 1) { return f } }
        return nil
    }

    func parent(_ e: AXUIElement) -> AXUIElement? {
        guard let p = AX.attr(e, kAXParentAttribute), CFGetTypeID(p) == AXUIElementGetTypeID() else { return nil }
        return (p as! AXUIElement)
    }

    /// The list row a control sits in, if any.
    func rowAbove(_ e: AXUIElement) -> AXUIElement? {
        var cur: AXUIElement? = e
        for _ in 0..<8 {
            guard let c = cur else { return nil }
            if role(c) == "AXRow" { return c }
            cur = parent(c)
        }
        return nil
    }

    /// Press a button-like control. A list item (a sidebar entry, a clip, a login) is not pressed but selected:
    /// AXPress on its label can "succeed" without doing anything.
    func activate(_ e: AXUIElement) -> Bool {
        let buttonLike: Set<String> = ["AXButton", "AXMenuItem", "AXCheckBox", "AXLink", "AXMenuButton", "AXPopUpButton", "AXRadioButton"]
        if !buttonLike.contains(role(e)), let row = rowAbove(e) {
            return AXUIElementSetAttributeValue(row, kAXSelectedAttribute as CFString, kCFBooleanTrue) == .success
        }
        return AXUIElementPerformAction(e, kAXPressAction as CFString) == .success
    }

    func el(_ id: String) -> AXUIElement? { find { self.ident($0) == id } }
    func has(_ id: String) -> Bool { el(id) != nil }

    @discardableResult
    func wait(_ id: String, timeout: Double = 10) async -> AXUIElement? {
        let end = Date().addingTimeInterval(timeout)
        while Date() < end { if let e = el(id) { return e }; await sleep(120) }
        return nil
    }

    func waitGone(_ id: String, timeout: Double = 8) async -> Bool {
        let end = Date().addingTimeInterval(timeout)
        while Date() < end { if el(id) == nil { return true }; await sleep(120) }
        return false
    }

    func waitFor(_ cond: () async -> Bool, timeout: Double = 12) async -> Bool {
        let end = Date().addingTimeInterval(timeout)
        while Date() < end { if await cond() { return true }; await sleep(200) }
        return false
    }

    @discardableResult
    func press(_ id: String, timeout: Double = 8) async -> Bool {
        guard let e = await wait(id, timeout: timeout) else { check("control \(id) is on screen", false); return false }
        var ok = activate(e)
        // A control that closes its own alert or sheet can make AXPress report an error mid-call; if it is gone, it worked.
        if !ok { await sleep(450); if el(id) == nil { ok = true } }
        if !ok { check("pressing \(id)", false, "neither AXPress nor row selection worked") }
        await sleep(250)
        return ok
    }

    func enabled(_ id: String) -> Bool? { el(id).flatMap { AX.attr($0, kAXEnabledAttribute) as? Bool } }

    /// Key events go to whatever app is frontmost. Only ever type while Hush's own window is frontmost and key;
    /// if something else took focus, bring ours back, and if that fails type nothing rather than spill into another app.
    func ownsKeyboard() async -> Bool {
        for _ in 0..<6 {
            // Hush frontmost with one of its own windows key (a sheet counts: it is the key window while it is open).
            if NSWorkspace.shared.frontmostApplication?.processIdentifier == getpid(), NSApp.keyWindow != nil { return true }
            app.main.show()
            // macOS 14+ will not let a command-line app take focus on its own; an Accessibility-trusted process may ask.
            AXUIElementSetAttributeValue(root, kAXFrontmostAttribute as CFString, kCFBooleanTrue)
            if NSApp.keyWindow == nil { app.main.window?.makeKeyAndOrderFront(nil) }
            await sleep(350)
        }
        return false
    }

    /// Focus a field and type with real key events (Hush is the active app while its window is up).
    func type(_ id: String, _ s: String, replace: Bool = true) async {
        guard let e = await wait(id) else { check("field \(id) is on screen", false); return }
        guard await ownsKeyboard() else {
            let front = NSWorkspace.shared.frontmostApplication
            let rc = AXUIElementSetAttributeValue(root, kAXFrontmostAttribute as CFString, kCFBooleanTrue)
            check("Hush owns the keyboard before typing into \(id)", false,
                  "frontmost=\(front?.localizedName ?? "?") active=\(NSApp.isActive) key=\(NSApp.keyWindow != nil) policy=\(NSApp.activationPolicy().rawValue) axFrontmost rc=\(rc.rawValue); typed nothing")
            return
        }
        AXUIElementSetAttributeValue(e, kAXFocusedAttribute as CFString, kCFBooleanTrue)
        await sleep(200)
        guard await ownsKeyboard() else { check("Hush owns the keyboard before typing into \(id)", false, "typed nothing"); return }
        if replace { Paster.postKey(0, flags: .maskCommand); await sleep(80); Paster.postKey(51); await sleep(120) } // ⌘A, ⌫
        Paster.type(s)
        await sleep(300)
    }

    func pressMenu(button id: String, item title: String) async -> Bool {
        guard await press(id) else { return false }
        await sleep(400)
        guard let m = findPopup({ self.role($0) == "AXMenuItem" && self.text($0).hasPrefix(title) }) else {
            check("menu item “\(title)” appears", false); return false
        }
        let ok = AXUIElementPerformAction(m, kAXPressAction as CFString) == .success
        await sleep(400)
        return ok
    }

    // MARK: other devices (CLI)

    func cli(_ dir: String, _ args: [String]) -> (code: Int32, out: String) {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: env["HUSHMAC_CLI"] ?? "/usr/local/bin/hush")
        p.arguments = ["--data-dir", dir] + args
        let pipe = Pipe()
        p.standardOutput = pipe; p.standardError = pipe
        do { try p.run() } catch { return (-1, "\(error)") }
        p.waitUntilExit()
        return (p.terminationStatus, String(decoding: pipe.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self))
    }

    func dir(_ key: String) -> String { env["HUSHMAC_DIR_\(key.uppercased())"] ?? "/tmp/hushmac-dir-\(key)" }

    /// The first `ddd ddd` code in some CLI output.
    func code(in s: String) -> String? {
        s.range(of: #"\d{3} \d{3}"#, options: .regularExpression).map { String(s[$0]) }
    }

    // MARK: run

    func run(_ names: String) async {
        app.main.show()
        await sleep(1200)
        for n in names.split(separator: ",").map(String.init) {
            print("== scenario \(n)")
            switch n {
            case "create": await create()
            case "join": await join()
            case "restore": await restore()
            case "manage": await manage()
            case "dump": await dump()
            case "store": await storeShots()
            case "dumpmain":
                await press("nav-passwords"); await sleep(1500)
                func walk(_ e: AXUIElement, _ d: Int) {
                    if d > 30 { return }
                    let r = self.role(e)
                    if self.ident(e) != nil || ["AXToolbar", "AXButton", "AXMenuButton", "AXPopUpButton", "AXSearchField", "AXTextField"].contains(r) {
                        print("  \(String(repeating: " ", count: min(d, 14)))\(r) id=\(self.ident(e) ?? "-") text=“\(self.text(e).prefix(40))”")
                    }
                    for c in self.kids(e) { walk(c, d + 1) }
                }
                for w in windows { walk(w, 0) }
            default: check("known scenario \(n)", false)
            }
        }
        print(failures == 0 ? "DRIVER OK (\(checks) checks)" : "DRIVER FAILED: \(failures) of \(checks)")
        fflush(stdout)
    }

    /// App Store screenshots, demo data only: bring up each screen, print `SHOT name window-number`, and hold it while
    /// `screencapture -l` outside the sandbox takes the picture (apps/macos/AppStore/take.sh).
    func storeShots() async {
        guard let w = app.main.window else { check("main window", false); return }
        // Never this Mac's real addresses in a published picture.
        LocalAddresses.override = [.init(ip: "192.168.1.20", kind: .lan), .init(ip: "100.101.12.7", kind: .tailnet)]
        // In front, so the window looks active and the picker has no other app to filter for.
        NSApp.activate(ignoringOtherApps: true)
        w.makeKeyAndOrderFront(nil)
        w.setContentSize(NSSize(width: 1120, height: 720))
        w.center()
        func shot(_ name: String, _ win: NSWindow) async {
            await sleep(1800)
            print("SHOT \(name) \(win.windowNumber)"); fflush(stdout)
            await sleep(2500)
        }
        _ = await press("nav-clips"); await shot("clips", w)
        _ = await press("nav-passwords"); await sleep(600); _ = await press("login-Bank"); await shot("password-detail", w)
        _ = await press("nav-devices"); await shot("devices", w)
        w.appearance = NSAppearance(named: .darkAqua)
        _ = await press("nav-passwords"); await sleep(600); _ = await press("login-Example"); await shot("passwords-dark", w)
        w.appearance = nil
        _ = await press("nav-clips")
        var dbg = DebugOptions(); dbg.capturable = true
        await app.popup.present(.passwords, debug: dbg)
        await shot("picker", app.popup.panel)
        await app.popup.present(.clips, debug: dbg)
        await shot("clips-picker", app.popup.panel)
    }

    /// Print every identified control in the window, to see what automation can reach.
    func dump() async {
        await sleep(2500)
        func walk(_ e: AXUIElement, _ d: Int) {
            if d > 30 { return }
            if let id = ident(e) { print("  \(String(repeating: " ", count: min(d, 12)))\(role(e)) id=\(id) text=“\(text(e).prefix(40))” enabled=\(String(describing: AX.attr(e, kAXEnabledAttribute)))") }
            for c in kids(e) { walk(c, d + 1) }
        }
        for w in windows { walk(w, 0) }
        print("windows: \((AX.attr(root, kAXWindowsAttribute) as? [AXUIElement])?.count ?? -1), frontmost=\(NSWorkspace.shared.frontmostApplication?.localizedName ?? "?")")
    }

    // MARK: 1. first run: create an identity, then approve a second device from the app

    func create() async {
        check("the welcome screen offers to create an identity", await wait("create-identity") != nil)
        check("…join a network", has("join-network"))
        check("…and restore from a phrase", has("restore-start"))
        await snap("01-welcome")

        await press("create-identity")
        check("the recovery phrase screen appears", await wait("phrase-grid") != nil)
        createdPhrase = model.recoveryPhrase ?? ""
        let words = RecoveryPhrase.words(createdPhrase)
        check("it holds exactly 24 words", words.count == 24, "\(words.count)")
        check("the window is excluded from screen capture while the phrase is up", await waitFor({ self.app.main.window?.sharingType == NSWindow.SharingType.none }, timeout: 3))
        check("the phrase is shown as 24 numbered cells", (0..<24).allSatisfy { i in find { self.str($0, kAXDescriptionAttribute as String) == "Word \(i + 1)" } != nil })
        check("there is no copy-to-clipboard control on that screen", find { self.text($0).lowercased().contains("copy") && self.role($0) == "AXButton" } == nil)
        check("Continue is disabled until the box is ticked", enabled("phrase-continue") == false)
        await snap("02-recovery-phrase")
        check("the phrase screen offers no Save to file (L11)", !has("phrase-save"))
        await press("phrase-confirm")
        await sleep(300)
        check("…and enabled after ticking “I wrote it down”", enabled("phrase-continue") == true)
        await press("phrase-continue")
        check("the main window appears", await wait("nav-clips") != nil)
        check("the phrase was dropped from memory", model.recoveryPhrase == nil)
        check("capture exclusion is lifted again", await waitFor({ self.app.main.window?.sharingType == .readOnly }, timeout: 3))
        check("the daemon now has an identity", (try? await client.status().initialized) == true)
        await snap("03-main-empty")

        // A second device asks to join; the request shows up in the app and is approved there.
        let c = dir("c")
        let joined = cli(c, ["join", "127.0.0.1:\(env["HUSHMAC_PORT_A"] ?? "44601")"])
        let theirs = code(in: joined.out)
        _ = cli(c, ["confirm", "yes"]) // the person checks the code on the joining device as well
        check("the second device is waiting with a code", theirs != nil, joined.out.replacingOccurrences(of: "\n", with: " | "))
        await press("nav-devices")
        let shown = await wait("pending-code", timeout: 12)
        check("the request appears under Devices", shown != nil)
        let mine = shown.map { text($0) } ?? ""
        check("the code in the app matches the code on the other device", mine == theirs, "app “\(mine)” vs device “\(theirs ?? "-")”")
        check("the Devices item in the sidebar shows a pending badge", find { self.str($0, kAXDescriptionAttribute as String)?.contains("waiting for approval") == true } != nil)
        await snap("04-pending-approval")
        await press("pending-approve")
        let ok = await waitFor({ self.cli(c, ["status"]).out.contains("network") })
        check("approving in the app lets the other device in", ok)
        check("the app lists two devices", await waitFor({ await self.model.refresh(); return self.model.devices.count == 2 }))
        check("the pending request is gone", await waitGone("pending-code"))
        await snap("05-devices")
    }

    // MARK: 2. first run: join an existing network

    func join() async {
        let portB = env["HUSHMAC_PORT_B"] ?? "44602"
        let b = dir("b")
        check("the welcome screen is up", await wait("join-network") != nil)
        await press("join-network")
        check("the join screen has an address field", await wait("join-address") != nil)
        check("Join is disabled without a valid address", enabled("join-go") == false)
        await type("join-address", "not an address")
        check("…and for a malformed one", enabled("join-go") == false)

        // Real discovery (mDNS) when the other device advertises; otherwise fall back to the address.
        let found = await waitFor({ self.find { self.ident($0)?.hasPrefix("discovered-") == true } != nil }, timeout: 12)
        await snap("06-join")
        if found, let d = find({ self.ident($0)?.hasPrefix("discovered-") == true }) {
            note("found by mDNS: \(ident(d) ?? "?")")
            check("the other device was found by name on the network", true)
            _ = activate(d)
        } else {
            check("the other device was found by mDNS", false, "not seen; using the address")
            await type("join-address", "127.0.0.1:\(portB)")
            check("a valid address enables Join", enabled("join-go") == true)
            await press("join-go")
        }
        let codeEl = await wait("join-code", timeout: 15)
        check("a code is shown while waiting", codeEl != nil)
        let mine = codeEl.map { text($0) } ?? ""
        let pend = cli(b, ["pending"])
        check("the code matches the one shown on the approving device", code(in: pend.out) == mine, "app “\(mine)” vs “\(code(in: pend.out) ?? "-")”")
        await snap("07-waiting-for-approval")
        let ap = cli(b, ["approve", mine])
        check("the other device approved", ap.code == 0, ap.out.trimmingCharacters(in: .whitespacesAndNewlines))
        check("approved there is not enough: the app asks to confirm the code here", await wait("join-same", timeout: 10) != nil)
        check("still not a member before confirming", (try? await client.status().initialized) == false)
        await press("join-same")
        check("the app moves on to the main window", await wait("nav-clips", timeout: 20) != nil)
        check("this device is now a member", (try? await client.status().initialized) == true)
        check("both devices are listed", await waitFor({ await self.model.refresh(); return self.model.devices.count == 2 }))
        await snap("08-joined")
    }

    // MARK: 3. restore from the recovery phrase

    func restore() async {
        let phrase = env["HUSHMAC_TEST_PHRASE"] ?? ""
        check("a test phrase was supplied", RecoveryPhrase.check(phrase) == .valid)
        await press("restore-start")
        check("the restore screen has the phrase box", await wait("restore-phrase") != nil)
        check("Restore is disabled with nothing entered", enabled("restore-go") == false)
        await type("restore-phrase", "anchor velvet orbit")
        let msg = el("restore-message").map { text($0) } ?? "-"
        check("a short phrase says how many words it has", msg == "3 of 24 words", msg)
        check("…and cannot be submitted", enabled("restore-go") == false)
        await snap("09-restore-short")
        // Right shape, wrong words: the engine must refuse it and the app must say so.
        await type("restore-phrase", Array(repeating: "abandon", count: 24).joined(separator: " "))
        check("a 24-word phrase can be submitted", enabled("restore-go") == true)
        await press("restore-go")
        check("a phrase with a bad checksum is rejected with a message", await wait("banner", timeout: 8) != nil)
        check("…and nothing was created", (try? await client.status().initialized) == false)
        await snap("10-restore-rejected")
        await type("restore-phrase", phrase)
        await press("restore-go")
        check("the real phrase restores the identity", await wait("nav-clips", timeout: 15) != nil)
        let netA = try? await client.status().netId
        let netB = cli(dir("b"), ["--json", "status"]).out
        check("it is the same network as the original", netA != nil && netB.contains(netA ?? "∅"), "\(netA ?? "-")")
        let n = (try? await client.vaultList().count) ?? -1
        check("the vault starts empty (a phrase restores identity, not data)", n == 0, "\(n)")
        await snap("11-restored")
    }

    // MARK: 4. day to day: passwords, clips, devices, settings

    func manage() async {
        check("the main window is up", await wait("nav-passwords") != nil)
        let csv = env["HUSHMAC_TEST_CSV"] ?? "/tmp/hushmac-demo.csv"

        // Passwords: add, reveal, edit, delete
        await press("nav-passwords")
        await press("login-add")
        check("the add form opens", await wait("form-title") != nil)
        check("Save is disabled while the form is empty", enabled("form-save") == false)
        await type("form-title", "Example")
        await type("form-url", "https://example.com")
        await type("form-username", "alex@example.com")
        await press("form-generate")
        let pw = el("form-password").map { text($0) } ?? ""
        check("Generate fills a 20-character password", pw.count == 20, "\(pw.count) chars")
        check("Save is enabled once there is a title and a password", enabled("form-save") == true)
        await snap("12-add-login")
        await press("form-save")
        check("the new login appears in the list", await wait("login-Example") != nil)
        await press("login-Example")
        check("its detail shows the password masked", await wait("login-password-masked") != nil)
        check("…and not revealed", !has("login-password-revealed"))
        check("the masked field does not carry the password", !(el("login-password-masked").map { text($0).contains(pw) } ?? false))
        await snap("13-login-detail")
        await press("login-reveal")
        check("Reveal shows exactly the stored password", (await wait("login-password-revealed")).map { text($0) } == pw)
        await press("login-reveal")

        let pb = NSPasteboard.general
        let saved = Paster.snapshot(pb)
        await press("login-copy-password")
        check("Copy puts the password on the clipboard", pb.string(forType: .string) == pw)
        check("…flagged concealed so clipboard managers skip it", pb.types?.contains(Paster.concealed) == true)
        Paster.restore(saved, to: pb)

        await press("login-edit")
        check("Edit opens with the current values", await waitFor({ (self.el("form-title").map { self.text($0) }) == "Example" }))
        await type("form-title", "Example (edited)")
        await press("form-save")
        check("the edit replaces the entry in place", await waitFor({ await self.model.refresh(); return self.model.logins.count == 1 && self.model.logins[0].title == "Example (edited)" }), "\(model.logins.map(\.title))")
        await press("login-Example (edited)")
        await press("login-delete")
        check("deleting asks for confirmation", await wait("login-delete-confirm") != nil)
        await press("login-delete-cancel")
        check("Cancel keeps the login", (try? await client.vaultList().count) == 1)
        await press("login-delete")
        await press("login-delete-confirm")
        check("Delete removes it", await waitFor({ ((try? await self.client.vaultList().count) ?? -1) == 0 }))

        // Import an Apple Passwords CSV
        setenv("HUSHMAC_TEST_OPEN_PATH", csv, 1)
        check("the Import CSV menu item works", await pressMenu(button: "logins-more", item: "Import from Apple Passwords"))
        check("an import summary reminds you to delete the CSV", await wait("csv-keep", timeout: 8) != nil)
        await press("csv-keep")
        check("all logins from the CSV are in the vault", await waitFor({ ((try? await self.client.vaultList().count) ?? 0) == 6 }))
        await press("nav-clips"); await press("nav-passwords")
        await snap("14-passwords")

        // Encrypted backup: export, wipe, re-import
        let backup = env["HUSHMAC_TEST_BACKUP"] ?? "/tmp/hushmac-backup.hush"
        try? FileManager.default.removeItem(atPath: backup)
        setenv("HUSHMAC_TEST_SAVE_PATH", backup, 1)
        let opened = await pressMenu(button: "logins-more", item: "Export an encrypted backup")
        check("the Export menu item opens the passphrase sheet", opened && has("export-pass1"))
        check("Export is disabled before a passphrase", enabled("export-go") == false)
        await type("export-pass1", "correct horse")
        await type("export-pass2", "correct hors")
        let mism = (await wait("export-problem")).map { text($0) }
        check("mismatched passphrases are called out", mism == "The two entries differ", mism ?? "-")
        check("…and cannot be submitted", enabled("export-go") == false)
        await type("export-pass1", "short"); await type("export-pass2", "short")
        let short = (await wait("export-problem")).map { text($0) }
        check("a short passphrase is refused", short == "Use at least 8 characters", short ?? "-")
        await type("export-pass1", "correct horse"); await type("export-pass2", "correct horse")
        await snap("15-export")
        check("a matching passphrase enables Export", enabled("export-go") == true)
        await press("export-go")
        check("the backup file was written", await waitFor({ FileManager.default.fileExists(atPath: backup) }))
        let attrs = try? FileManager.default.attributesOfItem(atPath: backup)
        let mode = (attrs?[.posixPermissions] as? Int) ?? 0
        check("…readable only by you (0600)", mode == 0o600, String(mode, radix: 8))
        let blob = (try? Data(contentsOf: URL(fileURLWithPath: backup))) ?? Data()
        check("…and it holds no plaintext password", !String(decoding: blob, as: UTF8.self).contains("Gh-demo") && !blob.isEmpty, "\(blob.count) bytes")

        for e in (try? await client.vaultList()) ?? [] { try? await client.vaultRemove(query: e.id) }
        await model.refresh()
        check("the vault was emptied for the re-import test", model.logins.isEmpty)
        setenv("HUSHMAC_TEST_OPEN_PATH", backup, 1)
        let imp = await pressMenu(button: "logins-more", item: "Import a Hush backup")
        check("the Import backup menu item asks for the passphrase", imp && has("import-pass"))
        await type("import-pass", "wrong passphrase")
        await press("import-go")
        check("a wrong passphrase is refused with a message", await wait("banner", timeout: 8) != nil)
        check("…and imports nothing", ((try? await client.vaultList().count) ?? -1) == 0)
        await type("import-pass", "correct horse")
        await press("import-go")
        check("the right passphrase brings all 6 logins back", await waitFor({ ((try? await self.client.vaultList().count) ?? 0) == 6 }))
        let back = (try? await client.vaultGet(query: "GitHub (work)").password) ?? ""
        check("…with their passwords intact", back == "Gh-demo-2")

        // Clips: send from the clipboard, send a file, receive from another device
        await press("nav-clips")
        let clipText = "https://example.com/pricing"
        pb.clearContents(); pb.setString(clipText, forType: .string)
        check("Send puts the clipboard text into the history", await pressMenu(button: "clips-send", item: "Send what is on the clipboard"))
        check("…and it appears in the list", await waitFor({ await self.model.refresh(); return self.model.clips.contains { $0.snippet == clipText } }))
        if let png = env["HUSHMAC_TEST_PNG"] {
            setenv("HUSHMAC_TEST_OPEN_PATH", png, 1)
            check("Send a file works", await pressMenu(button: "clips-send", item: "Send a file"))
            let name = URL(fileURLWithPath: png).lastPathComponent
            check("…and the image arrives with its name", await waitFor({ await self.model.refresh(); return self.model.clips.contains { $0.name == name } }))
        }
        _ = cli(dir("c"), ["previews", "on"])   // off by default; this checks the text of a clip not fetched yet
        let remote = cli(dir("c"), ["send", "Meeting moved to Thursday, see the calendar invite"])
        check("another device sent a clip", remote.code == 0, remote.out.trimmingCharacters(in: .whitespacesAndNewlines))
        check("it appears here as on-demand", await waitFor({ await self.model.refresh(); return self.model.clips.contains { ($0.snippet ?? "").hasPrefix("Meeting moved") && !$0.cached } }))
        await sleep(600)
        if let row = find({ self.ident($0)?.hasPrefix("clip-Meeting moved") == true }) {
            _ = activate(row)
            check("opening it fetches the content from the other device", await waitFor({ self.find { self.text($0).contains("calendar invite") && self.ident($0) == nil && self.role($0) == "AXStaticText" } != nil }, timeout: 15))
            pb.clearContents()
            await press("clip-copy")
            check("Copy puts it on the clipboard", pb.string(forType: .string) == "Meeting moved to Thursday, see the calendar invite")
            await snap("16-clip-detail")
        } else { check("the clip row is on screen", false) }
        if let img = find({ self.ident($0)?.hasPrefix("clip-Screenshot") == true || self.ident($0)?.hasPrefix("clip-icon") == true || self.ident($0)?.hasPrefix("clip-hush") == true }) {
            _ = activate(img)
            await sleep(900)
            await snap("17-clip-image")
        }
        Paster.restore(saved, to: pb)
        await snap("18-clips")

        // Devices: remove the second one
        await press("nav-devices")
        check("the second device is listed", await wait("remove-iPad") != nil)
        await press("remove-iPad")
        check("removal asks first and explains what it does", await wait("remove-confirm") != nil)
        await snap("19-remove-device")
        await press("remove-cancel")
        check("Cancel keeps the device", model.devices.count == 2)
        await press("remove-iPad")
        await press("remove-confirm")
        check("Remove takes it out of the network", await waitFor({ await self.model.refresh(); return self.model.devices.count == 1 }))
        check("the key moved to a new epoch", (model.status?.keyEpoch ?? 0) >= 1, "epoch \(model.status?.keyEpoch ?? 0)")

        // Settings: pause and resume
        await press("nav-settings")
        check("Settings shows the pause switch", await wait("settings-pause") != nil)
        await press("settings-pause")
        check("pausing reaches the daemon", await waitFor({ await self.model.refresh(); return self.model.status?.paused == true }))
        await snap("20-settings")
        await press("settings-pause")
        check("resuming reaches the daemon", await waitFor({ await self.model.refresh(); return self.model.status?.paused == false }))
        check("the Accessibility status is reported", has("settings-ax-status"))

        unsetenv("HUSHMAC_TEST_OPEN_PATH"); unsetenv("HUSHMAC_TEST_SAVE_PATH")
    }
}
#endif
