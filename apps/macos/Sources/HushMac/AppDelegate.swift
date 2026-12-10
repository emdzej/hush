import AppKit
import HushKit

/// Hidden flags for verifying the app without pressing hotkeys:
///   --show clips|passwords   present that popup right away, at the pointer if there is no caret
///   --snapshot PATH          render the popup to a PNG
///   --capturable             let screencapture see the popup (it is excluded otherwise)
///   --hold SECONDS           how long to keep it up before quitting (default 3)
///   --render NAME --out DIR  (debug) draw a sheet offscreen to DIR/NAME-light.png and -dark.png: login-form, wifi-form
struct CLIFlags {
    var show: PopupModel.Mode?
    var snapshot: String?
    var capturable = false
    var hold: Double = 3
    var axDump = false
    var selftest = false
    var dumpMenu = false
    var openWindow = false
    var drive: String?
    var out: String?
    var render: String?
    var pasteCheck = false

    init(_ args: [String]) {
        func value(_ f: String) -> String? { args.firstIndex(of: f).flatMap { args.indices.contains($0 + 1) ? args[$0 + 1] : nil } }
        switch value("--show") { case "clips": show = .clips; case "passwords": show = .passwords; default: break }
        snapshot = value("--snapshot")
        capturable = args.contains("--capturable")
        axDump = args.contains("--ax-dump")
        selftest = args.contains("--selftest")
        dumpMenu = args.contains("--dump-menu")
        openWindow = args.contains("--open")
        drive = value("--drive")
        render = value("--render")
        pasteCheck = args.contains("--paste-check")
        out = value("--out")
        hold = value("--hold").flatMap(Double.init) ?? 3
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuDelegate {
    let flags = CLIFlags(CommandLine.arguments)
    let client = HushClient()
    lazy var model = AppModel(client: client)
    lazy var main = MainWindowController(model: model)
    let notifier = JoinNotifier()
    lazy var popup = PopupController(client: client)
    let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    let menu = NSMenu()

    var status: HushStatus?
    var peers: [HushPeer] = []
    var pending: [PendingJoin] = []
    var recent: [ClipSummary] = []
    var reachable = false
    var paused = false
    var notice: String?
    var timer: Timer?
    var hotkeysOK: [String: Bool] = [:]
    var autoOpened = false

    func applicationDidFinishLaunching(_ n: Notification) {
        NSApp.setActivationPolicy(.accessory)
        #if DEBUG
        if let r = flags.render {
            Task { await Render.run(r, model: model, out: flags.out ?? NSTemporaryDirectory() + "hushmac-render"); NSApp.terminate(nil) }
            return
        }
        if flags.pasteCheck { Task { await pasteCheck(); NSApp.terminate(nil) }; return }
        #endif
        Paster.pruneTemp(olderThan: 600) // left from a previous run (L8)
        MainMenu.install()
        main.capturable = flags.capturable
        main.startDaemon = { [weak self] in self?.startDaemon() }
        notifier.onOpen = { [weak self] in self?.openMain(section: .devices) }
        menu.delegate = self
        item.menu = menu
        updateIcon()
        popup.onNotice = { [weak self] in self?.notice = $0; self?.updateIcon() }

        hotkeysOK["paste"] = Hotkeys.shared.register(key: HotkeyConstants.pasteNewest.key, mods: HotkeyConstants.pasteNewest.mods) { [weak self] in self?.pasteNewest() }
        hotkeysOK["clips"] = Hotkeys.shared.register(key: HotkeyConstants.clipsPicker.key, mods: HotkeyConstants.clipsPicker.mods) { [weak self] in self?.showPopup(.clips) }
        hotkeysOK["passwords"] = Hotkeys.shared.register(key: HotkeyConstants.passwordsPicker.key, mods: HotkeyConstants.passwordsPicker.mods) { [weak self] in self?.showPopup(.passwords) }

        Task {
            reachable = await DaemonLauncher.ensureRunning(client)
            await refresh()
            timer = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { _ in Task { @MainActor in await self.refresh() } }
            if flags.openWindow { openMain() }
            let scripted = flags.drive != nil || flags.dumpMenu || flags.selftest || flags.axDump || flags.show != nil || flags.snapshot != nil
            if !scripted && Bundle.main.bundlePath.hasSuffix(".app") { AX.requestOnFirstLaunch() }
            #if DEBUG
            if let d = flags.drive { await Driver(app: self).run(d); NSApp.terminate(nil) }
            #endif
            if flags.dumpMenu {
                let m = NSMenu(); rebuild(m)
                for i in m.items { print(i.isSeparatorItem ? "----" : "\(i.isEnabled ? "[x]" : "[ ]") \(i.title)\(i.keyEquivalent.isEmpty ? "" : "   (\(i.keyEquivalent))")") }
                fflush(stdout); NSApp.terminate(nil)
            }
            if flags.selftest { await selftest(); NSApp.terminate(nil) }
            if flags.axDump { AX.dump(); fflush(stdout); NSApp.terminate(nil) }
            if let mode = flags.show { await runDebug(mode) }
        }
    }

    /// Apple Passwords hands its export over with this activity (Credential Exchange, macOS 26+).
    func application(_ application: NSApplication, continue userActivity: NSUserActivity,
                     restorationHandler: @escaping ([any NSUserActivityRestoring]) -> Void) -> Bool {
        guard userActivity.activityType == "ASCredentialExchangeActivity" else { return false }
        openMain(section: .passwords)
        Task { await SystemPasswords.importFromPasswords(userActivity, model: model) }
        return true
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ app: NSApplication) -> Bool { false }
    func applicationWillTerminate(_ n: Notification) { Paster.pruneTemp(olderThan: 0) } // pasted file clips (L8)

    /// Quitting Hush stops hushd too: an App Store app may not leave processes running after it quits (App Review
    /// 2.4.5). Debug and scripted runs (renders, the driver, a development `hushd`) leave the daemon alone.
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        let scripted = flags.render != nil || flags.drive != nil || flags.dumpMenu || flags.selftest || flags.axDump || flags.show != nil
        guard !scripted, Bundle.main.bundlePath.hasSuffix(".app"), reachable else { return .terminateNow }
        let c = client
        Task {
            // Bounded, so a daemon that does not answer never keeps the app from quitting.
            await withTaskGroup(of: Void.self) { g in
                g.addTask { try? await c.quit() }
                g.addTask { try? await Task.sleep(nanoseconds: 2_000_000_000) }
                await g.next(); g.cancelAll()
            }
            NSApp.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }
    func applicationShouldHandleReopen(_ app: NSApplication, hasVisibleWindows: Bool) -> Bool { openMain(); return true }

    // MARK: actions

    func showPopup(_ mode: PopupModel.Mode) {
        Task { await popup.toggle(mode) }
    }

    func pasteNewest() {
        Task {
            do {
                try await Paster.pasteClip(try await client.newestRemoteClip())
            } catch {
                notice = error.localizedDescription
                updateIcon()
                NSSound.beep()
            }
        }
    }

    func refresh() async {
        await model.refresh()
        status = model.status
        peers = model.peers
        pending = model.pending
        recent = Array(model.clips.prefix(5))
        reachable = model.reachable
        if let p = status?.paused { paused = p }
        notifier.update(pending)
        if status?.initialized == true { SystemPasswords.syncIdentities(model.logins) }
        BackupFolder.mirror(from: status?.backupDir, lastBackup: status?.lastBackupMs)
        // A device with no identity has nothing to do but set up: bring the window up once, by itself.
        if reachable, let s = status, !s.initialized, !autoOpened, flags.drive == nil, !flags.dumpMenu {
            autoOpened = true
            openMain()
        }
        updateIcon()
    }

    func openMain(section: AppModel.Section? = nil) {
        if let section { model.section = section }
        main.show()
    }

    func updateIcon() {
        guard let b = item.button else { return }
        b.image = MeshMark.templateImage()
        b.title = pending.isEmpty ? "" : " \(pending.count)"
        b.toolTip = reachable ? "Hush" : String(localized: "Hush: hushd is not running")
        b.appearsDisabled = !reachable
    }

    // MARK: menu

    func menuNeedsUpdate(_ m: NSMenu) { rebuild(m) }

    func rebuild(_ m: NSMenu) {
        m.removeAllItems()
        func add(_ title: String, _ sel: Selector?, key: String = "", mods: NSEvent.ModifierFlags = [], enabled: Bool = true, obj: Any? = nil) {
            let i = NSMenuItem(title: title, action: sel, keyEquivalent: key)
            i.keyEquivalentModifierMask = mods
            i.target = self
            i.isEnabled = enabled && sel != nil
            i.representedObject = obj
            m.addItem(i)
        }
        func header(_ t: String) { let i = NSMenuItem(title: t, action: nil, keyEquivalent: ""); i.isEnabled = false; m.addItem(i) }

        if !reachable {
            header(String(localized: "hushd is not running"))
            add(String(localized: "Start hushd"), #selector(startDaemon))
        } else if let s = status {
            header(s.initialized ? s.deviceName : String(localized: "\(s.deviceName) · no identity yet"))
            if !s.initialized { add(String(localized: "Set up Hush…"), #selector(openMainAction)) }
        }

        if !pending.isEmpty {
            m.addItem(.separator())
            header(String(localized: "Waiting for your approval"))
            // Approving happens in the window, where the code is shown large and the person confirms it; the menu
            // only offers to look, or to deny (M14).
            for p in pending {
                add(String(localized: "Review “\(p.name)”  \(p.code)…"), #selector(openDevicesAction))
                add(String(localized: "Deny \(p.name)"), #selector(deny(_:)), obj: p.code)
            }
            add(String(localized: "Review in Hush…"), #selector(openDevicesAction))
        }

        m.addItem(.separator())
        header(String(localized: "Recent clips"))
        if recent.isEmpty { header("  " + String(localized: "none")) }
        for c in recent {
            let t = String(Display.title(c).prefix(48))
            add("  " + t, #selector(copyRecent(_:)), enabled: Display.state(c) != .deviceOffline, obj: c.id)
        }
        add(String(localized: "Open Hush…"), #selector(openMainAction), key: ",", mods: [.command])
        m.addItem(.separator())
        add(String(localized: "Clips…"), #selector(openClips), key: "v", mods: [.command, .option, .shift])
        add(String(localized: "Passwords…"), #selector(openPasswords), key: "p", mods: [.command, .option])
        add(String(localized: "Paste newest from another device"), #selector(pasteNewestAction), key: "v", mods: [.command, .option])

        if !peers.isEmpty {
            m.addItem(.separator())
            header(String(localized: "Devices"))
            for p in peers { header("  \(p.connected ? "●" : "○")  \(p.name)" + (p.connected ? "" : "  " + String(localized: "offline"))) }
        }

        m.addItem(.separator())
        add(paused ? String(localized: "Resume capturing copies") : String(localized: "Pause capturing copies"), #selector(togglePause), enabled: reachable)
        // Revealing, exporting, deleting, approving and removing then ask for Touch ID or the password again.
        if status?.lockEnabled == true {
            add(String(localized: "Lock Passwords"), #selector(lockNow), key: "l", mods: [.command, .control], enabled: status?.locked == false)
        }
        if !AX.trusted {
            add(String(localized: "⚠︎ Allow Accessibility (caret placement, paste, typing)…"), #selector(openAX))
        }
        if let bad = hotkeysOK.filter({ !$0.value }).keys.sorted().first {
            header(String(localized: "Hotkey “\(bad)” is taken by another app"))
        }
        if let n = notice {
            header(n)
            add(String(localized: "Dismiss"), #selector(dismissNotice))
        }
        m.addItem(.separator())
        add(String(localized: "Quit Hush"), #selector(quit), key: "q", mods: [.command])
    }

    @objc func startDaemon() { Task { reachable = await DaemonLauncher.ensureRunning(client); await refresh() } }
    @objc func deny(_ s: NSMenuItem) { if let c = s.representedObject as? String { Task { try? await client.deny(code: c); await refresh() } } }
    @objc func copyRecent(_ s: NSMenuItem) {
        guard let id = s.representedObject as? String else { return }
        Task {
            if let c = try? await client.clipGet(id: id) { try? Paster.write(c, to: .general) }
        }
    }
    @objc func openMainAction() { openMain() }
    @objc func openDevicesAction() { openMain(section: .devices) }
    @objc func openClips() { showPopup(.clips) }
    @objc func openPasswords() { showPopup(.passwords) }
    @objc func pasteNewestAction() { pasteNewest() }
    @objc func lockNow() { Task { try? await client.lock(); await refresh() } }
    @objc func togglePause() { Task { paused.toggle(); try? await client.pause(paused); await refresh() } }
    @objc func openAX() { AX.openSettings() }
    @objc func dismissNotice() { notice = nil; updateIcon() }
    @objc func quit() { NSApp.terminate(nil) }

    // MARK: debug

    func runDebug(_ mode: PopupModel.Mode) async {
        func frontmost() -> String { NSWorkspace.shared.frontmostApplication?.bundleIdentifier ?? "none" }
        let before = frontmost()
        var dbg = DebugOptions(); dbg.capturable = flags.capturable
        await popup.present(mode, debug: dbg)
        try? await Task.sleep(nanoseconds: 700_000_000)
        let after = frontmost()
        let f = popup.panel.frame
        print("frontmost_before=\(before) frontmost_after=\(after) unchanged=\(before == after)")
        print("panel_key=\(popup.panel.isKeyWindow) app_active=\(NSApp.isActive) ax_trusted=\(AX.trusted)")
        print("anchor=\(popup.anchor?.kind.rawValue ?? "none") rect=\(popup.anchor?.rect ?? .zero)")
        print("panel_frame=\(f) rows=\(popup.model.count) chip=\(popup.model.chip ?? "-") window_id=\(popup.panel.windowNumber)")
        if let p = flags.snapshot { popup.snapshot(to: p); print("snapshot=\(p)") }
        fflush(stdout)
        try? await Task.sleep(nanoseconds: UInt64(flags.hold * 1_000_000_000))
        NSApp.terminate(nil)
    }

    #if DEBUG
    /// Hidden `--paste-check`: whether this build (the sandboxed one too) can type and paste into another app.
    /// TextEdit must be frontmost with an empty document. Demo text only; the clipboard is put back after.
    func pasteCheck() async {
        func sleep(_ ms: UInt64) async { try? await Task.sleep(nanoseconds: ms * 1_000_000) }
        func editorText() -> String {
            guard let app = AX.frontmost() else { return "" }
            let el = AXUIElementCreateApplication(app.processIdentifier)
            guard let f = AX.attr(el, kAXFocusedUIElementAttribute), CFGetTypeID(f) == AXUIElementGetTypeID() else { return "" }
            return AX.attr(f as! AXUIElement, kAXValueAttribute) as? String ?? ""
        }
        let front = NSWorkspace.shared.frontmostApplication
        print("sandboxed=\(ProcessInfo.processInfo.environment["APP_SANDBOX_CONTAINER_ID"] != nil) trusted=\(AX.trusted) front=\(front?.bundleIdentifier ?? "none")")
        if !AX.trusted { _ = AX.request() } // the system prompt, so the test copy can be allowed
        guard AX.trusted, front?.bundleIdentifier == "com.apple.TextEdit" else { print("ABORT"); fflush(stdout); return }
        if let pid = front?.processIdentifier {
            var v: CFTypeRef?
            let e1 = AXUIElementCopyAttributeValue(AXUIElementCreateApplication(pid), kAXFocusedUIElementAttribute as CFString, &v)
            var w: CFTypeRef?
            let e2 = AXUIElementCopyAttributeValue(AXUIElementCreateApplication(pid), kAXFocusedWindowAttribute as CFString, &w)
            print("ax focused-element=\(e1.rawValue) focused-window=\(e2.rawValue) anchor=\(AX.resolveAnchor(for: front).kind.rawValue)")
        }
        let before = NSPasteboard.general.changeCount
        do { try await Paster.typeLogin(username: "alex@example.com", password: "correct-horse-battery", tabBetween: false, into: front?.processIdentifier) }
        catch { print("type failed: \(error)") }
        await sleep(600)
        let clip = try? JSONDecoder().decode(ClipContent.self, from: Data(#"{"id":"demo","mime":"text/plain","data":"IHBhc3RlZC1mcm9tLWlQaG9uZQ=="}"#.utf8))
        if let clip { do { try await Paster.pasteClip(clip) } catch { print("paste failed: \(error)") } }
        await sleep(800)
        let t = editorText()
        print("typed=\(t.contains("alex@example.comcorrect-horse-battery")) pasted=\(t.contains("pasted-from-iPhone")) clipboard_changed_then_restored=\(NSPasteboard.general.changeCount != before)")
        print("editor=\(t)")
        fflush(stdout)
    }
    #endif

    // MARK: self test (hidden): drives the real hotkeys, popup, typing and paste against TextEdit

    func selftest() async {
        var failures = 0
        func check(_ name: String, _ ok: Bool, _ detail: String = "") {
            print("\(ok ? "PASS" : "FAIL")  \(name)\(detail.isEmpty ? "" : "  (\(detail))")")
            if !ok { failures += 1 }
        }
        func sleep(_ ms: UInt64) async { try? await Task.sleep(nanoseconds: ms * 1_000_000) }
        func frontID() -> String { NSWorkspace.shared.frontmostApplication?.bundleIdentifier ?? "none" }
        func editorText() -> String? {
            guard let app = AX.frontmost() else { return nil }
            let el = AXUIElementCreateApplication(app.processIdentifier)
            guard let f = AX.attr(el, kAXFocusedUIElementAttribute), CFGetTypeID(f) == AXUIElementGetTypeID() else { return nil }
            return AX.attr(f as! AXUIElement, kAXValueAttribute) as? String
        }
        func press(_ code: CGKeyCode, _ flags: CGEventFlags = []) { Paster.postKey(code, flags: flags) }

        guard frontID() == "com.apple.TextEdit", AX.trusted else {
            print("ABORT  TextEdit must be frontmost and Accessibility granted (front=\(frontID()), trusted=\(AX.trusted))")
            return
        }
        // Keep the user's clipboard intact.
        let pb = NSPasteboard.general
        let saved = Paster.snapshot(pb)
        defer { Paster.restore(saved, to: pb) }

        check("hotkeys registered", Hotkeys.shared.registeredCount == 3, "\(hotkeysOK)")

        // 1. Credentials picker by real hotkey (⌥⌘P), choose the first login with Return.
        press(35, [.maskAlternate, .maskCommand]); await sleep(900)
        check("⌥⌘P opens the credentials popup", popup.isVisible && popup.mode == .passwords)
        check("TextEdit stays frontmost with the popup open", frontID() == "com.apple.TextEdit", frontID())
        check("popup anchored at the caret", popup.anchor?.kind == .caret, popup.anchor?.kind.rawValue ?? "none")
        check("context chip is github", popup.model.chip == "github", popup.model.chip ?? "-")
        press(36); await sleep(1200) // Return: type the password
        check("popup closed after choosing", !popup.isVisible)
        let t1 = editorText() ?? ""
        check("password typed into the editor", t1.contains("hunter2, ok"))
        check("password is not on the clipboard", pb.string(forType: .string)?.contains("hunter2") != true)

        // 2. Same popup: tab = username, Tab key, password, on the second entry.
        press(35, [.maskAlternate, .maskCommand]); await sleep(700)
        press(125); await sleep(150) // down
        press(48); await sleep(1500)  // Tab
        let t2 = editorText() ?? ""
        check("user-then-pass typed username and password", t2.contains("mjaskols") && t2.contains("w0rk-pw"))

        // 3. Esc closes without typing.
        let before = editorText() ?? ""
        press(35, [.maskAlternate, .maskCommand]); await sleep(700)
        check("popup reopens", popup.isVisible)
        press(53); await sleep(400)
        check("esc closes it and types nothing", !popup.isVisible && (editorText() ?? "") == before)

        // 4. Clips picker (⌥⇧⌘V): search, then paste the matching remote clip; clipboard must be restored.
        let sentinel = "clipboard-sentinel-\(UInt32.random(in: 0..<1000000))"
        pb.clearContents(); pb.setString(sentinel, forType: .string)
        press(9, [.maskAlternate, .maskCommand, .maskShift]); await sleep(900)
        check("⌥⇧⌘V opens the clips popup", popup.isVisible && popup.mode == .clips)
        press(35); press(15); press(34); await sleep(400) // real keystrokes: p r i
        check("typing reaches the search field", popup.model.query == "pri", popup.model.query)
        popup.model.query = "pricing"; await sleep(300) // finish the word without more key events
        check("search narrows the list", popup.model.visibleClips.count == 1, "\(popup.model.visibleClips.count)")
        press(36); await sleep(1800) // Return: fetch on demand, then Cmd+V
        let t3 = editorText() ?? ""
        check("on-demand clip fetched and pasted", t3.contains("https://example.com/pricing"))
        check("clipboard restored after paste", pb.string(forType: .string) == sentinel)

        // 5. Paste newest from another device (⌥⌘V).
        press(9, [.maskAlternate, .maskCommand]); await sleep(1800)
        let t4 = editorText() ?? ""
        check("⌥⌘V pasted a clip from the other device", t4.count > t3.count, "\(t3.count) -> \(t4.count)")
        check("clipboard restored again", pb.string(forType: .string) == sentinel)

        // 6. Quick-pick with a digit on an empty search.
        press(35, [.maskAlternate, .maskCommand]); await sleep(700)
        popup.model.dropChip(); await sleep(200)
        press(18); await sleep(1500) // "1"
        check("digit quick-pick typed a password", (editorText() ?? "").count > t4.count)

        print(failures == 0 ? "SELFTEST OK" : "SELFTEST FAILED: \(failures)")
        fflush(stdout)
    }
}
