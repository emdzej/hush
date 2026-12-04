import Foundation

// Shapes returned by hushd's local control socket (crates/hush-daemon/src/ipc.rs).
// Decoded with `.convertFromSnakeCase`.

public struct HushStatus: Codable, Equatable {
    public var deviceName: String
    public var deviceKey: String
    public var initialized: Bool
    public var netId: String?
    /// The identity's human name; absent from older daemons.
    public var identityName: String?
    public var listen: String
    public var devices: Int
    public var connected: Int
    public var joiningCode: String?
    public var pendingJoins: Int
    /// Added later than the first daemon builds; absent from older ones.
    public var revoked: Bool?
    public var paused: Bool?
    public var keyEpoch: UInt32?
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
    /// The login has a one-time code (TOTP).
    public var hasOtp: Bool

    public init(id: String, title: String, url: String, username: String, hasOtp: Bool = false) {
        self.id = id; self.title = title; self.url = url; self.username = username; self.hasOtp = hasOtp
    }

    enum CodingKeys: String, CodingKey { case id, title, url, username, hasOtp }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.init(id: try c.decode(String.self, forKey: .id), title: try c.decode(String.self, forKey: .title),
                  url: try c.decode(String.self, forKey: .url), username: try c.decode(String.self, forKey: .username),
                  hasOtp: try c.decodeIfPresent(Bool.self, forKey: .hasOtp) ?? false)
    }
}

/// A login's current one-time code. Computed by hushd from the clock; never stored.
public struct OtpCode: Codable, Equatable {
    public var code: String
    public var period: Int
    /// Seconds until the next code.
    public var remaining: Int

    public init(code: String, period: Int, remaining: Int) { self.code = code; self.period = period; self.remaining = remaining }

    /// "123 456": easier to read and type.
    public var grouped: String {
        let half = code.count / 2
        return code.count >= 6 ? String(code.prefix(half)) + " " + String(code.suffix(code.count - half)) : code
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
    /// `otpauth://totp/...`, empty for none.
    public var otp: String

    enum CodingKeys: String, CodingKey { case id, title, url, username, password, notes, otp }
    public init(id: String, title: String, url: String, username: String, password: String, notes: String, otp: String = "") {
        self.id = id; self.title = title; self.url = url; self.username = username; self.password = password; self.notes = notes; self.otp = otp
    }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.init(id: try c.decode(String.self, forKey: .id), title: try c.decode(String.self, forKey: .title),
                  url: try c.decode(String.self, forKey: .url), username: try c.decode(String.self, forKey: .username),
                  password: try c.decode(String.self, forKey: .password), notes: try c.decodeIfPresent(String.self, forKey: .notes) ?? "",
                  otp: try c.decodeIfPresent(String.self, forKey: .otp) ?? "")
    }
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

/// A Hush device seen on the local network (mDNS), whether or not it is ours.
public struct DiscoveredDevice: Codable, Equatable, Identifiable {
    public var name: String
    public var key: String
    /// Name of the identity it belongs to, as advertised; empty when none (or an older daemon).
    public var identityName: String = ""
    /// Hash of the identity it belongs to; empty when it has no identity yet.
    public var net: String
    public var addrs: [String]
    public var ours: Bool
    public var id: String { key }

    public init(name: String, key: String, net: String, addrs: [String], ours: Bool, identityName: String = "") {
        self.name = name; self.key = key; self.net = net; self.addrs = addrs; self.ours = ours; self.identityName = identityName
    }

    enum CodingKeys: String, CodingKey { case name, key, identityName, net, addrs, ours }
    public init(from d: Decoder) throws {
        let c = try d.container(keyedBy: CodingKeys.self)
        name = try c.decode(String.self, forKey: .name); key = try c.decode(String.self, forKey: .key)
        identityName = try c.decodeIfPresent(String.self, forKey: .identityName) ?? ""
        net = try c.decode(String.self, forKey: .net); addrs = try c.decode([String].self, forKey: .addrs)
        ours = try c.decode(Bool.self, forKey: .ours)
    }
}

/// One device in this identity (from `devices`).
public struct DeviceInfo: Codable, Equatable, Identifiable {
    public var name: String
    public var key: String
    public var issuedMs: UInt64
    public var this: Bool
    public var id: String { key }
}

public struct InitResult: Codable, Equatable { public var phrase: String }
public struct JoinResult: Codable, Equatable { public var code: String }
public struct ImportResult: Codable, Equatable { public var imported: Int }
public struct ExportResult: Codable, Equatable { public var data: String }
public struct IdResult: Codable, Equatable { public var id: String }

/// Fields of a login being added or edited. Holds a secret: never log it.
public struct EntryInput: Equatable {
    public var title: String
    public var url: String
    public var username: String
    public var password: String
    public var notes: String
    /// One-time-code setup as typed: an `otpauth://` link or the secret a site shows. Empty for none.
    public var otp: String

    public init(title: String = "", url: String = "", username: String = "", password: String = "", notes: String = "", otp: String = "") {
        self.title = title; self.url = url; self.username = username; self.password = password; self.notes = notes; self.otp = otp
    }

    public init(_ e: VaultEntry) {
        self.init(title: e.title, url: e.url, username: e.username, password: e.password, notes: e.notes, otp: e.otp)
    }

    var params: [String: Any] {
        ["title": title, "url": url, "username": username, "password": password, "notes": notes, "otp": otp]
    }

    /// An entry needs something to be found by and a password to be worth storing.
    public var isSavable: Bool {
        !title.trimmingCharacters(in: .whitespaces).isEmpty && !password.isEmpty
    }
}
