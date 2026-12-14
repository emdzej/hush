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
    /// While joining: approved on the other device; the code must be confirmed here to finish.
    public var joinGranted: Bool?
    /// While joining: the code was confirmed here.
    public var joinConfirmed: Bool?
    public var pendingJoins: Int
    /// Added later than the first daemon builds; absent from older ones.
    public var revoked: Bool?
    public var paused: Bool?
    /// Text clips are announced with a preview; absent from older daemons (which always sent one).
    public var previews: Bool?
    /// How long clips are kept (ms) and the most kept (0: no limit); absent from older daemons (24 h, no limit).
    public var clipKeepMs: UInt64?
    public var clipKeepCount: UInt32?
    public var keyEpoch: UInt32?
    /// hushd is locked: revealing, exporting, deleting, approving and removing need Touch ID or the password.
    public var locked: Bool?
    public var lockEnabled: Bool?
    /// Two devices removed each other; the recovery phrase settles it.
    public var removalConflict: Bool?
    public var lastBackupMs: UInt64?
    public var backupDir: String?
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
    /// A Wi-Fi network rather than a login.
    public var wifi: Bool
    /// The labels of the entry's extra fields, in order (their values come with the full entry).
    public var fields: [String]
    /// The entry has a password (an API key may have only fields).
    public var hasPassword: Bool

    public init(id: String, title: String, url: String, username: String, hasOtp: Bool = false, wifi: Bool = false, fields: [String] = [],
                hasPassword: Bool = true) {
        self.id = id; self.title = title; self.url = url; self.username = username; self.hasOtp = hasOtp; self.wifi = wifi
        self.fields = fields; self.hasPassword = hasPassword
    }

    enum CodingKeys: String, CodingKey { case id, title, url, username, hasOtp, wifi, fields, hasPassword }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.init(id: try c.decode(String.self, forKey: .id), title: try c.decode(String.self, forKey: .title),
                  url: try c.decode(String.self, forKey: .url), username: try c.decode(String.self, forKey: .username),
                  hasOtp: try c.decodeIfPresent(Bool.self, forKey: .hasOtp) ?? false,
                  wifi: try c.decodeIfPresent(Bool.self, forKey: .wifi) ?? false,
                  fields: try c.decodeIfPresent([String].self, forKey: .fields) ?? [],
                  hasPassword: try c.decodeIfPresent(Bool.self, forKey: .hasPassword) ?? true)
    }

    /// What the list shows under the title: the username, or for an entry without one the first field's label.
    public var subtitle: String { username.isEmpty ? (fields.first ?? "") : username }
}

/// One extra value of an entry under a label the user chose, such as an access key ID or a secret access key.
/// A secret one is masked and copied like a password. Holds a secret: never log it.
public struct EntryField: Codable, Equatable, Identifiable {
    public var label: String
    public var value: String
    public var secret: Bool
    /// Only for editing lists in the UI; not stored.
    public var id = UUID()

    public init(label: String = "", value: String = "", secret: Bool = false) {
        self.label = label; self.value = value; self.secret = secret
    }

    enum CodingKeys: String, CodingKey { case label, value, secret }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.init(label: try c.decode(String.self, forKey: .label), value: try c.decodeIfPresent(String.self, forKey: .value) ?? "",
                  secret: try c.decodeIfPresent(Bool.self, forKey: .secret) ?? false)
    }

    public static func == (a: EntryField, b: EntryField) -> Bool { a.label == b.label && a.value == b.value && a.secret == b.secret }

    var params: [String: Any] { ["label": label, "value": value, "secret": secret] }

    /// Ready-made sets of fields for the add form.
    public enum Preset: String, CaseIterable, Identifiable {
        case login, apiKey, other
        public var id: String { rawValue }
        public var fields: [EntryField] {
            switch self {
            case .login: []
            case .apiKey: [EntryField(label: String(localized: "Access key ID")), EntryField(label: String(localized: "Secret access key"), secret: true)]
            case .other: [EntryField(secret: true)]
            }
        }
    }
}

/// A Wi-Fi network's name and how it is secured. The password is the entry's.
public struct WifiNetwork: Codable, Equatable {
    public enum Security: String, Codable, CaseIterable, Identifiable {
        case wpa, wep, none
        public var id: String { rawValue }
        public var label: String {
            switch self {
            case .wpa: "WPA/WPA2/WPA3"
            case .wep: "WEP"
            case .none: String(localized: "Open (no password)")
            }
        }
    }
    public var ssid: String
    public var security: Security
    public var hidden: Bool

    public init(ssid: String = "", security: Security = .wpa, hidden: Bool = false) {
        self.ssid = ssid; self.security = security; self.hidden = hidden
    }
    enum CodingKeys: String, CodingKey { case ssid, security, hidden }
    public init(from d: Decoder) throws {
        let c = try d.container(keyedBy: CodingKeys.self)
        ssid = try c.decode(String.self, forKey: .ssid)
        security = Security(rawValue: try c.decodeIfPresent(String.self, forKey: .security) ?? "wpa") ?? .wpa
        hidden = try c.decodeIfPresent(Bool.self, forKey: .hidden) ?? false
    }
    var params: [String: Any] { ["ssid": ssid, "security": security.rawValue, "hidden": hidden] }
}

