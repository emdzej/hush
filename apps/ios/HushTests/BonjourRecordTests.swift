import XCTest
import Foundation
import Darwin

final class BonjourRecordTests: XCTestCase {
    let key = String(repeating: "ab", count: 32)

    func testTXTRoundTripsThroughNetServiceEncoding() {
        let txt = HushTXT(key: key, net: "0123abcd", name: "Zoë's iPhone", identityName: "Home")
        let data = NetService.data(fromTXTRecord: txt.encoded())
        XCTAssertEqual(HushTXT(NetService.dictionary(fromTXTRecord: data)), txt)
    }

    func testTXTMatchesTheEnginesKeys() {
        let enc = HushTXT(key: key, net: "", name: "Mac", identityName: "").encoded()
        XCTAssertEqual(Set(enc.keys), ["key", "net", "name", "idn"])
        XCTAssertEqual(enc["net"], Data(), "an empty net (not joined yet) is still sent")
    }

    func testTXTDecodesWhatTheMacAdvertises() {
        // mdns-sd on the Mac: key, net (empty before joining), name; no idn on older builds.
        let t = HushTXT(["key": key.uppercased(), "net": "", "name": "MacBook Pro"])
        XCTAssertEqual(t, HushTXT(key: key, net: "", name: "MacBook Pro", identityName: ""))
        XCTAssertEqual(HushTXT(["key": key, "name": "Mac"])?.net, "", "missing net reads as empty")
    }

    func testTXTRejectsRecordsThatAreNotHush() {
        XCTAssertNil(HushTXT(["name": "Mac"]), "no key")
        XCTAssertNil(HushTXT(["key": "abcd", "name": "Mac"]), "short key")
        XCTAssertNil(HushTXT(["key": String(repeating: "zz", count: 32), "name": "Mac"]), "not hex")
    }

    func testTXTKeepsRecordsThatHideTheirName() {
        // A device of an identity shows no names unless a device that may join is nearby.
        XCTAssertEqual(HushTXT(["key": key, "net": "0123abcd"]), HushTXT(key: key, net: "0123abcd", name: "", identityName: ""))
    }

    private func v4(_ ip: String, port: UInt16) -> Data {
        var sa = sockaddr_in()
        sa.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        sa.sin_family = sa_family_t(AF_INET)
        sa.sin_port = port.bigEndian
        XCTAssertEqual(inet_pton(AF_INET, ip, &sa.sin_addr), 1)
        return withUnsafeBytes(of: &sa) { Data($0) }
    }

    private func v6(_ ip: String, port: UInt16, scope: UInt32 = 0) -> Data {
        var sa = sockaddr_in6()
        sa.sin6_len = UInt8(MemoryLayout<sockaddr_in6>.size)
        sa.sin6_family = sa_family_t(AF_INET6)
        sa.sin6_port = port.bigEndian
        sa.sin6_scope_id = scope
        XCTAssertEqual(inet_pton(AF_INET6, ip, &sa.sin6_addr), 1)
        return withUnsafeBytes(of: &sa) { Data($0) }
    }

    func testAddressFormatting() {
        XCTAssertEqual(SockAddr.format(v4("192.168.1.10", port: 4433)), "192.168.1.10:4433")
        XCTAssertEqual(SockAddr.format(v4("192.168.1.10", port: 1), port: 4433), "192.168.1.10:4433", "service port wins")
        XCTAssertEqual(SockAddr.format(v6("fe80::1", port: 4433, scope: 7)), "[fe80::1%7]:4433", "scope kept as an index")
        XCTAssertEqual(SockAddr.format(v6("2001:db8::5", port: 4433)), "[2001:db8::5]:4433")
        XCTAssertNil(SockAddr.format(Data([1, 2, 3])), "too short")
    }

    func testFormatAllPutsIPv4FirstAndDropsDuplicates() {
        let list = [v6("fe80::1", port: 0, scope: 4), v4("10.0.0.2", port: 0), v4("10.0.0.2", port: 0)]
        XCTAssertEqual(SockAddr.formatAll(list, port: 5000), ["10.0.0.2:5000", "[fe80::1%4]:5000"])
    }
}
