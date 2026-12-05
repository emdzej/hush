import AppKit
import Combine
import SwiftUI
import UserNotifications
import HushKit

/// The management window. The app normally lives in the menu bar only (accessory policy); while this window is
/// open it becomes a regular app (Dock icon, app menu), and goes back when the window closes. The pickers are
/// separate non-activating panels and are not affected.
@MainActor
final class MainWindowController: NSObject, NSWindowDelegate {
    let model: AppModel
    private(set) var window: NSWindow?
    private var bag = Set<AnyCancellable>()
    /// Debug: let screen capture see the window even while the recovery phrase is up.
    var capturable = false
    var startDaemon: () -> Void = {}

    init(model: AppModel) { self.model = model }

    var isVisible: Bool { window?.isVisible ?? false }

    func show() {
        if window == nil { build() }
        NSApp.setActivationPolicy(.regular)
        window?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    private func build() {
        let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 980, height: 660),
                         styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        w.title = "Hush"
        // The sidebar runs to the top edge with the traffic lights on it; the section title lives in the toolbar row.
        w.titlebarAppearsTransparent = true
        w.titleVisibility = .hidden
        w.isReleasedWhenClosed = false
        w.minSize = NSSize(width: 860, height: 580)
        w.delegate = self
        // A hosting controller (not a bare hosting view) so SwiftUI's toolbar, search field and window title work.
        let host = NSHostingController(rootView: RootView(model: model, startDaemon: { [weak self] in self?.startDaemon() }))
        host.sceneBridgingOptions = .all     // macOS 14+: SwiftUI's toolbar, search field and title reach the window
        w.contentViewController = host
        w.toolbarStyle = .unified
        w.setContentSize(NSSize(width: 980, height: 660))
        w.center()
        window = w
        // While the recovery phrase or any other secret is on screen, keep the window out of screenshots and screen
        // recordings (M18, L22).
        model.$recoveryPhrase.combineLatest(model.$secretsOnScreen)
            .receive(on: RunLoop.main)
            .sink { [weak self, weak w] phrase, secrets in
                guard let self else { return }
                w?.sharingType = ((phrase != nil || secrets > 0) && !self.capturable) ? NSWindow.SharingType.none : NSWindow.SharingType.readOnly
            }
            .store(in: &bag)
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        guard model.recoveryPhrase != nil else { return true }
        // The identity exists but the words have not been confirmed: they are shown only once, so closing would lose them.
        let a = NSAlert()
        a.messageText = String(localized: "Save your recovery phrase first")
        a.informativeText = String(localized: "The 24 words are shown only once. If you close this window before saving or writing them down, you can never see them again.")
        a.addButton(withTitle: String(localized: "Keep the window open"))
        a.addButton(withTitle: String(localized: "Close anyway"))
        a.beginSheetModal(for: sender) { r in if r == .alertSecondButtonReturn { self.model.confirmPhrase(); sender.close() } }
        return false
    }

    func windowWillClose(_ n: Notification) {
        model.confirmPhrase()
        NSApp.setActivationPolicy(.accessory)
    }

    /// Render the window contents to a PNG (no screen-recording permission needed, and nothing else on the desktop).
    func snapshot(to path: String) {
        guard let v = window?.contentView?.superview ?? window?.contentView, let rep = v.bitmapImageRepForCachingDisplay(in: v.bounds) else { return }
        v.cacheDisplay(in: v.bounds, to: rep)
        if let data = rep.representation(using: .png, properties: [:]) { try? data.write(to: URL(fileURLWithPath: path)) }
    }
}

/// A standard main menu: without an Edit menu the text fields cannot paste, and without Quit/Close there is no
/// keyboard way out while the window is open.
enum MainMenu {
    @MainActor
    static func install() {
        let main = NSMenu()
        func submenu(_ title: String, _ items: [NSMenuItem]) {
            let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
            let m = NSMenu(title: title)
            items.forEach(m.addItem)
            item.submenu = m
            main.addItem(item)
        }
        func mi(_ title: String, _ sel: Selector?, _ key: String, _ mods: NSEvent.ModifierFlags = [.command]) -> NSMenuItem {
            let i = NSMenuItem(title: title, action: sel, keyEquivalent: key)
            i.keyEquivalentModifierMask = mods
            return i
        }
        submenu("Hush", [mi(String(localized: "Hide Hush"), #selector(NSApplication.hide(_:)), "h"), .separator(),
                         mi(String(localized: "Quit Hush"), #selector(NSApplication.terminate(_:)), "q")])
        submenu(String(localized: "menu.edit", defaultValue: "Edit"), [mi(String(localized: "Undo"), Selector(("undo:")), "z"), mi(String(localized: "Redo"), Selector(("redo:")), "z", [.command, .shift]), .separator(),
                         mi(String(localized: "Cut"), #selector(NSText.cut(_:)), "x"), mi(String(localized: "Copy"), #selector(NSText.copy(_:)), "c"),
                         mi(String(localized: "Paste"), #selector(NSText.paste(_:)), "v"), mi(String(localized: "Select All"), #selector(NSText.selectAll(_:)), "a")])
        submenu(String(localized: "Window"), [mi(String(localized: "Close"), #selector(NSWindow.performClose(_:)), "w"), mi(String(localized: "Minimize"), #selector(NSWindow.performMiniaturize(_:)), "m")])
        NSApp.mainMenu = main
    }
}

/// Tells the user when a device is waiting for approval, even if Hush is in the background.
@MainActor
final class JoinNotifier: NSObject, UNUserNotificationCenterDelegate {
    var onOpen: () -> Void = {}
    private var tracker = PendingTracker()
    private var asked = false
    /// Notifications need a real app bundle; a development binary has none.
    private var available: Bool { Bundle.main.bundlePath.hasSuffix(".app") && Bundle.main.bundleIdentifier != nil }

    func update(_ pending: [PendingJoin]) {
        let fresh = tracker.newRequests(pending)
        guard available, !fresh.isEmpty else { return }
        let center = UNUserNotificationCenter.current()
        center.delegate = self
        if !asked { asked = true; center.requestAuthorization(options: [.alert, .sound]) { _, _ in } }
        for p in fresh {
            let c = UNMutableNotificationContent()
            c.title = String(localized: "“\(p.name)” wants to join your Hush network")
            c.body = String(localized: "Open Hush and approve it only if its code is \(p.code).")
            center.add(UNNotificationRequest(identifier: "join-\(p.code)", content: c, trigger: nil))
        }
    }

    nonisolated func userNotificationCenter(_ c: UNUserNotificationCenter, didReceive r: UNNotificationResponse, withCompletionHandler done: @escaping () -> Void) {
        Task { @MainActor in self.onOpen() }
        done()
    }

    nonisolated func userNotificationCenter(_ c: UNUserNotificationCenter, willPresent n: UNNotification, withCompletionHandler done: @escaping (UNNotificationPresentationOptions) -> Void) {
        done([.banner, .sound])
    }
}
