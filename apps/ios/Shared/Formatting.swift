import Foundation

/// Pure helpers shared by the app and extensions (and unit-tested without any engine).
enum Fmt {
    static func bytes(_ n: UInt64) -> String {
        switch n {
        case 0..<1024: return "\(n) B"
        case 1024..<1_048_576: return String(format: "%.1f KB", Double(n) / 1024)
        default: return String(format: "%.1f MB", Double(n) / 1_048_576)
        }
    }

    /// "now", "5 m", "3 h", "2 d" from a millisecond timestamp.
    static func age(ms: UInt64, now: Date = Date()) -> String {
        let secs = Int(now.timeIntervalSince1970) - Int(ms / 1000)
        switch secs {
        case ..<10: return String(localized: "now")
        case ..<60: return "\(secs) s"
        case ..<3600: return "\(secs / 60) m"
        case ..<86400: return "\(secs / 3600) h"
        default: return "\(secs / 86400) d"
        }
    }

    /// Numbered groups for showing a recovery phrase: [(1, "hour"), (2, "fatal"), ...].
    static func numberedWords(_ phrase: String) -> [(Int, String)] {
        phrase.split(whereSeparator: { $0.isWhitespace }).enumerated().map { ($0.offset + 1, String($0.element)) }
    }

    /// The text of a saved recovery-phrase file: a title, a warning, then the numbered words.
    static func recoveryFile(_ phrase: String) -> String {
        String(localized: "Hush recovery phrase") + "\n" + String(localized: "Anyone with these words can rebuild your identity. Keep this file offline.") + "\n\n"
            + numberedWords(phrase).map { "\($0.0). \($0.1)\n" }.joined()
    }

    /// A file name from a clip's name as its sender gave it: the last path component only, without separators or
    /// a leading dot, so it cannot point outside the folder it is written to (L29).
    static func safeFileName(_ name: String?, fallback: String) -> String {
        let last = (name ?? "").split(whereSeparator: { $0 == "/" || $0 == "\\" || $0 == ":" }).last.map(String.init) ?? ""
        let clean = String(last.drop(while: { $0 == "." }).filter { !$0.isNewline && $0 != "\0" }.prefix(120))
        return clean.isEmpty ? fallback : clean
    }

    /// Removes files in `dir` older than `maxAge` seconds (fetched clips kept only long enough to share).
    static func pruneOldFiles(in dir: URL, maxAge: TimeInterval = 600, now: Date = Date()) {
        let fm = FileManager.default
        for u in (try? fm.contentsOfDirectory(at: dir, includingPropertiesForKeys: [.contentModificationDateKey])) ?? [] {
            let m = (try? u.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate ?? .distantPast
            if now.timeIntervalSince(m) > maxAge { try? fm.removeItem(at: u) }
        }
    }

    /// Normalise a typed or pasted join code: digits only, so "109 991" and "109991" compare equal.
    static func digits(_ s: String) -> String { s.filter(\.isNumber) }

    /// The text to show for a clip row: file name, or the snippet, or a type and size.
    static func clipTitle(name: String?, snippet: String?, mime: String, size: UInt64) -> String {
        if let name, !name.isEmpty { return name }
        if let snippet, !snippet.isEmpty { return snippet.replacingOccurrences(of: "\n", with: " ") }
        if mime.hasPrefix("text/") { return String(localized: "Text, \(bytes(size))") }
        if mime.hasPrefix("image/") { return String(localized: "Image, \(bytes(size))") }
        return String(localized: "File, \(bytes(size))")
    }

    /// Host of a URL or bare domain as a browser reads it (no `www.`, user info or port). The engine's parser.
    static func host(_ urlOrDomain: String) -> String {
        siteHost(url: urlOrDomain)
    }

    /// Whether a vault entry's URL belongs to the site AutoFill asked about: the same registrable domain by the
    /// Public Suffix List, decided by the engine (so `alice.github.io` never fills on `mallory.github.io`).
    static func matches(entryURL: String, service: String) -> Bool {
        siteMatches(entryUrl: entryURL, service: service)
    }
}
