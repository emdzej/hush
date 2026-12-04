import AppKit
import ApplicationServices
import HushKit

/// Where a popup should appear, in Cocoa screen coordinates.
struct Anchor {
    enum Kind: String { case caret, element, pointer, window }
    var rect: CGRect
    var kind: Kind
}

/// What the user was doing when the hotkey fired.
struct FrontContext {
    var app: NSRunningApplication?
    var appName: String?
    var windowTitle: String?
}

enum AX {
    /// `HUSHMAC_ASSUME_UNTRUSTED=1` simulates a missing Accessibility grant, to exercise the fallbacks.
    static var trusted: Bool {
        if ProcessInfo.processInfo.environment["HUSHMAC_ASSUME_UNTRUSTED"] == "1" { return false }
        return AXIsProcessTrusted()
    }

    /// The frontmost application, never ourselves.
    static func frontmost() -> NSRunningApplication? {
        guard let a = NSWorkspace.shared.frontmostApplication, a.processIdentifier != getpid() else { return nil }
        return a
    }

    static func attr(_ el: AXUIElement, _ name: String) -> CFTypeRef? {
        var v: CFTypeRef?
        return AXUIElementCopyAttributeValue(el, name as CFString, &v) == .success ? v : nil
    }

    private static func value<T>(_ v: CFTypeRef?, _ type: AXValueType, as: T.Type, zero: T) -> T? {
        guard let v = v, CFGetTypeID(v) == AXValueGetTypeID() else { return nil }
        var out = zero
        let ok = withUnsafeMutablePointer(to: &out) { AXValueGetValue(v as! AXValue, type, $0) }
        return ok ? out : nil
    }

    static func frame(of el: AXUIElement) -> CGRect? {
        guard let p = value(attr(el, kAXPositionAttribute), .cgPoint, as: CGPoint.self, zero: .zero),
              let s = value(attr(el, kAXSizeAttribute), .cgSize, as: CGSize.self, zero: .zero) else { return nil }
        return CGRect(origin: p, size: s)
    }

    /// The text caret in AX coordinates. Many apps give an empty rectangle for a zero-length selection,
    /// so fall back to the edge of the neighbouring character.
    static func caretRect(of el: AXUIElement) -> CGRect? {
        guard var range = value(attr(el, kAXSelectedTextRangeAttribute), .cfRange, as: CFRange.self, zero: CFRange()) else { return nil }
        func bounds(_ r: CFRange) -> CGRect? {
            var rr = r
            guard let v = AXValueCreate(.cfRange, &rr) else { return nil }
            var out: CFTypeRef?
            guard AXUIElementCopyParameterizedAttributeValue(el, kAXBoundsForRangeParameterizedAttribute as CFString, v, &out) == .success else { return nil }
            return value(out, .cgRect, as: CGRect.self, zero: .zero)
        }
        if let r = bounds(range), Geometry.usable(r), r.height > 0 { return r }
        if range.location > 0, let r = bounds(CFRange(location: range.location - 1, length: 1)), Geometry.usable(r), r.height > 0 {
            return CGRect(x: r.maxX, y: r.minY, width: 0, height: r.height)
        }
        range.length = 1
        if let r = bounds(range), Geometry.usable(r), r.height > 0 { return CGRect(x: r.minX, y: r.minY, width: 0, height: r.height) }
        return nil
    }

    static func context(for app: NSRunningApplication?) -> FrontContext {
        var ctx = FrontContext(app: app, appName: app?.localizedName, windowTitle: nil)
        guard trusted, let app = app else { return ctx }
        let el = AXUIElementCreateApplication(app.processIdentifier)
        AXUIElementSetMessagingTimeout(el, 0.3)
        if let w = attr(el, kAXFocusedWindowAttribute), CFGetTypeID(w) == AXUIElementGetTypeID(),
           let t = attr(w as! AXUIElement, kAXTitleAttribute) as? String { ctx.windowTitle = t }
        return ctx
    }

