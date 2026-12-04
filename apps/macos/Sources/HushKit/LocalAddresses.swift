import Foundation

/// This machine's own addresses, so the user can type one into another device.
public enum LocalAddresses {
    public enum Kind: String, Equatable {
        case lan = "Local network", tailnet = "Tailscale", other = "Other"
        /// What the Devices page shows, in the user's language.
        public var label: String {
            switch self {
            case .lan: String(localized: "the local network")
            case .tailnet: "Tailscale"
            case .other: String(localized: "another network")
            }
        }
    }

    public struct Address: Equatable, Identifiable {
        public var ip: String
        public var kind: Kind
        public var id: String { ip }
        public init(ip: String, kind: Kind) { self.ip = ip; self.kind = kind }
        public func withPort(_ port: Int) -> String { ip.contains(":") ? "[\(ip)]:\(port)" : "\(ip):\(port)" }
    }

    /// Tailscale hands out 100.64.0.0/10 (CGNAT); private ranges are the local network.
    public static func classify(_ ip: String) -> Kind? {
        let p = ip.split(separator: ".").compactMap { Int($0) }
        guard p.count == 4 else { return nil } // IPv4 only: what people type
        switch (p[0], p[1]) {
        case (127, _), (169, 254): return nil
        case (100, 64...127): return .tailnet
        case (10, _), (192, 168), (172, 16...31): return .lan
        default: return .other
        }
    }

    /// Port from a listen address such as "0.0.0.0:4433" or "[::]:4433".
    public static func port(of listen: String) -> Int? {
        listen.split(separator: ":").last.flatMap { Int($0) }
    }

    /// Fixed addresses for renders and tests, so pictures never show the real network.
    nonisolated(unsafe) public static var override: [Address]?

    /// Up interfaces' IPv4 addresses, local network first.
    public static func current() -> [Address] {
        if let o = override { return o }
        var out: [Address] = []
        var head: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&head) == 0, let first = head else { return [] }
        defer { freeifaddrs(head) }
        for p in sequence(first: first, next: { $0.pointee.ifa_next }) {
            let ifa = p.pointee
            guard let sa = ifa.ifa_addr, sa.pointee.sa_family == UInt8(AF_INET),
                  (ifa.ifa_flags & UInt32(IFF_UP)) != 0 else { continue }
            var host = [CChar](repeating: 0, count: Int(NI_MAXHOST))
            guard getnameinfo(sa, socklen_t(sa.pointee.sa_len), &host, socklen_t(host.count), nil, 0, NI_NUMERICHOST) == 0 else { continue }
            let ip = String(cString: host)
            if let k = classify(ip), !out.contains(where: { $0.ip == ip }) { out.append(Address(ip: ip, kind: k)) }
        }
        let order: [Kind] = [.lan, .tailnet, .other]
        return out.sorted { order.firstIndex(of: $0.kind)! < order.firstIndex(of: $1.kind)! }
    }
}
