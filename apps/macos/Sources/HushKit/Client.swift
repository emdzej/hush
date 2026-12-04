import Foundation

public enum HushError: Error, LocalizedError, Equatable {
    case notRunning(String)
    case io(String)
    case engine(String)
    case decode(String)

    public var errorDescription: String? {
        switch self {
        case .notRunning(let p): return "hushd is not running (no socket at \(p))"
        case .io(let m): return "connection problem: \(m)"
        case .engine(let m): return m
        case .decode(let m): return "unexpected reply: \(m)"
        }
    }
}

public enum HushPaths {
    /// `$HUSH_HOME`, else `~/Library/Application Support/Hush`.
    public static func dataDir(env: [String: String] = ProcessInfo.processInfo.environment) -> String {
        if let h = env["HUSH_HOME"], !h.isEmpty { return h }
        return NSString(string: "~/Library/Application Support/Hush").expandingTildeInPath
    }

    public static func socketPath(env: [String: String] = ProcessInfo.processInfo.environment) -> String {
        dataDir(env: env) + "/hushd.sock"
    }
}

struct Envelope<T: Decodable>: Decodable {
    var ok: Bool
    var data: T?
    var error: String?
}

/// Small async client for hushd: one JSON request line, one JSON reply line, on a fresh connection.
public struct HushClient {
    public let socketPath: String

    public init(socketPath: String = HushPaths.socketPath()) {
        self.socketPath = socketPath
    }

    static let decoder: JSONDecoder = {
        let d = JSONDecoder()
        d.keyDecodingStrategy = .convertFromSnakeCase
        return d
    }()

    /// Build the request line: `{"cmd": ..., params...}\n`.
    public static func encode(_ cmd: String, _ params: [String: Any] = [:]) throws -> Data {
        var obj = params
        obj["cmd"] = cmd
        var line = try JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys])
        line.append(0x0A)
        return line
    }

    public static func decodeReply<T: Decodable>(_ data: Data, as: T.Type = T.self) throws -> T {
        let env: Envelope<T>
        do { env = try decoder.decode(Envelope<T>.self, from: data) } catch { throw HushError.decode(String(describing: error)) }
        if !env.ok { throw HushError.engine(env.error ?? "unknown error") }
        guard let v = env.data else { throw HushError.decode("missing data") }
        return v
    }

    public func call<T: Decodable>(_ cmd: String, _ params: [String: Any] = [:], as: T.Type = T.self,
                                   timeout: TimeInterval = 20) async throws -> T {
        let line = try Self.encode(cmd, params)
        let path = socketPath
        let reply: Data = try await withCheckedThrowingContinuation { cont in
            DispatchQueue.global(qos: .userInitiated).async {
                do { cont.resume(returning: try Self.roundTrip(path: path, line: line, timeout: timeout)) }
                catch { cont.resume(throwing: error) }
            }
        }
        return try Self.decodeReply(reply, as: T.self)
    }

    // MARK: typed helpers

    public func status() async throws -> HushStatus { try await call("status") }
    public func peers() async throws -> [HushPeer] { try await call("peers") }
    public func pending() async throws -> [PendingJoin] { try await call("pending") }
    public func approve(code: String) async throws { _ = try await call("approve", ["code": code], as: Empty.self) }
    public func deny(code: String) async throws { _ = try await call("deny", ["code": code], as: Empty.self) }
    public func clipList(limit: Int = 50) async throws -> [ClipSummary] { try await call("clip_list", ["limit": limit]) }
    public func clipGet(id: String) async throws -> ClipContent {
        try await call("clip_get", ["id": id, "remote_only": false, "copy": false], timeout: 60)
    }
    /// Newest clip copied on another device.
    public func newestRemoteClip() async throws -> ClipContent {
        try await call("clip_get", ["index": 0, "remote_only": true, "copy": false], timeout: 60)
    }
    public func clipPin(id: String, pinned: Bool) async throws { _ = try await call("clip_pin", ["id": id, "pinned": pinned], as: Empty.self) }
    public func vaultList() async throws -> [EntrySummary] { try await call("vault_list") }
    public func vaultGet(query: String) async throws -> VaultEntry { try await call("vault_get", ["query": query]) }
    public func pause(_ paused: Bool) async throws { _ = try await call("pause", ["paused": paused], as: PauseState.self) }

    public struct PauseState: Codable, Equatable { public var paused: Bool }

    // MARK: blocking socket round trip

    static func roundTrip(path: String, line: Data, timeout: TimeInterval) throws -> Data {
        guard FileManager.default.fileExists(atPath: path) else { throw HushError.notRunning(path) }
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { throw HushError.io("socket: \(String(cString: strerror(errno)))") }
        defer { close(fd) }

        var tv = timeval(tv_sec: Int(timeout), tv_usec: 0)
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))
        setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))
        var one: Int32 = 1
        setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, socklen_t(MemoryLayout<Int32>.size))

        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        let bytes = Array(path.utf8CString)
        let cap = MemoryLayout.size(ofValue: addr.sun_path)
        guard bytes.count <= cap else { throw HushError.io("socket path too long (\(bytes.count) > \(cap))") }
        withUnsafeMutablePointer(to: &addr.sun_path) {
            $0.withMemoryRebound(to: CChar.self, capacity: cap) { p in
                for i in 0..<bytes.count { p[i] = bytes[i] }
            }
        }
        let rc = withUnsafePointer(to: &addr) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) }
        }
        guard rc == 0 else {
            if errno == ECONNREFUSED || errno == ENOENT { throw HushError.notRunning(path) }
            throw HushError.io("connect: \(String(cString: strerror(errno)))")
        }

        try line.withUnsafeBytes { raw in
            var off = 0
            while off < raw.count {
                let n = write(fd, raw.baseAddress!.advanced(by: off), raw.count - off)
                if n <= 0 { throw HushError.io("write: \(String(cString: strerror(errno)))") }
                off += n
            }
        }

        var out = Data()
        var buf = [UInt8](repeating: 0, count: 64 * 1024)
        while true {
            let n = read(fd, &buf, buf.count)
            if n < 0 { throw HushError.io(errno == EAGAIN ? "timed out waiting for hushd" : "read: \(String(cString: strerror(errno)))") }
            if n == 0 { break }
            out.append(buf, count: n)
            if out.last == 0x0A { break }
        }
        guard !out.isEmpty else { throw HushError.io("hushd closed the connection") }
        return out
    }
}
