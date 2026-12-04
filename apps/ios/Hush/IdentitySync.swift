import AuthenticationServices

/// Tells iOS which logins exist so QuickType can offer them. Only titles/hosts/usernames go to the
/// system store; passwords stay in the vault and are returned by the AutoFill extension on request.
enum IdentitySync {
    static func replace(with entries: [EntrySummary]) {
        let store = ASCredentialIdentityStore.shared
        store.getState { state in
            guard state.isEnabled else { return }
            let identities = entries.compactMap { e -> ASPasswordCredentialIdentity? in
                let host = Fmt.host(e.url)
                guard !host.isEmpty, !e.username.isEmpty else { return nil }
                return ASPasswordCredentialIdentity(
                    serviceIdentifier: ASCredentialServiceIdentifier(identifier: host, type: .domain),
                    user: e.username,
                    recordIdentifier: e.id)
            }
            store.replaceCredentialIdentities(identities) { _, _ in }
        }
    }
}
