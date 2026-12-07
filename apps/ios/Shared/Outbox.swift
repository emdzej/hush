import Foundation

/// Items shared to Hush from other apps, waiting for the app to send them.
///
/// The Share extension cannot keep a clip available for other devices to fetch (iOS lets Hush be online only while
/// the app is open), so it drops the item here and the app sends it the next time it runs. Each item is a folder
/// holding `meta.json` and `data`, written under a temporary name and renamed into place so the app never reads a
/// half-written item.
struct Outbox {
    struct Meta: Codable, Equatable {
        var mime: String
        var name: String?
        var concealed: Bool
        var createdMs: UInt64
    }

    struct Item: Equatable {
        var dir: URL
        var meta: Meta
        var data: URL { dir.appendingPathComponent("data") }
    }

    let root: URL
    init(root: URL) { self.root = root }
    /// The App Group's outbox, next to the engine's data.
    static var shared: Outbox { Outbox(root: HushShared.dataDir.deletingLastPathComponent().appendingPathComponent("Outbox", isDirectory: true)) }

    /// Queue `data` (moved from `file` when given, so large files are never read into memory).
    @discardableResult
    func enqueue(data: Data? = nil, file: URL? = nil, meta: Meta) throws -> URL {
        let fm = FileManager.default
        try fm.createDirectory(at: root, withIntermediateDirectories: true)
        let id = String(format: "%013llu-", meta.createdMs) + UUID().uuidString
        let tmp = root.appendingPathComponent(".tmp-" + id, isDirectory: true)
        try fm.createDirectory(at: tmp, withIntermediateDirectories: true)
        let dataURL = tmp.appendingPathComponent("data")
        // Moved, not copied: no second plain copy is left behind in the extension's temporary folder (L15).
        if let file {
            do { try fm.moveItem(at: file, to: dataURL) } catch { try fm.copyItem(at: file, to: dataURL); try? fm.removeItem(at: file) }
        } else {
            try (data ?? Data()).write(to: dataURL, options: [.completeFileProtection])
        }
        try JSONEncoder().encode(meta).write(to: tmp.appendingPathComponent("meta.json"), options: [.completeFileProtection])
        // Readable only while the phone is unlocked; the app empties the outbox when it opens (L15).
        try? fm.setAttributes([.protectionKey: FileProtectionType.complete], ofItemAtPath: dataURL.path)
        let final = root.appendingPathComponent(id, isDirectory: true)
        try fm.moveItem(at: tmp, to: final)
        return final
    }

    /// Complete items, oldest first. Half-written (`.tmp-`) folders are skipped.
    func pending() -> [Item] {
        let fm = FileManager.default
        guard let dirs = try? fm.contentsOfDirectory(at: root, includingPropertiesForKeys: nil) else { return [] }
        return dirs.filter { !$0.lastPathComponent.hasPrefix(".") }
            .sorted { $0.lastPathComponent < $1.lastPathComponent }
            .compactMap { d in
                guard let m = try? Data(contentsOf: d.appendingPathComponent("meta.json")),
                      let meta = try? JSONDecoder().decode(Meta.self, from: m) else { return nil }
                return Item(dir: d, meta: meta)
            }
    }

    func remove(_ item: Item) { try? FileManager.default.removeItem(at: item.dir) }

    /// Send every pending item with `send`; an item is removed only once it was sent. Returns how many went out.
    func drain(_ send: (Item) throws -> Void) -> Int {
        var n = 0
        for item in pending() {
            do { try send(item); remove(item); n += 1 } catch { break } // keep order: stop at the first failure
        }
        return n
    }
}
