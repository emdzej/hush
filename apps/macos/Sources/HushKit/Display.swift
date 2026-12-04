import Foundation

public enum Display {
    public static func age(createdMs: UInt64, nowMs: UInt64) -> String {
        let s = nowMs > createdMs ? (nowMs - createdMs) / 1000 : 0
        switch s {
        case 0..<5: return String(localized: "just now")
        case 5..<60: return String(localized: "\(s)s ago")
        case 60..<3600: return String(localized: "\(s / 60) min ago")
        case 3600..<86_400: return String(localized: "\(s / 3600) h ago")
        default: return String(localized: "\(s / 86_400) d ago")
        }
    }

    public static func size(_ bytes: UInt64) -> String {
        switch bytes {
        case 0..<1024: return "\(bytes) B"
        case 1024..<(1024 * 1024): return String(format: "%.0f KB", Double(bytes) / 1024)
        case (1024 * 1024)..<(1024 * 1024 * 1024): return String(format: "%.1f MB", Double(bytes) / 1_048_576)
        default: return String(format: "%.1f GB", Double(bytes) / 1_073_741_824)
        }
    }

    public enum Kind: Equatable { case text, image, file }

    public static func kind(mime: String) -> Kind {
        if mime.hasPrefix("text/") { return .text }
        if mime.hasPrefix("image/") { return .image }
        return .file
    }

    /// First line of what the row shows: the preview if there is one, else the type and size.
    public static func title(_ c: ClipSummary) -> String {
        if let s = c.snippet, !s.isEmpty { return s.replacingOccurrences(of: "\n", with: " ") }
        if let n = c.name, !n.isEmpty { return "\(n), \(size(c.size))" }
        switch kind(mime: c.mime) {
        case .text: return String(localized: "Text, \(size(c.size))")
        case .image: return String(localized: "Image, \(size(c.size))")
        case .file: return String(localized: "File, \(size(c.size))")
        }
    }

    public enum ClipState: Equatable { case ready, onDemand, deviceOffline }

    /// Cached content pastes at once; otherwise it is fetched from the origin, which must be online.
    public static func state(_ c: ClipSummary) -> ClipState {
        if c.cached { return .ready }
        return c.online ? .onDemand : .deviceOffline
    }

    public static func subtitle(_ c: ClipSummary, nowMs: UInt64) -> String {
        var s = "\(c.originName.isEmpty ? String(localized: "unknown device") : c.originName) · \(age(createdMs: c.createdMs, nowMs: nowMs))"
        switch state(c) {
        case .ready: break
        case .onDemand: s += " · " + String(localized: "on demand")
        case .deviceOffline: s += " · " + String(localized: "device offline")
        }
        if c.pinned { s += " · " + String(localized: "pinned") }
        return s
    }

    /// Case-insensitive match on what the row displays plus device and type.
    public static func filter(_ clips: [ClipSummary], query: String) -> [ClipSummary] {
        let q = query.trimmingCharacters(in: .whitespaces).lowercased()
        guard !q.isEmpty else { return clips }
        return clips.filter { c in
            [c.snippet ?? "", c.name ?? "", c.originName, c.mime].contains { $0.lowercased().contains(q) }
        }
    }

    public static func filter(_ entries: [EntrySummary], query: String) -> [EntrySummary] {
        let q = query.trimmingCharacters(in: .whitespaces).lowercased()
        guard !q.isEmpty else { return entries }
        return entries.filter { e in [e.title, e.url, e.username].contains { $0.lowercased().contains(q) } }
    }

    public static func mask(_ n: Int = 10) -> String { String(repeating: "•", count: n) }
}

/// Narrows the credentials picker to the app or site in front, so it shows a handful of logins, not all.
public enum ContextFilter {
    static let noise: Set<String> = [
        "www", "com", "org", "net", "the", "and", "http", "https", "app", "safari", "chrome", "google", "firefox",
        "arc", "brave", "edge", "microsoft", "apple", "untitled", "window", "new", "tab", "page", "login", "sign",
    ]

    /// Lower-case words from the frontmost app name and window title that could name a service.
    public static func terms(appName: String?, windowTitle: String?) -> [String] {
        var out: [String] = []
        for source in [windowTitle, appName] {
            guard let s = source else { continue }
            let words = s.lowercased().split { !($0.isLetter || $0.isNumber) }.map(String.init)
            for w in words where w.count >= 3 && !noise.contains(w) && !out.contains(w) { out.append(w) }
        }
        return out
    }

    public static func host(_ url: String) -> String {
        let u = url.lowercased()
        let stripped = u.replacingOccurrences(of: "https://", with: "").replacingOccurrences(of: "http://", with: "")
        return String(stripped.prefix { $0 != "/" && $0 != ":" })
    }

    public static func matches(_ e: EntrySummary, terms: [String]) -> Bool {
        let hay = (e.title + " " + host(e.url)).lowercased()
        return terms.contains { hay.contains($0) }
    }

    /// The entries that match, with the term that did, or nil when nothing matches (show everything, no chip).
    public static func narrow(_ entries: [EntrySummary], terms: [String]) -> (entries: [EntrySummary], chip: String)? {
        for t in terms {
            let m = entries.filter { matches($0, terms: [t]) }
            if !m.isEmpty { return (m, t) }
        }
        return nil
    }
}
