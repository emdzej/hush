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

    func testALockedDaemonIsUnlockedAndAskedAgain() async throws {
        let unlocked = NSLock(); var isUnlocked = false
        let d = try FakeDaemon { line in
            unlocked.lock(); defer { unlocked.unlock() }
            if line.contains(#""cmd":"unlock""#) { isUnlocked = true; return #"{"ok":true,"data":{},"error":null}"# }
            if !isUnlocked { return #"{"ok":false,"data":null,"error":"locked: confirm it is you to continue"}"# }
            return #"{"ok":true,"data":{"id":"ab","title":"github","url":"","username":"me","password":"hunter2","notes":"","otp":""},"error":null}"#
        }
        let e = try await HushClient(socketPath: d.path).vaultGet(query: "github")
        XCTAssertEqual(e.password, "hunter2")
        XCTAssertEqual(d.received.count, 3)
        let unlock = try JSONSerialization.jsonObject(with: Data(d.received[1].utf8)) as! [String: Any]
        XCTAssertEqual(unlock["cmd"] as? String, "unlock")
        XCTAssertEqual(unlock["reason"] as? String, "show a password")
    }

    func testTurningBackupsOffSendsNull() async throws {
        let d = try FakeDaemon { _ in #"{"ok":true,"data":{},"error":null}"# }
        try await HushClient(socketPath: d.path).setBackupDir(nil)
        let obj = try JSONSerialization.jsonObject(with: Data(d.received[0].utf8)) as! [String: Any]
        XCTAssertEqual(obj["cmd"] as? String, "backup_dir")
        XCTAssertTrue(obj["path"] is NSNull)
    }

    func testOtherErrorsAreNotRetried() async throws {
        let d = try FakeDaemon { _ in #"{"ok":false,"data":null,"error":"no such entry"}"# }
        do { _ = try await HushClient(socketPath: d.path).vaultGet(query: "x"); XCTFail("should throw") }
        catch { XCTAssertEqual(error as? HushError, .engine("no such entry")) }
        XCTAssertEqual(d.received.count, 1)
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

    // MARK: onboarding and management

    func testRecoveryPhraseValidation() {
        let good = (1...24).map { _ in "anchor" }.joined(separator: " ")
        XCTAssertEqual(RecoveryPhrase.check(good), .valid)
        XCTAssertEqual(RecoveryPhrase.check(""), .empty)
        XCTAssertEqual(RecoveryPhrase.check("anchor velvet orbit"), .tooFew(3))
        XCTAssertEqual(RecoveryPhrase.check(good + " extra"), .tooMany(25))
        XCTAssertEqual(RecoveryPhrase.check(good.replacingOccurrences(of: "anchor", with: "anch0r", options: [], range: good.range(of: "anchor"))), .badWord("anch0r"))
        // A written-out list with numbering, commas and line breaks still counts.
        let numbered = (1...24).map { "\($0). Anchor," }.joined(separator: "\n")
        XCTAssertEqual(RecoveryPhrase.check(numbered), .valid)
        XCTAssertEqual(RecoveryPhrase.normalized(numbered), good)
        XCTAssertNil(RecoveryPhrase.normalized("anchor velvet"))
        XCTAssertEqual(RecoveryPhrase.message(.tooFew(3)), "3 of 24 words")
    }

    func testPassphraseCheck() {
        XCTAssertEqual(PassphraseCheck.validate("short", "short"), .tooShort)
        XCTAssertEqual(PassphraseCheck.validate("correct horse", "correct hors"), .mismatch)
        XCTAssertNil(PassphraseCheck.validate("correct horse", "correct horse"))
    }

    func testJoinCandidatesOnlyShowReachableDevicesWithANetwork() throws {
        let json = #"[{"name":"MacBook Pro","key":"bb","net":"6ed1a0cd","addrs":["10.0.0.5:4433"],"ours":false},{"name":"New phone","key":"aa","net":"","addrs":["10.0.0.9:4433"],"ours":false},{"name":"Ghost","key":"cc","net":"6ed1a0cd","addrs":[],"ours":false},{"name":"iPad","key":"dd","net":"6ed1a0cd","addrs":["10.0.0.7:4433"],"ours":false}]"#
        let all = try HushClient.decoder.decode([DiscoveredDevice].self, from: Data(json.utf8))
        XCTAssertEqual(Onboarding.joinCandidates(all).map(\.name), ["iPad", "MacBook Pro"], "no network or no address: not joinable; sorted by name")
    }

    func testAddressValidation() {
        XCTAssertTrue(Onboarding.isValidAddress("192.168.1.10:4433"))
        XCTAssertTrue(Onboarding.isValidAddress(" 100.64.0.7:4433 "))
        XCTAssertTrue(Onboarding.isValidAddress("laptop.local:4433"))
        XCTAssertFalse(Onboarding.isValidAddress("192.168.1.10"))
        XCTAssertFalse(Onboarding.isValidAddress("192.168.1.10:0"))
        XCTAssertFalse(Onboarding.isValidAddress("192.168.1.10:99999"))
        XCTAssertFalse(Onboarding.isValidAddress(":4433"))
        XCTAssertFalse(Onboarding.isValidAddress("a b:4433"))
    }

    func testJoinStateFollowsTheStatus() throws {
        func st(_ initialized: Bool, _ code: String?) throws -> HushStatus {
            let c = code.map { "\"\($0)\"" } ?? "null"
            let j = #"{"device_name":"x","device_key":"k","initialized":\#(initialized),"net_id":null,"listen":"","devices":1,"connected":0,"joining_code":\#(c),"pending_joins":0}"#
            return try HushClient.decoder.decode(HushStatus.self, from: Data(j.utf8))
        }
        XCTAssertEqual(Onboarding.joinState(try st(false, "847 045")), .waiting(code: "847 045"))
        XCTAssertEqual(Onboarding.joinState(try st(true, nil)), .joined)
        XCTAssertEqual(Onboarding.joinState(try st(false, nil)), .ended, "asked, no longer waiting, not a member: denied or failed")
    }

    func testPendingRequestsNotifyOnce() {
        var t = PendingTracker()
        let a = PendingJoin(code: "111 111", name: "iPhone", key: "k1")
        let b = PendingJoin(code: "222 222", name: "iPad", key: "k2")
        XCTAssertEqual(t.newRequests([a]).map(\.code), ["111 111"])
        XCTAssertEqual(t.newRequests([a]).count, 0, "already announced")
        XCTAssertEqual(t.newRequests([a, b]).map(\.code), ["222 222"])
        // Only waiting codes are remembered: one that left and came back is a new request.
        XCTAssertEqual(t.newRequests([]).count, 0)
        XCTAssertEqual(t.newRequests([a]).map(\.code), ["111 111"])
    }

    func testEntryInputBuildsTheRequestAndNeverPrintsThePassword() throws {
        let e = EntryInput(title: "Example", url: "https://example.com", username: "alex", password: "s3cret", notes: "")
        XCTAssertTrue(e.isSavable)
        XCTAssertFalse(EntryInput(title: "  ", password: "x").isSavable)
        XCTAssertFalse(EntryInput(title: "x", password: "").isSavable)
        let line = try HushClient.encode("vault_update", ["query": "ab12", "entry": e.params])
        let obj = try JSONSerialization.jsonObject(with: line) as! [String: Any]
        XCTAssertEqual(obj["cmd"] as? String, "vault_update")
        XCTAssertEqual((obj["entry"] as? [String: Any])?["password"] as? String, "s3cret")
        XCTAssertEqual(obj["query"] as? String, "ab12")
        XCTAssertEqual(((obj["entry"] as? [String: Any])?["fields"] as? [Any])?.count, 0, "fields are always sent, so saving replaces them")
    }

    func testFieldsMakeAnEntrySavableAndAreChecked() throws {
        var key = EntryInput(title: "AWS", fields: EntryField.Preset.apiKey.fields)
        XCTAssertFalse(key.isSavable, "nothing to store yet")
        key.fields[0].value = "AKIAEXAMPLE"; key.fields[1].value = "wJalrEXAMPLE"
        XCTAssertTrue(key.isSavable, "a key needs no password")
        key.fields.append(EntryField(label: "", value: "orphan"))
        XCTAssertNotNil(key.fieldProblem); XCTAssertFalse(key.isSavable)
        key.fields[2].label = "access key id"
        XCTAssertNotNil(key.fieldProblem, "labels are unique, ignoring case")
        key.fields.removeLast()
        key.fields.append(EntryField())   // an empty row is ignored
        XCTAssertNil(key.fieldProblem)
        let line = try HushClient.encode("vault_add", ["entry": key.params])
        let fields = ((try JSONSerialization.jsonObject(with: line) as! [String: Any])["entry"] as! [String: Any])["fields"] as! [[String: Any]]
        XCTAssertEqual(fields[1]["label"] as? String, "Secret access key")
        XCTAssertEqual(fields[1]["secret"] as? Bool, true)

        let got = try HushClient.decodeReply(Data(#"{"ok":true,"data":{"id":"a","title":"AWS","url":"","username":"","password":"","notes":"","otp":"","wifi":null,"fields":[{"label":"Access key ID","value":"AKIA","secret":false},{"label":"Secret access key","value":"w","secret":true}]},"error":null}"#.utf8), as: VaultEntry.self)
        XCTAssertEqual(got.fields.map(\.label), ["Access key ID", "Secret access key"])
        XCTAssertEqual(EntryInput(got).fields.last?.secret, true)
        let list = try HushClient.decodeReply(Data(#"{"ok":true,"data":[{"id":"a","title":"AWS","url":"","username":"","has_otp":false,"wifi":false,"fields":["Access key ID"],"has_password":false},{"id":"b","title":"Old","url":"","username":"me"}],"error":null}"#.utf8), as: [EntrySummary].self)
        XCTAssertFalse(list[0].hasPassword); XCTAssertEqual(list[0].subtitle, "Access key ID")
        XCTAssertTrue(list[1].hasPassword, "an older hushd's summary still decodes"); XCTAssertEqual(list[1].fields, [])
    }

    func testNewReplyShapes() throws {
        XCTAssertEqual(try HushClient.decodeReply(Data(#"{"ok":true,"data":{"phrase":"a b c"},"error":null}"#.utf8), as: InitResult.self).phrase, "a b c")
        XCTAssertEqual(try HushClient.decodeReply(Data(#"{"ok":true,"data":{"code":"847 045"},"error":null}"#.utf8), as: JoinResult.self).code, "847 045")
        XCTAssertEqual(try HushClient.decodeReply(Data(#"{"ok":true,"data":{"imported":6},"error":null}"#.utf8), as: ImportResult.self).imported, 6)
        let devs = try HushClient.decodeReply(Data(#"{"ok":true,"data":[{"name":"MacBook Pro","key":"19d0","issued_ms":5,"this":true}],"error":null}"#.utf8), as: [DeviceInfo].self)
        XCTAssertEqual(devs.first?.this, true)
        // An older daemon without the newer status fields still decodes.
        let st = try HushClient.decodeReply(Data(#"{"ok":true,"data":{"device_name":"x","device_key":"k","initialized":true,"net_id":"n","listen":"","devices":1,"connected":0,"joining_code":null,"pending_joins":0},"error":null}"#.utf8), as: HushStatus.self)
        XCTAssertNil(st.paused)
        let newer = try HushClient.decodeReply(Data(#"{"ok":true,"data":{"device_name":"x","device_key":"k","initialized":true,"net_id":"n","listen":"","devices":1,"connected":0,"joining_code":null,"pending_joins":0,"revoked":false,"paused":true,"key_epoch":2},"error":null}"#.utf8), as: HushStatus.self)
        XCTAssertEqual(newer.paused, true)
        XCTAssertEqual(newer.keyEpoch, 2)
    }

    func testGeneratedPasswords() {
        let a = PasswordGenerator.generate(length: 20), b = PasswordGenerator.generate(length: 20)
        XCTAssertEqual(a.count, 20)
        XCTAssertNotEqual(a, b)
        XCTAssertTrue(a.contains { PasswordGenerator.lower.contains($0) })
        XCTAssertTrue(a.contains { PasswordGenerator.upper.contains($0) })
        XCTAssertTrue(a.contains { PasswordGenerator.digits.contains($0) })
        XCTAssertTrue(a.contains { PasswordGenerator.symbols.contains($0) })
        let plain = PasswordGenerator.generate(length: 16, symbols: false)
        XCTAssertFalse(plain.contains { PasswordGenerator.symbols.contains($0) })
        XCTAssertEqual(PasswordGenerator.generate(length: 2).count, 4, "never shorter than one of each class")
    }

}

final class LocalAddressTests: XCTestCase {
    func testClassifiesTailnetLanAndSkipsLoopback() {
        XCTAssertEqual(LocalAddresses.classify("100.64.0.7"), .tailnet)
        XCTAssertEqual(LocalAddresses.classify("100.127.1.1"), .tailnet)
        XCTAssertEqual(LocalAddresses.classify("100.128.0.1"), .other)
        XCTAssertEqual(LocalAddresses.classify("192.168.101.196"), .lan)
        XCTAssertEqual(LocalAddresses.classify("172.20.0.1"), .lan)
        XCTAssertEqual(LocalAddresses.classify("10.0.0.2"), .lan)
        XCTAssertNil(LocalAddresses.classify("127.0.0.1"))
        XCTAssertNil(LocalAddresses.classify("169.254.3.4"))
        XCTAssertNil(LocalAddresses.classify("fe80::1"))
    }

    func testPortAndFormatting() {
        XCTAssertEqual(LocalAddresses.port(of: "0.0.0.0:4433"), 4433)
        XCTAssertEqual(LocalAddresses.port(of: "[::]:4433"), 4433)
        XCTAssertEqual(LocalAddresses.Address(ip: "192.168.1.2", kind: .lan).withPort(4433), "192.168.1.2:4433")
    }

    func testCurrentHasNoLoopback() {
        XCTAssertFalse(LocalAddresses.current().contains { $0.ip.hasPrefix("127.") })
    }
}

final class IdentityNameDecodeTests: XCTestCase {
    func testDiscoveredCarriesIdentityNameAndToleratesOldDaemons() throws {
        let dec = JSONDecoder(); dec.keyDecodingStrategy = .convertFromSnakeCase
        let new = try dec.decode(DiscoveredDevice.self, from: Data(#"{"name":"Mac","identity_name":"Michał","key":"ab","net":"n","addrs":[],"ours":false}"#.utf8))
        XCTAssertEqual(new.identityName, "Michał")
        let old = try dec.decode(DiscoveredDevice.self, from: Data(#"{"name":"Mac","key":"ab","net":"n","addrs":[],"ours":false}"#.utf8))
        XCTAssertEqual(old.identityName, "")
    }
}

final class MeshMarkTests: XCTestCase {
    func testMenuBarTemplateIsTemplateAndSized() throws {
        let img = MeshMark.templateImage(height: 16)
        XCTAssertTrue(img.isTemplate)
        XCTAssertEqual(img.size.height, 16, accuracy: 0.01)
        if let dir = ProcessInfo.processInfo.environment["HUSH_RENDER_DIR"] {
            let big = MeshMark.templateImage(height: 128)
            let rep = NSBitmapImageRep(data: big.tiffRepresentation!)!
            try rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: dir + "/menubar.png"))
        }
    }

    func testEveryEdgeJoinsTwoNodes() {
        for (a, b) in MeshMark.edges { XCTAssertTrue(MeshMark.nodes.indices.contains(a) && MeshMark.nodes.indices.contains(b) && a != b) }
        XCTAssertEqual(MeshMark.edges.count, MeshMark.nodes.count * (MeshMark.nodes.count - 1) / 2, "every device links to every other")
    }

    func testWifiEntriesDecodeAndEncode() throws {
        let dec = JSONDecoder(); dec.keyDecodingStrategy = .convertFromSnakeCase
        let list = try dec.decode([EntrySummary].self, from: Data(#"[{"id":"1","title":"Home","url":"","username":"","has_otp":false,"wifi":true},{"id":"2","title":"Old","url":"","username":""}]"#.utf8))
        XCTAssertEqual(list.map(\.wifi), [true, false], "older daemons send no wifi flag")
        let e = try dec.decode(VaultEntry.self, from: Data(#"{"id":"1","title":"Home","url":"","username":"","password":"hunter222","notes":"","otp":"","wifi":{"ssid":"Home","security":"wpa","hidden":true}}"#.utf8))
        XCTAssertEqual(e.wifi, WifiNetwork(ssid: "Home", security: .wpa, hidden: true))
        let share = try dec.decode(WifiShare.self, from: Data(#"{"id":"1","ssid":"Home","security":"wpa","hidden":false,"password":"p","qr":"WIFI:;","qr_size":2,"qr_modules":"1001"}"#.utf8))
        XCTAssertEqual(share.modules, [true, false, false, true])
        var input = EntryInput(e)
        XCTAssertTrue(input.isSavable)
        input.wifi?.security = .none; input.password = ""
        XCTAssertTrue(input.isSavable, "an open network needs no password")
        input.wifi?.ssid = " "
        XCTAssertFalse(input.isSavable)
    }
}
