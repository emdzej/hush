#if DEBUG
import AuthenticationServices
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
            // Does iOS treat Hush as an enabled AutoFill provider? (QuickType suggestions need this to be true.)
            let sem = DispatchSemaphore(value: 0)
            var provider = "unknown"
            ASCredentialIdentityStore.shared.getState { st in
                provider = "isEnabled=\(st.isEnabled) supportsIncrementalUpdates=\(st.supportsIncrementalUpdates)"
                sem.signal()
            }
            _ = sem.wait(timeout: .now() + 3)
            return "autofill provider state: \(provider)\nkeychain group: \(HushShared.keychainGroup ?? "none")\nreader: \(logins.count) logins, \(clips.count) clips\nfirst password decrypts: \(decrypts ? "yes" : "no")"
        } catch { return "reader failed: \(error)" }
    }
}
#endif
