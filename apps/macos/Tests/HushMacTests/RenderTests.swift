import AppKit
import SwiftUI
import XCTest
import HushKit
@testable import HushMac

/// Renders the real window views without ever showing a window or activating the app: the window is created and laid
/// out but never ordered front, and the activation policy is `.prohibited`. PNGs go to $HUSHMAC_RENDER_OUT when set.
@MainActor
final class RenderTests: XCTestCase {
    static let outDir = ProcessInfo.processInfo.environment["HUSHMAC_RENDER_OUT"]

    override class func setUp() {
        MainActor.assumeIsolated { _ = NSApplication.shared; NSApp.setActivationPolicy(.prohibited) }
        // Demo values only: never the real account name or this Mac's addresses.
        OnboardingView.suggestedName = { "Alex" }
        // A test process has no app bundle: give it the real icon so the welcome screen looks as shipped.
        let icon = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../../../../assets/brand/icon-1024.png")
        MainActor.assumeIsolated { if let img = NSImage(contentsOf: icon.standardized) { NSApp.applicationIconImage = img } }
        LocalAddresses.override = [.init(ip: "192.168.1.20", kind: .lan), .init(ip: "100.101.12.7", kind: .tailnet)]
    }

    // MARK: demo data (neutral)

    func decode<T: Decodable>(_ json: String, as: T.Type = T.self) -> T {
        let d = JSONDecoder()
        d.keyDecodingStrategy = .convertFromSnakeCase
        return try! d.decode(T.self, from: Data(json.utf8))
    }

