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

    /// Host of a URL or bare domain, for matching AutoFill service identifiers.
    static func host(_ urlOrDomain: String) -> String {
        let s = urlOrDomain.trimmingCharacters(in: .whitespaces).lowercased()
        if let h = URL(string: s)?.host { return h.hasPrefix("www.") ? String(h.dropFirst(4)) : h }
        let bare = s.split(separator: "/").first.map(String.init) ?? s
        return bare.hasPrefix("www.") ? String(bare.dropFirst(4)) : bare
    }

    /// Whether a vault entry's URL belongs to the site AutoFill asked about (same host or a subdomain of it).
    static func matches(entryURL: String, service: String) -> Bool {
        let a = host(entryURL), b = host(service)
        guard !a.isEmpty, !b.isEmpty else { return false }
        return a == b || a.hasSuffix("." + b) || b.hasSuffix("." + a)
    }
}
