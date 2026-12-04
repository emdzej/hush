import Foundation

// Shapes returned by hushd's local control socket (crates/hush-daemon/src/ipc.rs).
// Decoded with `.convertFromSnakeCase`.

public struct HushStatus: Codable, Equatable {
    public var deviceName: String
    public var deviceKey: String
    public var initialized: Bool
    public var netId: String?
    public var listen: String
    public var devices: Int
    public var connected: Int
    public var joiningCode: String?
    public var pendingJoins: Int
}

public struct ClipSummary: Codable, Equatable, Identifiable {
    public var id: String
    public var origin: String
    public var originName: String
    public var createdMs: UInt64
    public var mime: String
    public var size: UInt64
    /// File name, for file clips.
    public var name: String?
    /// Sent as a secret (no preview, short lifetime).
    public var secret: Bool?
    public var snippet: String?
    public var cached: Bool
    public var pinned: Bool
    public var online: Bool

    public init(id: String, origin: String, originName: String, createdMs: UInt64, mime: String, size: UInt64,
                snippet: String?, cached: Bool, pinned: Bool, online: Bool, name: String? = nil, secret: Bool? = nil) {
        self.id = id; self.origin = origin; self.originName = originName; self.createdMs = createdMs
        self.mime = mime; self.size = size; self.snippet = snippet; self.cached = cached
        self.pinned = pinned; self.online = online; self.name = name; self.secret = secret
    }
}

public struct EntrySummary: Codable, Equatable, Identifiable {
    public var id: String
    public var title: String
    public var url: String
    public var username: String

    public init(id: String, title: String, url: String, username: String) {
        self.id = id; self.title = title; self.url = url; self.username = username
    }
}

/// A full vault entry. Holds a secret: never log it.
public struct VaultEntry: Codable, Equatable {
    public var id: String
    public var title: String
    public var url: String
    public var username: String
    public var password: String
    public var notes: String
}

public struct ClipContent: Codable, Equatable {
    public var id: String
    public var mime: String
    /// Base64.
    public var data: String
    public var bytes: Data { Data(base64Encoded: data) ?? Data() }
}

public struct HushPeer: Codable, Equatable {
    public var name: String
    public var key: String
    public var connected: Bool
    public var addrs: [String]
}

public struct PendingJoin: Codable, Equatable, Identifiable {
    public var code: String
    public var name: String
    public var key: String
    public var id: String { code }
}

public struct Empty: Codable, Equatable {}
