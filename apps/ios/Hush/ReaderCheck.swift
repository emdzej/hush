#if DEBUG
import Foundation

/// Debug builds only. Does what the keyboard and AutoFill extensions do: open the shared database
/// read-only (no networking) and decrypt an entry, while the app's own engine has it open for writing.
enum ReaderCheck {
    static func report() -> String {
        do {
            let r = try HushReader.open(dataDir: HushShared.dataDir.path, keychainGroup: HushShared.keychainGroup, useFileKeystore: false)
            let logins = try r.vaultList()
            let clips = try r.clipList(limit: 20)
            let decrypts = try logins.first.map { try r.vaultGet(id: $0.id).password.isEmpty == false } ?? false
            return "keychain group: \(HushShared.keychainGroup ?? "none")\nreader: \(logins.count) logins, \(clips.count) clips\nfirst password decrypts: \(decrypts ? "yes" : "no")"
        } catch { return "reader failed: \(error)" }
    }
}
#endif