    /// caret -> focused element -> pointer -> centre of the focused window.
    static func resolveAnchor(for app: NSRunningApplication?) -> Anchor {
        let primaryHeight = NSScreen.screens.first?.frame.height ?? 0
        let mouse = NSEvent.mouseLocation
        let pointer = Anchor(rect: CGRect(origin: mouse, size: .zero), kind: .pointer)
        guard trusted, let app = app else { return pointer }

        let appEl = AXUIElementCreateApplication(app.processIdentifier)
        AXUIElementSetMessagingTimeout(appEl, 0.3)
        // Electron and Chromium only build their accessibility tree when asked.
        AXUIElementSetAttributeValue(appEl, "AXManualAccessibility" as CFString, kCFBooleanTrue)

        if let f = attr(appEl, kAXFocusedUIElementAttribute), CFGetTypeID(f) == AXUIElementGetTypeID() {
            let el = f as! AXUIElement
            if let r = caretRect(of: el) {
                return Anchor(rect: Geometry.cocoaRect(fromAX: r, primaryHeight: primaryHeight), kind: .caret)
            }
            if let r = frame(of: el), Geometry.usable(r), r.width > 0, r.height > 0 {
                return Anchor(rect: Geometry.cocoaRect(fromAX: r, primaryHeight: primaryHeight), kind: .element)
            }
        }
        if NSScreen.screens.contains(where: { $0.frame.contains(mouse) }) { return pointer }
        if let w = attr(appEl, kAXFocusedWindowAttribute), CFGetTypeID(w) == AXUIElementGetTypeID(),
           let r = frame(of: w as! AXUIElement) {
            let c = Geometry.cocoaRect(fromAX: r, primaryHeight: primaryHeight)
            return Anchor(rect: CGRect(x: c.midX, y: c.midY, width: 0, height: 0), kind: .window)
        }
        return pointer
    }

    /// Debug: print how each step of anchoring behaves for the frontmost app.
    static func dump() {
        guard let app = frontmost() else { print("ax: no frontmost app"); return }
        print("ax: app=\(app.localizedName ?? "?") pid=\(app.processIdentifier) trusted=\(trusted)")
        let el = AXUIElementCreateApplication(app.processIdentifier)
        AXUIElementSetMessagingTimeout(el, 0.5)
        var v: CFTypeRef?
        let r = AXUIElementCopyAttributeValue(el, kAXFocusedUIElementAttribute as CFString, &v)
        print("ax: focusedUIElement status=\(r.rawValue)")
        if r == .success, let f = v, CFGetTypeID(f) == AXUIElementGetTypeID() {
            let fe = f as! AXUIElement
            print("ax: role=\(attr(fe, kAXRoleAttribute) as? String ?? "?") frame=\(frame(of: fe).map { "\($0)" } ?? "nil") caret=\(caretRect(of: fe).map { "\($0)" } ?? "nil")")
        }
        var w: CFTypeRef?
        let wr = AXUIElementCopyAttributeValue(el, kAXFocusedWindowAttribute as CFString, &w)
        print("ax: focusedWindow status=\(wr.rawValue)")
        if wr == .success, let w = w, CFGetTypeID(w) == AXUIElementGetTypeID() {
            print("ax: window title=\(attr(w as! AXUIElement, kAXTitleAttribute) as? String ?? "nil")")
        }
        var wins: CFTypeRef?
        let lr = AXUIElementCopyAttributeValue(el, kAXWindowsAttribute as CFString, &wins)
        print("ax: windows status=\(lr.rawValue) count=\((wins as? [AnyObject])?.count ?? -1)")
    }

    /// Asks macOS for the permission. This is what adds Hush to the list in System Settings (Accessibility; on
    /// macOS 27 "Device Control and Data Access"); without it the app is not listed at all.
    @discardableResult
    static func request() -> Bool {
        AXIsProcessTrustedWithOptions([kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary)
    }

    /// Once per install, on the first launch without the permission: ask, so Hush is listed when the user looks.
    static func requestOnFirstLaunch() {
        let key = "askedForAccessibility"
        guard !trusted, !UserDefaults.standard.bool(forKey: key) else { return }
        UserDefaults.standard.set(true, forKey: key)
        request()
    }

    static func openSettings() {
        request()
        if let u = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
            NSWorkspace.shared.open(u)
        }
    }
}
