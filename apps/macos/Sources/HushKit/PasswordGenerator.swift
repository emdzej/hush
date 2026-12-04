import Foundation

/// Random passwords for the "Generate" button. Uses the system's secure random source.
public enum PasswordGenerator {
    public static let lower = Array("abcdefghijkmnopqrstuvwxyz")      // no l: easy to misread
    public static let upper = Array("ABCDEFGHJKLMNPQRSTUVWXYZ")       // no I, O
    public static let digits = Array("23456789")                       // no 0, 1
    public static let symbols = Array("!@#$%^&*-_=+?")

    public static func generate(length: Int = 20, symbols useSymbols: Bool = true) -> String {
        let classes: [[Character]] = [lower, upper, digits] + (useSymbols ? [symbols] : [])
        let n = max(length, classes.count)
        var rng = SystemRandomNumberGenerator()
        var out: [Character] = classes.map { $0.randomElement(using: &rng)! }   // at least one of each class
        let all = classes.flatMap { $0 }
        while out.count < n { out.append(all.randomElement(using: &rng)!) }
        out.shuffle(using: &rng)
        return String(out)
    }
}
