import Foundation

/// The backup folder chosen in Settings. The App Sandbox lets hushd write only inside Hush's container, so the
/// daily backups land in its `backups` folder there; the app keeps the chosen folder as a security-scoped bookmark
/// and copies each new backup into it, removing the ones hushd has rotated out (it keeps the last seven).
@MainActor
enum BackupFolder {
    private static let key = "backupFolderBookmark"
    /// Names of the backups this app copied into the folder: the only files it ever removes from there.
    private static let copiedKey = "backupFolderCopied"
    private static var cached: URL?
    private static var lastMirrored: UInt64?

    /// The chosen folder, if there is one and it can still be reached.
    static var url: URL? {
        if let c = cached { return c }
        guard let data = UserDefaults.standard.data(forKey: key) else { return nil }
        var stale = false
        guard let u = try? URL(resolvingBookmarkData: data, options: .withSecurityScope, relativeTo: nil,
                               bookmarkDataIsStale: &stale) else { return nil }
        // Access lasts while the app runs; it is never given back, so copies can be made at any time.
        _ = u.startAccessingSecurityScopedResource()
        if stale, let fresh = try? u.bookmarkData(options: .withSecurityScope, includingResourceValuesForKeys: nil, relativeTo: nil) {
            UserDefaults.standard.set(fresh, forKey: key)
        }
        cached = u
        return u
    }

    /// Remember `folder` (just chosen in an open panel), or forget the one there is.
    static func set(_ folder: URL?) throws {
        cached?.stopAccessingSecurityScopedResource()
        cached = nil
        lastMirrored = nil
        UserDefaults.standard.removeObject(forKey: copiedKey)
        guard let folder else { UserDefaults.standard.removeObject(forKey: key); return }
        let data = try folder.bookmarkData(options: .withSecurityScope, includingResourceValuesForKeys: nil, relativeTo: nil)
        UserDefaults.standard.set(data, forKey: key)
    }

    /// Bring the chosen folder up to date with hushd's backups in `source`. Cheap when nothing changed: it runs
    /// only when the time of the last backup moves on (or `force`).
    static func mirror(from source: String?, lastBackup: UInt64?, force: Bool = false) {
        guard let source, let dest = url else { return }
        guard force || lastBackup != lastMirrored else { return }
        let fm = FileManager.default
        func backups(_ dir: String) -> Set<String> {
            Set(((try? fm.contentsOfDirectory(atPath: dir)) ?? []).filter { $0.hasSuffix(".hushbackup") })
        }
        let have = backups(source)
        guard !have.isEmpty else { return }
        let there = backups(dest.path)
        var copied = Set(UserDefaults.standard.stringArray(forKey: copiedKey) ?? [])
        var ok = true
        for name in have.subtracting(there) {
            let to = dest.appendingPathComponent(name)
            do {
                try fm.copyItem(atPath: source + "/" + name, toPath: to.path)
                try fm.setAttributes([.posixPermissions: 0o600], ofItemAtPath: to.path)
                copied.insert(name)
            } catch { ok = false }
        }
        // Copies this app made that hushd has since rotated out; nothing else in the folder is touched.
        for name in copied.intersection(there).subtracting(have) {
            if (try? fm.removeItem(at: dest.appendingPathComponent(name))) != nil { copied.remove(name) }
        }
        UserDefaults.standard.set(Array(copied.intersection(backups(dest.path))), forKey: copiedKey)
        if ok { lastMirrored = lastBackup }
    }
}