    func model(initialized: Bool = true) -> AppModel {
        let m = AppModel(client: HushClient(socketPath: "/tmp/hushmac-render-none.sock"))
        m.loaded = true
        m.reachable = true
        m.status = decode(#"{"device_name":"MacBook Pro","device_key":"19d00a02a1b4c2e8","initialized":\#(initialized),"identity_name":"Alex","net_id":\#(initialized ? "\"6ed1a0cd838a57cb\"" : "null"),"listen":"0.0.0.0:4433","devices":2,"connected":1,"joining_code":null,"pending_joins":0,"paused":false,"key_epoch":0}"#)
        guard initialized else { return m }
        m.devices = decode(#"[{"name":"MacBook Pro","key":"19d00a02a1b4c2e8","issued_ms":1,"this":true},{"name":"iPad","key":"7c0e4b9a55d1f3a6","issued_ms":2,"this":false}]"#)
        m.peers = decode(#"[{"name":"iPad","key":"7c0e4b9a55d1f3a6","connected":true,"addrs":["10.0.0.7:4433"]}]"#)
        let now = UInt64(Date().timeIntervalSince1970 * 1000)
        m.clips = decode("""
        [{"id":"c1","origin":"7c0e4b9a55d1f3a6","origin_name":"iPad","created_ms":\(now - 20_000),"mime":"text/plain","size":27,"snippet":"https://example.com/pricing","cached":false,"pinned":false,"online":true},
         {"id":"c2","origin":"19d00a02a1b4c2e8","origin_name":"MacBook Pro","created_ms":\(now - 90_000),"mime":"text/plain","size":44,"snippet":"Remember to renew the domain before the 15th","cached":true,"pinned":true,"online":true},
         {"id":"c3","origin":"7c0e4b9a55d1f3a6","origin_name":"iPad","created_ms":\(now - 300_000),"mime":"image/png","size":43265,"name":"Screenshot.png","cached":false,"pinned":false,"online":true},
         {"id":"c4","origin":"aa","origin_name":"Pixel 9","created_ms":\(now - 3_600_000),"mime":"text/plain","size":50,"snippet":"Meeting moved to Thursday, see the calendar invite","cached":false,"pinned":false,"online":false}]
        """)
        m.logins = decode(#"[{"id":"l1","title":"Bank","url":"https://bank.example.com","username":"alex-4821"},{"id":"l2","title":"Fastmail","url":"https://app.fastmail.com","username":"alex@example.com"},{"id":"l3","title":"GitHub","url":"https://github.com","username":"alex@example.com"},{"id":"l4","title":"GitHub (work)","url":"https://github.com","username":"alex.work"},{"id":"l5","title":"Netflix","url":"https://netflix.com","username":"alex@example.com"}]"#)
        return m
    }

    // MARK: rendering

    /// Lay the view out in a window that is never shown, and draw the whole window frame (title bar included).
    func render(_ root: some View, size: CGSize = CGSize(width: 980, height: 660), dark: Bool = false, name: String) throws -> NSBitmapImageRep {
        let host = NSHostingController(rootView: root)
        host.sceneBridgingOptions = .all
        let w = NSWindow(contentRect: NSRect(origin: .zero, size: size),
                         styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        w.titlebarAppearsTransparent = true
        w.titleVisibility = .hidden
        w.toolbarStyle = .unified
        w.isReleasedWhenClosed = false
        w.contentViewController = host
        w.setContentSize(size)
        w.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
        // Never ordered front: nothing appears on screen and nothing takes focus.
        for _ in 0..<12 {
            w.contentView?.layoutSubtreeIfNeeded()
            RunLoop.main.run(until: Date().addingTimeInterval(0.12))
        }
        XCTAssertFalse(w.isVisible, "the render window must never be shown")
        XCTAssertFalse(NSApp.isActive, "rendering must not activate the app")
        let frame = try XCTUnwrap(w.contentView?.superview ?? w.contentView)
        let rep = try XCTUnwrap(frame.bitmapImageRepForCachingDisplay(in: frame.bounds))
        frame.cacheDisplay(in: frame.bounds, to: rep)
        if let dir = Self.outDir {
            try? FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
            try rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: "\(dir)/\(name).png"))
        }
        w.close()
        return rep
    }

    /// A render that came out blank or uniform means the view did not lay out.
    func assertDrawn(_ rep: NSBitmapImageRep, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        var seen = Set<UInt32>()
        let step = max(1, rep.pixelsWide / 40)
        for y in stride(from: 0, to: rep.pixelsHigh, by: max(1, rep.pixelsHigh / 40)) {
            for x in stride(from: 0, to: rep.pixelsWide, by: step) {
                if let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) {
                    seen.insert(UInt32(c.redComponent * 255) << 16 | UInt32(c.greenComponent * 255) << 8 | UInt32(c.blueComponent * 255))
                }
            }
        }
        XCTAssertGreaterThan(seen.count, 6, "\(what) rendered as a flat image", file: file, line: line)
    }

    // MARK: tests

    func testWelcome() throws {
        assertDrawn(try render(RootView(model: model(initialized: false), startDaemon: {}), name: "welcome"), "welcome")
    }

    func testPhraseScreen() throws {
        let m = model(initialized: true)
        // Placeholder words for the picture: not a real phrase.
        m.previewPhrase("anchor velvet orbit plume harbor timber quartz meadow lantern copper willow ember falcon granite horizon ivory juniper kettle lagoon marble nectar opal pebble summit")
        assertDrawn(try render(RootView(model: m, startDaemon: {}), name: "phrase"), "phrase screen")
    }

    func testMainWindowSections() throws {
        for s in AppModel.Section.allCases {
            let m = model()
            m.section = s
            m.pending = s == .devices ? decode(#"[{"code":"655 692","name":"iPad","key":"7c0e4b9a"}]"#) : []
            assertDrawn(try render(RootView(model: m, startDaemon: {}), name: "main-\(s.rawValue)"), "main \(s.rawValue)")
        }
    }

    func testMainWindowDark() throws {
        let m = model(); m.section = .passwords
        assertDrawn(try render(RootView(model: m, startDaemon: {}), dark: true, name: "main-passwords-dark"), "dark passwords")
    }

    /// A demo network (not a real one), its QR code made here by Core Image since no hushd runs in the test.
    func testWifiDetail() throws {
        let entry = VaultEntry(id: "w1", title: "Home", url: "", username: "", password: "correct-horse-42", notes: "",
                               wifi: WifiNetwork(ssid: "Home", security: .wpa, hidden: false))
        let text = "WIFI:T:WPA;S:Home;P:correct-horse-42;;"
        let f = CIFilter(name: "CIQRCodeGenerator", parameters: ["inputMessage": Data(text.utf8), "inputCorrectionLevel": "M"])!
        let img = f.outputImage!
        let rep = NSBitmapImageRep(ciImage: img)
        let n = rep.pixelsWide
        var bits = ""
        for y in 0..<n { for x in 0..<n { bits += (rep.colorAt(x: x, y: y)?.brightnessComponent ?? 1) < 0.5 ? "1" : "0" } }
        let share = WifiShare(ssid: "Home", security: "wpa", hidden: false, password: entry.password, qr: text, qrSize: n, qrModules: bits)
        let m = model()
        let view = WifiDetail(id: "w1", entry: entry, network: entry.wifi!, model: m, share: share).frame(width: 520, height: 640)
        assertDrawn(try render(view, size: CGSize(width: 520, height: 640), name: "wifi-detail"), "Wi-Fi detail")
    }
}