/// A network ready to share: the `WIFI:` text and its QR code (`qrSize`² modules, row by row, true = dark).
/// Holds a secret: never log it.
public struct WifiShare: Codable, Equatable {
    public var ssid: String
    public var security: String
    public var hidden: Bool
    public var password: String
    public var qr: String
    public var qrSize: Int
    /// "0"/"1" per module.
    public var qrModules: String
    public var modules: [Bool] { qrModules.map { $0 == "1" } }

    public init(ssid: String, security: String, hidden: Bool, password: String, qr: String, qrSize: Int, qrModules: String) {
        self.ssid = ssid; self.security = security; self.hidden = hidden; self.password = password
        self.qr = qr; self.qrSize = qrSize; self.qrModules = qrModules
    }
}

/// A network read from a `WIFI:` QR code.
public struct WifiScan: Codable, Equatable {
    public var ssid: String
    public var security: String
    public var hidden: Bool
    public var password: String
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
    /// Set for a Wi-Fi network.
    public var wifi: WifiNetwork?
    /// Extra labelled values, in order.
    public var fields: [EntryField]

    enum CodingKeys: String, CodingKey { case id, title, url, username, password, notes, otp, wifi, fields }
    public init(id: String, title: String, url: String, username: String, password: String, notes: String, otp: String = "", wifi: WifiNetwork? = nil,
                fields: [EntryField] = []) {
        self.id = id; self.title = title; self.url = url; self.username = username; self.password = password; self.notes = notes; self.otp = otp
        self.wifi = wifi; self.fields = fields
    }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.init(id: try c.decode(String.self, forKey: .id), title: try c.decode(String.self, forKey: .title),
                  url: try c.decode(String.self, forKey: .url), username: try c.decode(String.self, forKey: .username),
                  password: try c.decode(String.self, forKey: .password), notes: try c.decodeIfPresent(String.self, forKey: .notes) ?? "",
                  otp: try c.decodeIfPresent(String.self, forKey: .otp) ?? "",
                  wifi: try c.decodeIfPresent(WifiNetwork.self, forKey: .wifi),
                  fields: try c.decodeIfPresent([EntryField].self, forKey: .fields) ?? [])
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
public struct RestoreResult: Codable, Equatable { public var restored: Int }
public struct PathResult: Codable, Equatable { public var path: String }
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
    /// Set for a Wi-Fi network: `password` is then its password and `title` may stay empty (the name is used).
    public var wifi: WifiNetwork?
    /// Extra labelled values. Always sent, so saving replaces the entry's fields with exactly these.
    public var fields: [EntryField]

    public init(title: String = "", url: String = "", username: String = "", password: String = "", notes: String = "", otp: String = "",
                wifi: WifiNetwork? = nil, fields: [EntryField] = []) {
        self.title = title; self.url = url; self.username = username; self.password = password; self.notes = notes; self.otp = otp
        self.wifi = wifi; self.fields = fields
    }

    public init(_ e: VaultEntry) {
        self.init(title: e.title, url: e.url, username: e.username, password: e.password, notes: e.notes, otp: e.otp, wifi: e.wifi, fields: e.fields)
    }

    var params: [String: Any] {
        var p: [String: Any] = ["title": title, "url": url, "username": username, "password": password, "notes": notes, "otp": otp,
                                "fields": fields.map(\.params)]
        if let w = wifi { p["wifi"] = w.params }
        return p
    }

    /// The fields worth keeping: a row with neither a label nor a value is ignored (hushd drops it too).
    public var filledFields: [EntryField] {
        fields.filter { !$0.label.trimmingCharacters(in: .whitespaces).isEmpty || !$0.value.isEmpty }
    }

    /// A field that has a value but no label, or shares its label with another: hushd refuses both.
    public var fieldProblem: String? {
        let f = filledFields
        if f.contains(where: { $0.label.trimmingCharacters(in: .whitespaces).isEmpty }) { return String(localized: "Every field needs a label.") }
        let labels = f.map { $0.label.trimmingCharacters(in: .whitespaces).lowercased() }
        if Set(labels).count != labels.count { return String(localized: "Two fields have the same label.") }
        return nil
    }

    /// An entry needs something to be found by and a secret to be worth storing: a password or a field with a value.
    /// A network needs its name, and a password unless it is open (hushd checks the rest: length, WPA rules).
    public var isSavable: Bool {
        if let w = wifi {
            return !w.ssid.trimmingCharacters(in: .whitespaces).isEmpty && (w.security == .none || !password.isEmpty)
        }
        return !title.trimmingCharacters(in: .whitespaces).isEmpty && (!password.isEmpty || filledFields.contains { !$0.value.isEmpty })
            && fieldProblem == nil
    }
}
