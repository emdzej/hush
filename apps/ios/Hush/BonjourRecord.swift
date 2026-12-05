import Foundation
import Darwin

/// The `_hush._udp` TXT record, exactly as the engine's own mDNS writes it
/// (crates/hush-daemon/src/discovery.rs): `key` (a random id, 64 hex digits, renewed every 15 minutes), `net` (a
/// rotating network token, empty before joining), `name` (device name) and `idn` (identity name). The names are
/// empty unless a device that may join is nearby; such records still come through, so ours can be dialled.
/// Pure value code, no networking, so it is unit-tested.
struct HushTXT: Equatable {
    static let serviceType = "_hush._udp"

    var key: String
    var net: String
    var name: String
    var identityName: String

    /// Decode from text values (`NWTXTRecord.dictionary`). Needs a 64-hex-digit `key`; a missing `net`,
    /// `name` or `idn` reads as empty, as an empty value does.
    init?(_ txt: [String: String]) {
        let t = Dictionary(txt.map { ($0.key.lowercased(), $0.value) }, uniquingKeysWith: { a, _ in a })
        guard let key = t["key"]?.lowercased(), key.count == 64, key.allSatisfy(\.isHexDigit) else { return nil }
        self.init(key: key, net: t["net"] ?? "", name: t["name"] ?? "", identityName: t["idn"] ?? "")
    }

    /// Decode from raw values (`NetService.dictionary(fromTXTRecord:)`).
    init?(_ txt: [String: Data]) {
        self.init(txt.compactMapValues { String(data: $0, encoding: .utf8) })
    }

    init(key: String, net: String, name: String, identityName: String) {
        (self.key, self.net, self.name, self.identityName) = (key, net, name, identityName)
    }

    /// Values for `NetService.data(fromTXTRecord:)`.
    func encoded() -> [String: Data] {
        ["key": Data(key.utf8), "net": Data(net.utf8), "name": Data(name.utf8), "idn": Data(identityName.utf8)]
    }
}

enum SockAddr {
    /// "ip:port" for IPv4, "[ip%scope]:port" for IPv6 (scope as the numeric interface index, only when
    /// set), the form the engine parses. `port` overrides the one in the address. Nil for anything else.
    static func format(_ data: Data, port: UInt16? = nil) -> String? {
        data.withUnsafeBytes { (raw: UnsafeRawBufferPointer) -> String? in
            guard raw.count >= MemoryLayout<sockaddr>.size, let base = raw.baseAddress else { return nil }
            let family = Int32(base.load(as: sockaddr.self).sa_family)
            if family == AF_INET, raw.count >= MemoryLayout<sockaddr_in>.size {
                var sin = base.loadUnaligned(as: sockaddr_in.self)
                var buf = [CChar](repeating: 0, count: Int(INET_ADDRSTRLEN))
                guard inet_ntop(AF_INET, &sin.sin_addr, &buf, socklen_t(buf.count)) != nil else { return nil }
                return "\(String(cString: buf)):\(port ?? UInt16(bigEndian: sin.sin_port))"
            }
            if family == AF_INET6, raw.count >= MemoryLayout<sockaddr_in6>.size {
                var sin6 = base.loadUnaligned(as: sockaddr_in6.self)
                var buf = [CChar](repeating: 0, count: Int(INET6_ADDRSTRLEN))
                guard inet_ntop(AF_INET6, &sin6.sin6_addr, &buf, socklen_t(buf.count)) != nil else { return nil }
                let scope = sin6.sin6_scope_id != 0 ? "%\(sin6.sin6_scope_id)" : ""
                return "[\(String(cString: buf))\(scope)]:\(port ?? UInt16(bigEndian: sin6.sin6_port))"
            }
            return nil
        }
    }

    /// Formatted, de-duplicated addresses, IPv4 first (the engine tries them in order).
    static func formatAll(_ list: [Data], port: UInt16? = nil) -> [String] {
        var seen = Set<String>()
        let all = list.compactMap { format($0, port: port) }.filter { seen.insert($0).inserted }
        return all.filter { !$0.hasPrefix("[") } + all.filter { $0.hasPrefix("[") }
    }
}
