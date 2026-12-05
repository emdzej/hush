import Foundation

/// The 24-word recovery phrase: what we accept when restoring, checked before anything is sent.
public enum RecoveryPhrase {
    public static let wordCount = 24

    public enum Check: Equatable {
        case valid
        case empty
        case tooFew(Int)
        case tooMany(Int)
        case badWord(String)
    }

    /// Lower-case words, tolerating numbering ("1. anchor"), commas and line breaks from a written-out or pasted list.
    public static func words(_ text: String) -> [String] {
        text.lowercased()
            .split { !($0.isLetter || $0.isNumber) }
            .map(String.init)
            .filter { !$0.allSatisfy(\.isNumber) }
    }

    public static func check(_ text: String) -> Check {
        let w = words(text)
        if w.isEmpty { return .empty }
        if let bad = w.first(where: { !$0.allSatisfy { $0.isASCII && $0.isLetter } }) { return .badWord(bad) }
        if w.count < wordCount { return .tooFew(w.count) }
        if w.count > wordCount { return .tooMany(w.count) }
        return .valid
    }

    /// The phrase as the engine expects it: single spaces. `nil` unless it is complete.
    public static func normalized(_ text: String) -> String? {
        check(text) == .valid ? words(text).joined(separator: " ") : nil
    }

    /// Plain-text export: a warning and the numbered words, one per line.
    public static func exportText(_ phrase: String) -> String {
        let numbered = words(phrase).enumerated().map { String(format: "%2d. %@", $0.offset + 1, $0.element) }.joined(separator: "\n")
        return String(localized: "Hush recovery phrase") + "\n"
            + String(localized: "Anyone with these words can rebuild your identity. Keep this file offline.") + "\n\n"
            + numbered + "\n"
    }

    public static func message(_ c: Check) -> String? {
        switch c {
        case .valid, .empty: return nil
        case .tooFew(let n): return "\(n) of \(wordCount) words"
        case .tooMany(let n): return "\(n) words: a recovery phrase has exactly \(wordCount)"
        case .badWord(let w): return "“\(w)” is not a recovery word"
        }
    }
}

/// Passphrase for an encrypted backup, entered twice.
public enum PassphraseCheck {
    public static let minimumLength = 8

    public enum Problem: Equatable { case tooShort, mismatch }

    public static func validate(_ a: String, _ b: String) -> Problem? {
        if a.count < minimumLength { return .tooShort }
        if a != b { return .mismatch }
        return nil
    }

    public static func message(_ p: Problem) -> String {
        switch p {
        case .tooShort: return String(localized: "Use at least \(minimumLength) characters")
        case .mismatch: return String(localized: "The two entries differ")
        }
    }
}

public enum Onboarding {
    /// Devices a new device could join: they belong to a network and can be reached.
    public static func joinCandidates(_ found: [DiscoveredDevice]) -> [DiscoveredDevice] {
        found.filter { !$0.net.isEmpty && !$0.addrs.isEmpty }
            .sorted { ($0.name.lowercased(), $0.key) < ($1.name.lowercased(), $1.key) }
    }

    /// `host:port` with an IP address or host name, as `hush join` takes it.
    public static func isValidAddress(_ s: String) -> Bool {
        let t = s.trimmingCharacters(in: .whitespaces)
        guard let i = t.lastIndex(of: ":"), i != t.startIndex else { return false }
        let host = t[t.startIndex..<i], port = t[t.index(after: i)...]
        guard let p = Int(port), (1...65535).contains(p) else { return false }
        return !host.isEmpty && !host.contains(" ")
    }

    /// Where a joining device stands, from the daemon's status.
    public enum JoinState: Equatable {
        case waiting(code: String)
        case joined
        case ended   // asked, but no longer waiting and not a member: denied, timed out or failed
    }

    public static func joinState(_ s: HushStatus) -> JoinState {
        if s.initialized { return .joined }
        if let c = s.joiningCode { return .waiting(code: c) }
        return .ended
    }
}

/// Remembers which join requests were already announced so each one notifies once.
public struct PendingTracker {
    private var seen = Set<String>()
    public init() {}

    public mutating func newRequests(_ pending: [PendingJoin]) -> [PendingJoin] {
        let fresh = pending.filter { !seen.contains($0.code) }
        // Only the codes still waiting are remembered, so the set does not grow with every request ever seen (M14).
        seen = Set(pending.map(\.code))
        return fresh
    }
}
