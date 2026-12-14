import Foundation

public enum HushError: Error, LocalizedError, Equatable {
    case notRunning(String)
    case io(String)
    case engine(String)
    case decode(String)

    public var errorDescription: String? {
        switch self {
        case .notRunning(let p): return String(localized: "hushd is not running (no socket at \(p))")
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

    /// The App Group shared with the AutoFill and Share extensions (`HushAppGroup` in Info.plist,
    /// e.g. "A2WT9CD8P3.pl.emdzej.hush"); nil in builds without one (`swift run`, tests).
    public static var appGroup: String? {
        (Bundle.main.object(forInfoDictionaryKey: "HushAppGroup") as? String).flatMap { $0.isEmpty || $0.contains("$(") ? nil : $0 }
    }

    /// hushd's second control socket inside the App Group container, the only one the sandboxed extensions can reach.
    public static func groupSocketPath(appGroup: String? = appGroup) -> String? {
        guard let g = appGroup, let dir = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: g) else { return nil }
        return dir.appendingPathComponent("hushd.sock").path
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
        do {
            return try await send(cmd, params, as: T.self, timeout: timeout)
        } catch HushError.engine(let msg) where msg.hasPrefix("locked:") {
            // hushd is locked. It asks for Touch ID or the login password itself (an app saying it asked would prove
            // nothing), then the request goes once more.
            _ = try await send("unlock", ["reason": Self.unlockReason(cmd)], as: Empty.self, timeout: 130)
            return try await send(cmd, params, as: T.self, timeout: timeout)
        }
    }

    /// What the system prompt says hushd is trying to do.
    public static func unlockReason(_ cmd: String) -> String {
        switch cmd {
        case "vault_get": return "show a password"
        case "vault_code": return "show a one-time code"
        case "vault_wifi": return "show a Wi-Fi password"
        case "vault_export": return "export your passwords"
        case "vault_rm": return "delete a password"
        case "approve": return "approve a new device"
        case "device_remove": return "remove a device"
        default: return "unlock your passwords"
        }
    }

    func send<T: Decodable>(_ cmd: String, _ params: [String: Any], as: T.Type, timeout: TimeInterval) async throws -> T {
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

    /// Write a backup only the recovery phrase opens: to `path`, or into the backup folder. Returns where it went.
    public func backupNow(path: String? = nil) async throws -> String {
        var p: [String: Any] = [:]
        if let path { p["path"] = path }
        return try await call("backup_now", p, as: PathResult.self, timeout: 120).path
    }
    /// Choose the folder for automatic backups (a full path), or nil to turn them off.
    public func setBackupDir(_ path: String?) async throws {
        _ = try await call("backup_dir", ["path": path.map { $0 as Any } ?? NSNull()], as: Empty.self)
    }

    /// Lock hushd now.
    public func lock() async throws { _ = try await call("lock", as: Empty.self) }

    // MARK: typed helpers

    public func status() async throws -> HushStatus { try await call("status") }
    /// Ask hushd to exit (it removes its sockets).
    public func quit() async throws { _ = try await call("shutdown", as: Empty.self) }
    public func peers() async throws -> [HushPeer] { try await call("peers") }
    public func pending() async throws -> [PendingJoin] { try await call("pending") }
    /// On the joining device: whether the other device shows the same code. The join finishes only after true.
    public func joinConfirm(sameCode: Bool) async throws { _ = try await call("join_confirm", ["same_code": sameCode], as: Empty.self) }
    /// hushd asks for Touch ID or the password itself before approving, so allow for the person to answer.
    public func approve(code: String) async throws { _ = try await call("approve", ["code": code], as: Empty.self, timeout: 150) }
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
    /// The login's current one-time code.
    public func vaultCode(query: String) async throws -> OtpCode { try await call("vault_code", ["query": query]) }
    /// A Wi-Fi entry's network, password and join QR code.
    public func vaultWifi(query: String) async throws -> WifiShare { try await call("vault_wifi", ["query": query]) }
    /// Read a scanned `WIFI:` code; throws when the text is not one.
    public func wifiParse(_ text: String) async throws -> WifiScan { try await call("wifi_parse", ["text": text]) }
    public func pause(_ paused: Bool) async throws { _ = try await call("pause", ["paused": paused], as: PauseState.self) }

    public struct PauseState: Codable, Equatable { public var paused: Bool }

    /// Announce text clips with a preview of their first characters (off by default).
    /// For each URL, whether a login saved for it belongs to `service` (the engine applies the Public Suffix List).
    public func sameSite(urls: [String], service: String) async throws -> [Bool] {
        try await call("same_site", ["urls": urls, "service": service], as: [Bool].self)
    }

    public func setPreviews(_ on: Bool) async throws { _ = try await call("previews", ["on": on], as: PreviewState.self) }

    public struct PreviewState: Codable, Equatable { public var previews: Bool }

    /// Keep clips for `ms` (also how long this Mac's own clips last everywhere) and at most `count` (0: no limit).
    public func setClipKeep(ms: UInt64, count: UInt32) async throws {
        _ = try await call("clip_keep", ["keep_ms": ms, "keep_count": count], as: ClipKeepState.self)
    }

    public struct ClipKeepState: Codable, Equatable { public var clipKeepMs: UInt64; public var clipKeepCount: UInt32 }

    /// The choices the apps offer for how long, and how many, clips are kept.
    public static let keepForChoices: [UInt64] = [10 * 60_000, 3_600_000, 8 * 3_600_000, 24 * 3_600_000]
    public static let keepCountChoices: [UInt32] = [10, 25, 50, 100, 0]

    /// The choices, plus the current value when it was set elsewhere (the command line takes any value).
    public static func keepForChoices(with current: UInt64?) -> [UInt64] {
        guard let c = current, !keepForChoices.contains(c) else { return keepForChoices }
        return (keepForChoices + [c]).sorted()
    }

    public static func keepCountChoices(with current: UInt32?) -> [UInt32] {
        guard let c = current, !keepCountChoices.contains(c) else { return keepCountChoices }
        return (keepCountChoices.filter { $0 != 0 } + [c]).sorted() + [0]
    }

    // MARK: identity and devices

    /// Create a new identity. Returns the 24-word recovery phrase: show it once and let it go.
    public func initIdentity(name: String = "") async throws -> String { try await call("init", ["name": name], as: InitResult.self).phrase }
    public func renameIdentity(_ name: String) async throws { _ = try await call("set_identity_name", ["name": name], as: Empty.self) }
    /// Rebuild the identity from its recovery phrase on a fresh device.
    public func restore(phrase: String, name: String = "") async throws { _ = try await call("restore", ["phrase": phrase, "name": name], as: Empty.self) }
    public func discovered() async throws -> [DiscoveredDevice] { try await call("discovered") }
    /// Ask a device (address, or name/key prefix from `discovered`) to let this one join. Returns the code to compare.
    public func join(target: String) async throws -> String { try await call("join", ["target": target], as: JoinResult.self, timeout: 40).code }
    public func devices() async throws -> [DeviceInfo] { try await call("devices") }
    public func removeDevice(target: String) async throws { _ = try await call("device_remove", ["target": target], as: Empty.self, timeout: 150) }
    /// Remove a device with a removal the recovery phrase signs: settles two devices that removed each other (H1).
    public func removeDevice(target: String, phrase: String) async throws {
        _ = try await call("device_remove", ["target": target, "phrase": phrase], as: Empty.self, timeout: 150)
    }
    /// Bring back the passwords in a backup file, opened with the recovery phrase. Returns how many came back.
    public func restoreBackup(phrase: String, data: Data) async throws -> Int {
        try await call("restore_backup", ["phrase": phrase, "data": data.base64EncodedString()], as: RestoreResult.self, timeout: 120).restored
    }
    public func addPeer(address: String) async throws { _ = try await call("peer_add", ["addr": address], as: Empty.self) }

    // MARK: clips

    @discardableResult
    public func clipSend(_ data: Data, mime: String, name: String? = nil, concealed: Bool = false) async throws -> String {
        var p: [String: Any] = ["data": data.base64EncodedString(), "mime": mime, "concealed": concealed]
        if let name { p["name"] = name }
        return try await call("clip_send", p, as: IdResult.self, timeout: 60).id
    }

    // MARK: passwords

    @discardableResult
    public func vaultAdd(_ e: EntryInput) async throws -> String { try await call("vault_add", ["entry": e.params], as: IdResult.self).id }
    @discardableResult
    public func vaultUpdate(query: String, _ e: EntryInput) async throws -> String {
        try await call("vault_update", ["query": query, "entry": e.params], as: IdResult.self).id
    }
    public func vaultRemove(query: String) async throws { _ = try await call("vault_rm", ["query": query], as: Empty.self) }
    /// Import an Apple Passwords (or compatible) CSV export. Returns how many logins were added.
    public func importCSV(_ data: Data) async throws -> Int {
        try await call("vault_import_csv", ["data": data.base64EncodedString()], as: ImportResult.self, timeout: 120).imported
    }
    /// Passphrase-encrypted backup of every login.
    public func exportEncrypted(passphrase: String) async throws -> Data {
        let r = try await call("vault_export", ["passphrase": passphrase], as: ExportResult.self, timeout: 180)
        guard let d = Data(base64Encoded: r.data) else { throw HushError.decode("export was not base64") }
        return d
    }
    public func importEncrypted(_ data: Data, passphrase: String) async throws -> Int {
        try await call("vault_import_encrypted", ["data": data.base64EncodedString(), "passphrase": passphrase], as: ImportResult.self, timeout: 120).imported
    }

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
