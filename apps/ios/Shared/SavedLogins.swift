import Foundation

/// What to do when a site's password form is submitted (iOS 26.2+ save requests): add a new login, update the
/// password of the one Hush already has for that site and user name, or nothing when it is the same.
enum SaveDecision: Equatable {
    case new
    case update(id: String)
    case unchanged
}

enum SavedLogins {
    /// `logins`: (id, url, username) of the vault's logins; `password(id)` reads one when needed.
    static func decide(logins: [(id: String, url: String, username: String)], service: String, username: String,
                       password: String, passwordOf: (String) -> String?) -> SaveDecision {
        let same = logins.filter { Fmt.matches(entryURL: $0.url, service: service) && $0.username == username }
        guard let match = same.first else { return .new }
        return passwordOf(match.id) == password ? .unchanged : .update(id: match.id)
    }

    /// The URL to store for a service identifier: a domain becomes https://domain; a URL stays as it is.
    static func url(for service: String) -> String {
        service.contains("://") ? service : "https://" + service
    }

    /// A strong password in Apple's style (three groups of six, letters and digits) that fits `rules` when the site
    /// gives a maximum length shorter than that.
    static func generate(rules: String?) -> String {
        let lower = Array("abcdefghijkmnopqrstuvwxyz"), upper = Array("ABCDEFGHJKLMNPQRSTUVWXYZ"), digits = Array("23456789")
        let all = lower + upper + digits
        var maxLen = 20
        if let r = rules?.lowercased(), let range = r.range(of: "maxlength:") {
            let n = r[range.upperBound...].trimmingCharacters(in: .whitespaces).prefix { $0.isNumber }
            if let v = Int(n), v >= 8 { maxLen = min(maxLen, v) }
        }
        func pick(_ set: [Character]) -> Character { set[Int.random(in: 0..<set.count)] }
        if maxLen < 20 {
            var chars = (0..<maxLen).map { _ in pick(all) }
            // At least one of each kind, as most rules want.
            chars[0] = pick(upper); chars[1] = pick(digits); chars[2] = pick(lower)
            return String(chars.shuffled())
        }
        var groups = (0..<3).map { _ in String((0..<6).map { _ in pick(lower) }) }
        // One upper-case letter and one digit, somewhere.
        var g = Array(groups[Int.random(in: 0..<3)])
        let gi = groups.firstIndex(of: String(g))!
        g[Int.random(in: 0..<6)] = pick(upper)
        groups[gi] = String(g)
        var h = Array(groups[(gi + 1) % 3])
        h[Int.random(in: 0..<6)] = pick(digits)
        groups[(gi + 1) % 3] = String(h)
        return groups.joined(separator: "-")
    }
}
