import Foundation
import Security

/// Where the app and its extensions agree to keep their state.
enum HushShared {
    static let appGroup = "group.pl.emdzej.hush"

    /// App Group container (shared with the extensions), falling back to Application Support when the
    /// App Group entitlement is unavailable (unsigned builds); extensions then cannot see the data.
    static var dataDir: URL {
        let fm = FileManager.default
        let base = fm.containerURL(forSecurityApplicationGroupIdentifier: appGroup)
            ?? fm.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let dir = base.appendingPathComponent("Hush", isDirectory: true)
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    /// The shared Keychain access group, or nil if this build cannot use one. With the entitlement
    /// `$(AppIdentifierPrefix)pl.emdzej.hush.shared` listed first, the process's *default* group is that group,
    /// so we add a throwaway item and read back which group it landed in.
    static let keychainGroup: String? = defaultGroup.flatMap { $0.hasSuffix("pl.emdzej.hush.shared") ? $0 : nil }

    /// The group that holds only the database key, for the clips keyboard (L33): the app copies the key there
    /// (`publishClipKey`), and the keyboard, whose only group it is, never sees the identity or vault keys.
    static let clipsGroup: String? = defaultGroup.flatMap { g -> String? in
        if g.hasSuffix("pl.emdzej.hush.clips") { return g }
        if g.hasSuffix("pl.emdzej.hush.shared") { return String(g.dropLast("shared".count)) + "clips" }
        return nil
    }

    private static let defaultGroup: String? = {
        let base: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "app.hush.probe",
            kSecAttrAccount as String: "probe",
        ]
        SecItemDelete(base as CFDictionary)
        var add = base
        add[kSecValueData as String] = Data([0])
        add[kSecReturnAttributes as String] = true
        var result: CFTypeRef?
        let status = SecItemAdd(add as CFDictionary, &result)
        defer { SecItemDelete(base as CFDictionary) }
        guard status == errSecSuccess,
              let attrs = result as? [String: Any],
              let group = attrs[kSecAttrAccessGroup as String] as? String
        else { return nil }
        return group
    }()
}
