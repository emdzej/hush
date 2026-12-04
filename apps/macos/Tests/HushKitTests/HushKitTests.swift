import XCTest
@testable import HushKit

private func reply(_ json: String) -> Data { Data(json.utf8) }

final class DecodeTests: XCTestCase {
    // Fixtures are what hushd actually prints (see crates/hush-daemon/src/ipc.rs).

    func testStatus() throws {
        let s: HushStatus = try HushClient.decodeReply(reply(#"""
        {"ok":true,"data":{"device_name":"laptop","device_key":"ab12","initialized":true,"net_id":"e801a53e749fa98f","listen":"127.0.0.1:4433","devices":2,"connected":1,"joining_code":null,"pending_joins":1},"error":null}
        """#))
        XCTAssertEqual(s.deviceName, "laptop")
        XCTAssertEqual(s.netId, "e801a53e749fa98f")
        XCTAssertNil(s.joiningCode)
        XCTAssertEqual(s.pendingJoins, 1)
    }

    func testUninitialisedStatusHasNoNet() throws {
        let s: HushStatus = try HushClient.decodeReply(reply(#"""
        {"ok":true,"data":{"device_name":"x","device_key":"k","initialized":false,"net_id":null,"listen":"0.0.0.0:4433","devices":0,"connected":0,"joining_code":"109 991","pending_joins":0},"error":null}
        """#))
        XCTAssertFalse(s.initialized)
        XCTAssertNil(s.netId)
        XCTAssertEqual(s.joiningCode, "109 991")
    }

    func testClipList() throws {
        let c: [ClipSummary] = try HushClient.decodeReply(reply(#"""
        {"ok":true,"data":[
         {"id":"91a34824","origin":"aa","origin_name":"laptop","created_ms":1764842000000,"mime":"text/plain","size":27,"snippet":"https://example.com/pricing","cached":false,"pinned":false,"online":true},
         {"id":"c85a9114","origin":"bb","origin_name":"","created_ms":1764842000500,"mime":"image/png","size":312000,"snippet":null,"cached":true,"pinned":true,"online":false}
        ],"error":null}
        """#))
        XCTAssertEqual(c.count, 2)
        XCTAssertEqual(c[0].snippet, "https://example.com/pricing")
        XCTAssertNil(c[1].snippet)
        XCTAssertEqual(c[1].createdMs, 1764842000500)
        XCTAssertTrue(c[1].pinned)
    }

    func testVaultListGetAndClipGet() throws {
        let l: [EntrySummary] = try HushClient.decodeReply(reply(#"{"ok":true,"data":[{"id":"fd49b751","title":"GitHub","url":"https://github.com","username":"michal"}],"error":null}"#))
        XCTAssertEqual(l.first?.username, "michal")

        let e: VaultEntry = try HushClient.decodeReply(reply(#"{"ok":true,"data":{"id":"fd49b751","title":"GitHub","url":"https://github.com","username":"michal","password":"hunter2, ok","notes":""},"error":null}"#))
        XCTAssertEqual(e.password, "hunter2, ok")

        let c: ClipContent = try HushClient.decodeReply(reply(#"{"ok":true,"data":{"id":"91a34824","mime":"text/plain","data":"aGVsbG8="},"error":null}"#))
        XCTAssertEqual(String(data: c.bytes, encoding: .utf8), "hello")
    }

    func testPeersPendingAndEmpty() throws {
        let p: [HushPeer] = try HushClient.decodeReply(reply(#"{"ok":true,"data":[{"name":"phone","key":"bc05","connected":true,"addrs":["127.0.0.1:44332"]}],"error":null}"#))
        XCTAssertEqual(p.first?.addrs, ["127.0.0.1:44332"])
        let j: [PendingJoin] = try HushClient.decodeReply(reply(#"{"ok":true,"data":[{"code":"109 991","name":"phone","key":"bc05cda1"}],"error":null}"#))
        XCTAssertEqual(j.first?.code, "109 991")
        let _: Empty = try HushClient.decodeReply(reply(#"{"ok":true,"data":{},"error":null}"#))
        let ps: HushClient.PauseState = try HushClient.decodeReply(reply(#"{"ok":true,"data":{"paused":true},"error":null}"#))
        XCTAssertTrue(ps.paused)
    }

    func testEngineErrorsSurface() {
        XCTAssertThrowsError(try { let _: Empty = try HushClient.decodeReply(reply(#"{"ok":false,"data":null,"error":"no pending join with that code"}"#)) }()) {
            XCTAssertEqual($0 as? HushError, .engine("no pending join with that code"))
        }
    }

    func testRequestEncoding() throws {
        let line = try HushClient.encode("clip_get", ["index": 0, "remote_only": true, "copy": false])
        XCTAssertEqual(line.last, 0x0A, "one request per line")
        let obj = try JSONSerialization.jsonObject(with: line) as! [String: Any]
        XCTAssertEqual(obj["cmd"] as? String, "clip_get")
        XCTAssertEqual(obj["remote_only"] as? Bool, true)
        XCTAssertNil(obj["id"], "None is encoded by omission, which serde accepts for Option")
    }

    func testPaths() {
        XCTAssertEqual(HushPaths.socketPath(env: ["HUSH_HOME": "/tmp/h"]), "/tmp/h/hushd.sock")
        XCTAssertTrue(HushPaths.socketPath(env: [:]).hasSuffix("/Library/Application Support/Hush/hushd.sock"))
    }
}

/// A throwaway hushd stand-in on a real Unix socket.
private final class FakeDaemon {
    let path: String
    private var listener: Int32 = -1
    private(set) var received: [String] = []
    private let lock = NSLock()

    init(handler: @escaping (String) -> String) throws {
        path = NSTemporaryDirectory() + "hk-\(UInt32.random(in: 0..<1_000_000)).sock"
        unlink(path)
        listener = socket(AF_UNIX, SOCK_STREAM, 0)
        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        let bytes = Array(path.utf8CString)
        withUnsafeMutablePointer(to: &addr.sun_path) {
            $0.withMemoryRebound(to: CChar.self, capacity: bytes.count) { p in for i in 0..<bytes.count { p[i] = bytes[i] } }
        }
        let rc = withUnsafePointer(to: &addr) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(listener, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) } }
        precondition(rc == 0 && listen(listener, 4) == 0, "fake daemon could not listen")
        let fd = listener
        DispatchQueue.global().async { [weak self] in
            while true {
                let c = accept(fd, nil, nil)
                if c < 0 { return }
                var buf = [UInt8](repeating: 0, count: 65536)
                var got = Data()
                while !got.contains(0x0A) { let n = read(c, &buf, buf.count); if n <= 0 { break }; got.append(buf, count: n) }
                let line = String(decoding: got, as: UTF8.self).trimmingCharacters(in: .newlines)
                self?.lock.lock(); self?.received.append(line); self?.lock.unlock()
                let out = Array((handler(line) + "\n").utf8)
                _ = out.withUnsafeBytes { write(c, $0.baseAddress, $0.count) }
                close(c)
            }
        }
    }

    deinit { close(listener); unlink(path) }
}

final class ClientTests: XCTestCase {
    func testRoundTripOverARealSocket() async throws {
        let d = try FakeDaemon { _ in #"{"ok":true,"data":{"device_name":"laptop","device_key":"k","initialized":true,"net_id":"n","listen":"l","devices":1,"connected":0,"joining_code":null,"pending_joins":0},"error":null}"# }
        let s = try await HushClient(socketPath: d.path).status()
        XCTAssertEqual(s.deviceName, "laptop")
        XCTAssertEqual(d.received.count, 1)
        XCTAssertEqual(d.received[0], #"{"cmd":"status"}"#)
    }

    func testParametersReachTheDaemon() async throws {
        let d = try FakeDaemon { _ in #"{"ok":true,"data":{},"error":null}"# }
        try await HushClient(socketPath: d.path).approve(code: "109 991")
        let obj = try JSONSerialization.jsonObject(with: Data(d.received[0].utf8)) as! [String: Any]
        XCTAssertEqual(obj["cmd"] as? String, "approve")
        XCTAssertEqual(obj["code"] as? String, "109 991")
    }

    func testMissingSocketIsNotRunning() async {
        let c = HushClient(socketPath: "/tmp/definitely-not-here-\(UUID().uuidString).sock")
        do { _ = try await c.status(); XCTFail("should fail") }
        catch { XCTAssertTrue((error as? HushError).map { if case .notRunning = $0 { return true } else { return false } } ?? false) }
    }

    func testEngineErrorBecomesAnError() async throws {
        let d = try FakeDaemon { _ in #"{"ok":false,"data":null,"error":"not initialized"}"# }
        do { _ = try await HushClient(socketPath: d.path).vaultList(); XCTFail("should fail") }
        catch { XCTAssertEqual(error as? HushError, .engine("not initialized")) }
    }
}

final class DisplayTests: XCTestCase {
    func clip(_ snippet: String?, mime: String = "text/plain", cached: Bool = false, online: Bool = true, pinned: Bool = false) -> ClipSummary {
        ClipSummary(id: "i", origin: "o", originName: "laptop", createdMs: 1_000_000, mime: mime, size: 2048, snippet: snippet, cached: cached, pinned: pinned, online: online)
    }

    func testAgeAndSize() {
        XCTAssertEqual(Display.age(createdMs: 1000, nowMs: 3000), "just now")
        XCTAssertEqual(Display.age(createdMs: 0, nowMs: 30_000), "30s ago")
        XCTAssertEqual(Display.age(createdMs: 0, nowMs: 120_000), "2 min ago")
        XCTAssertEqual(Display.age(createdMs: 0, nowMs: 3 * 3_600_000), "3 h ago")
        XCTAssertEqual(Display.age(createdMs: 9, nowMs: 1), "just now", "clock skew must not underflow")
        XCTAssertEqual(Display.size(512), "512 B")
        XCTAssertEqual(Display.size(2048), "2 KB")
        XCTAssertEqual(Display.size(5 * 1_048_576), "5.0 MB")
    }

    func testNamedFilesShowTheirNameAndAreSearchable() throws {
        // `name` arrives from the engine for file clips; older engines omit it (decoded as nil).
        let json = #"{"id":"a1","origin":"o","origin_name":"iPad","created_ms":1,"mime":"application/pdf","size":2048,"name":"invoice-2026-11.pdf","snippet":null,"cached":false,"pinned":false,"online":true}"#
        let c = try HushClient.decoder.decode(ClipSummary.self, from: Data(json.utf8))
        XCTAssertEqual(Display.title(c), "invoice-2026-11.pdf, 2 KB")
        XCTAssertEqual(Display.filter([c], query: "invoice").count, 1)
        let old = #"{"id":"a2","origin":"o","origin_name":"iPad","created_ms":1,"mime":"image/png","size":2048,"snippet":null,"cached":true,"pinned":false,"online":true}"#
        XCTAssertNil(try HushClient.decoder.decode(ClipSummary.self, from: Data(old.utf8)).name)
    }

    func testTitleAndState() {
        XCTAssertEqual(Display.title(clip("a\nb")), "a b")
        XCTAssertEqual(Display.title(clip(nil, mime: "image/png")), "Image, 2 KB")
        XCTAssertEqual(Display.title(clip(nil, mime: "application/pdf")), "File, 2 KB")
        XCTAssertEqual(Display.state(clip("x", cached: true, online: false)), .ready, "cached content works offline")
        XCTAssertEqual(Display.state(clip("x")), .onDemand)
        XCTAssertEqual(Display.state(clip("x", online: false)), .deviceOffline)
        XCTAssertTrue(Display.subtitle(clip("x", online: false, pinned: true), nowMs: 1_000_000).contains("device offline"))
        XCTAssertTrue(Display.subtitle(clip("x"), nowMs: 1_000_000).contains("on demand"))
    }

    func testFiltering() {
        let clips = [clip("https://example.com"), clip("meeting notes"), clip(nil, mime: "image/png")]
        XCTAssertEqual(Display.filter(clips, query: "MEET").count, 1)
        XCTAssertEqual(Display.filter(clips, query: "image").count, 1)
        XCTAssertEqual(Display.filter(clips, query: "laptop").count, 3)
        XCTAssertEqual(Display.filter(clips, query: "  ").count, 3)
        let e = [EntrySummary(id: "1", title: "GitHub", url: "https://github.com", username: "michal"), EntrySummary(id: "2", title: "Bank", url: "https://bank.test", username: "acct")]
        XCTAssertEqual(Display.filter(e, query: "acct").map(\.id), ["2"])
    }
}

final class ContextTests: XCTestCase {
    let entries = [
        EntrySummary(id: "1", title: "GitHub", url: "https://github.com/login", username: "michal"),
        EntrySummary(id: "2", title: "GitHub (work)", url: "https://github.com", username: "mjaskols"),
        EntrySummary(id: "3", title: "Bank", url: "https://bank.test", username: "acct"),
    ]

    func testTermsComeFromTitleAndAppAndSkipNoise() {
        let t = ContextFilter.terms(appName: "Safari", windowTitle: "Sign in to GitHub — Personal")
        XCTAssertTrue(t.contains("github"))
        XCTAssertFalse(t.contains("safari"), "browser names are noise")
        XCTAssertFalse(t.contains("sign"))
        XCTAssertEqual(ContextFilter.terms(appName: nil, windowTitle: nil), [])
    }

    func testNarrowPicksMatchingEntriesAndNamesTheChip() throws {
        let n = try XCTUnwrap(ContextFilter.narrow(entries, terms: ["github"]))
        XCTAssertEqual(n.chip, "github")
        XCTAssertEqual(n.entries.map(\.id), ["1", "2"])
    }

    func testNarrowReturnsNilWhenNothingMatches() {
        XCTAssertNil(ContextFilter.narrow(entries, terms: ["figma", "slack"]), "no chip, show everything")
    }

    func testHost() {
        XCTAssertEqual(ContextFilter.host("https://github.com:8443/x"), "github.com")
        XCTAssertEqual(ContextFilter.host("bank.test/path"), "bank.test")
    }
}

final class GeometryTests: XCTestCase {
    func testAXToCocoaOnThePrimaryDisplay() {
        // Primary is 1440x900. A caret 100 px from the left and 200 px from the top, 16 px tall.
        let r = Geometry.cocoaRect(fromAX: CGRect(x: 100, y: 200, width: 2, height: 16), primaryHeight: 900)
        XCTAssertEqual(r, CGRect(x: 100, y: 900 - 216, width: 2, height: 16))
    }

    func testAXToCocoaOnADisplayAbovePrimary() {
        // A second display above the primary has negative AX y; in Cocoa it has y above the primary's top.
        let r = Geometry.cocoaRect(fromAX: CGRect(x: 50, y: -300, width: 2, height: 16), primaryHeight: 900)
        XCTAssertEqual(r.minY, 900 + 300 - 16)
        XCTAssertGreaterThan(r.minY, 900)
    }

    let primary = CGRect(x: 0, y: 0, width: 1440, height: 875)
    let left = CGRect(x: -1920, y: 0, width: 1920, height: 1055)

    func testPlacesBelowTheCaret() {
        let o = Geometry.popupOrigin(anchor: CGRect(x: 300, y: 600, width: 2, height: 16), size: CGSize(width: 520, height: 372), screens: [primary])
        XCTAssertEqual(o.x, 300)
        XCTAssertEqual(o.y, 600 - 6 - 372)
    }

    func testFlipsAboveWhenThereIsNoRoomBelow() {
        let anchor = CGRect(x: 300, y: 100, width: 2, height: 16)
        let o = Geometry.popupOrigin(anchor: anchor, size: CGSize(width: 520, height: 372), screens: [primary])
        XCTAssertEqual(o.y, anchor.maxY + 6)
        XCTAssertLessThanOrEqual(o.y + 372, primary.maxY)
    }

    func testClampsHorizontallyAndStaysOnTheAnchorsScreen() {
        let o = Geometry.popupOrigin(anchor: CGRect(x: 1430, y: 600, width: 2, height: 16), size: CGSize(width: 520, height: 372), screens: [primary, left])
        XCTAssertEqual(o.x, 1440 - 520 - 8)
        let o2 = Geometry.popupOrigin(anchor: CGRect(x: -1000, y: 600, width: 2, height: 16), size: CGSize(width: 520, height: 372), screens: [primary, left])
        XCTAssertTrue(left.contains(CGPoint(x: o2.x, y: o2.y)), "an anchor on the left display keeps the popup there")
    }

    func testPopupTallerThanTheScreenKeepsItsTopAndSearchFieldVisible() {
        let o = Geometry.popupOrigin(anchor: CGRect(x: 10, y: 400, width: 2, height: 16), size: CGSize(width: 520, height: 900), screens: [primary])
        XCTAssertEqual(o.y + 900, primary.maxY, "top edge on screen; the bottom is what gets cut off")
    }

    func testUsableRejectsEmptyAndGarbage() {
        XCTAssertFalse(Geometry.usable(.zero))
        XCTAssertFalse(Geometry.usable(.null))
        XCTAssertFalse(Geometry.usable(CGRect(x: CGFloat.nan, y: 0, width: 1, height: 1)))
        XCTAssertTrue(Geometry.usable(CGRect(x: 10, y: 10, width: 0, height: 14)))
    }
}
