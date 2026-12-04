import Foundation
#if canImport(AuthenticationServices)
import AuthenticationServices
#endif

// Same mapping as apps/ios/Shared/CredentialExchange.swift; keep the two in step.

/// A login as Hush stores it, built from what another password manager exported.
public struct ImportedLogin: Equatable {
    public var title: String
    public var url: String
    public var username: String
    public var password: String
    public var notes: String
    /// One-time-code setup (`otpauth://`), empty for none.
    public var otp: String = ""
}

/// One-time-code secrets become the login's `otpauth://` setup (a second one, rare, is kept in the notes).
public enum OTPAuth {
    public static func uri(secret: Data, issuer: String?, account: String?, digits: Int, period: Int, algorithm: String) -> String {
        let label = [issuer, account].compactMap { $0?.isEmpty == false ? $0 : nil }.joined(separator: ":")
        var c = URLComponents()
        c.scheme = "otpauth"; c.host = "totp"; c.path = "/" + label
        var q = [URLQueryItem(name: "secret", value: base32(secret))]
        if let issuer, !issuer.isEmpty { q.append(URLQueryItem(name: "issuer", value: issuer)) }
        q += [URLQueryItem(name: "algorithm", value: algorithm.uppercased()),
              URLQueryItem(name: "digits", value: String(digits)), URLQueryItem(name: "period", value: String(period))]
        c.queryItems = q
        return c.string ?? ""
    }

    /// RFC 4648 base32, no padding (what authenticator URIs use).
    public static func base32(_ data: Data) -> String {
        let alphabet = Array("ABCDEFGHIJKLMNOPQRSTUVWXYZ234567")
        var out = "", buffer = 0, bits = 0
        for byte in data {
            buffer = (buffer << 8) | Int(byte); bits += 8
            while bits >= 5 { out.append(alphabet[(buffer >> (bits - 5)) & 31]); bits -= 5 }
        }
        if bits > 0 { out.append(alphabet[(buffer << (5 - bits)) & 31]) }
        return out
    }
}

#if canImport(AuthenticationServices)
@available(iOS 26.0, macOS 26.0, *)
public enum CredentialExchange {
    /// Every item with a username or password becomes one login. Passkeys, cards and other kinds are skipped
    /// (Hush stores logins only); `skipped` counts items that had nothing Hush can keep.
    public static func logins(from export: ASExportedCredentialData) -> (logins: [ImportedLogin], skipped: Int) {
        var out: [ImportedLogin] = []
        var skipped = 0
        for account in export.accounts {
            for item in account.items {
                var username = "", password = "", otp = "", notes: [String] = []
                for cred in item.credentials {
                    switch cred {
                    case .basicAuthentication(let b):
                        if username.isEmpty { username = b.userName?.value ?? "" }
                        if password.isEmpty { password = b.password?.value ?? "" }
                    case .totp(let t):
                        let uri = OTPAuth.uri(secret: t.secret, issuer: t.issuer, account: t.userName ?? username,
                                              digits: Int(t.digits), period: Int(t.period), algorithm: t.algorithm.rawValue)
                        if otp.isEmpty { otp = uri } else { notes.append(uri) }
                    case .note(let n):
                        if !n.content.value.isEmpty { notes.append(n.content.value) }
                    default:
                        break
                    }
                }
                guard !username.isEmpty || !password.isEmpty else { skipped += 1; continue }
                let url = item.scope?.urls.first?.absoluteString ?? ""
                let title = !item.title.isEmpty ? item.title : (item.scope?.urls.first?.host ?? username)
                out.append(ImportedLogin(title: title, url: url, username: username, password: password,
                                         notes: notes.joined(separator: "\n"), otp: otp))
            }
        }
        return (out, skipped)
    }
}
#endif
