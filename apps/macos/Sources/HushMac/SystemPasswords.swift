import AppKit
import AuthenticationServices
import HushKit

/// Hush's side of the system password features: AutoFill suggestions and Apple Passwords' export.
@MainActor
enum SystemPasswords {
    private static var lastSync = ""

    /// Tell macOS which logins Hush can fill (user names and sites only, never passwords), so Safari and other apps
    /// can suggest them. Runs when the list changes; a no-op until Hush is turned on in AutoFill settings.
    static func syncIdentities(_ entries: [EntrySummary]) {
        let key = entries.map { $0.id + $0.url + $0.username + ($0.hasOtp ? "+otp" : "") }.joined(separator: "|")
        guard key != lastSync else { return }
        lastSync = key
        let store = ASCredentialIdentityStore.shared
        store.getState { state in
            guard state.isEnabled else { return }
            let ids = entries.compactMap { e -> ASPasswordCredentialIdentity? in
                let host = ContextFilter.host(e.url)
                guard !host.isEmpty, !e.username.isEmpty else { return nil }
                return ASPasswordCredentialIdentity(serviceIdentifier: ASCredentialServiceIdentifier(identifier: host, type: .domain),
                                                    user: e.username, recordIdentifier: e.id)
            }
            if #available(macOS 15.0, *) {
                // Logins with a one-time code are also offered above code fields.
                let codes: [any ASCredentialIdentity] = entries.compactMap { e in
                    let host = ContextFilter.host(e.url)
                    guard e.hasOtp, !host.isEmpty else { return nil }
                    return ASOneTimeCodeCredentialIdentity(serviceIdentifier: ASCredentialServiceIdentifier(identifier: host, type: .domain),
                                                           label: e.username.isEmpty ? (e.title.isEmpty ? host : e.title) : e.username,
                                                           recordIdentifier: e.id)
                }
                store.replaceCredentialIdentities(ids + codes) { _, _ in }
            } else {
                store.replaceCredentialIdentities(ids) { _, _ in }
            }
        }
    }

    /// Apple Passwords' "Export Data to Another App" opened Hush with a one-time token: fetch the logins and add them.
    static func importFromPasswords(_ activity: NSUserActivity, model: AppModel) async {
        guard let token = activity.userInfo?["ASCredentialImportToken"] as? UUID else { return }
        guard #available(macOS 26.0, *) else { model.show(String(localized: "Importing from Passwords needs macOS 26."), error: true); return }
        guard model.status?.initialized == true else {
            model.show(String(localized: "Create or join an identity first, then export from Passwords again."), error: true); return
        }
        do {
            let export = try await ASCredentialImportManager().importCredentials(token: token)
            let (logins, skipped) = CredentialExchange.logins(from: export)
            for l in logins {
                _ = try await model.client.vaultAdd(EntryInput(title: l.title, url: l.url, username: l.username, password: l.password, notes: l.notes, otp: l.otp))
            }
            var text = String(localized: "Imported \(logins.count) logins from \(export.exporterDisplayName)")
            if skipped > 0 { text += " " + String(localized: "Skipped \(skipped) items Hush does not store, such as passkeys or cards.") }
            model.section = .passwords
            model.show(text)
            await model.refresh()
        } catch {
            model.show(String(localized: "Import from Passwords failed: \(error.localizedDescription)"), error: true)
        }
    }
}
