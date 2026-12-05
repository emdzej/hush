import AuthenticationServices
import LocalAuthentication
import SwiftUI

/// Hush as a system password provider. Read-only: it opens the app's database (no networking) and returns
/// the chosen login. Every fill asks for Face ID / passcode first.
final class CredentialProviderViewController: ASCredentialProviderViewController {
    private var reader: HushReader?

    private func openReader() throws -> HushReader {
        if let r = reader { try r.refresh(); return r }
        let r = try HushReader.open(dataDir: HushShared.dataDir.path, keychainGroup: HushShared.keychainGroup, useFileKeystore: false)
        reader = r
        return r
    }

    // MARK: list of logins for the site being filled

    override func prepareCredentialList(for serviceIdentifiers: [ASCredentialServiceIdentifier]) {
        list(for: serviceIdentifiers, codes: false)
    }

    /// A one-time-code field (iOS 18+): the logins that have a code, for the site being filled.
    override func prepareOneTimeCodeCredentialList(for serviceIdentifiers: [ASCredentialServiceIdentifier]) {
        list(for: serviceIdentifiers, codes: true)
    }

    private func list(for serviceIdentifiers: [ASCredentialServiceIdentifier], codes: Bool) {
        let services = serviceIdentifiers.map(\.identifier)
        do {
            let all = try openReader().vaultList().filter { !$0.wifi && (!codes || $0.hasOtp) }
            let matching = all.filter { e in services.contains { Fmt.matches(entryURL: e.url, service: $0) } }
            show(CredentialList(entries: matching.isEmpty ? all : matching, filtered: !matching.isEmpty, site: services.first.map(Fmt.host) ?? "",
                                codes: codes,
                                pick: { [weak self] id in self?.authenticate { ok in if ok { codes ? self?.chooseCode(id) : self?.choose(id) } } },
                                cancel: { [weak self] in self?.cancel() }))
        } catch {
            show(Message(text: String(localized: "Open Hush once to set it up."), cancel: { [weak self] in self?.cancel() }))
        }
    }

    // MARK: QuickType suggestion tapped

    override func provideCredentialWithoutUserInteraction(for credentialIdentity: ASPasswordCredentialIdentity) {
        // Never fill silently: ask for the device passcode / Face ID first (see prepareInterfaceToProvideCredential).
        extensionContext.cancelRequest(withError: NSError(domain: ASExtensionErrorDomain, code: ASExtensionError.userInteractionRequired.rawValue))
    }

    override func prepareInterfaceToProvideCredential(for credentialIdentity: ASPasswordCredentialIdentity) {
        show(Message(text: String(localized: "Unlocking…"), cancel: { [weak self] in self?.cancel() }))
        authenticate { [weak self] ok in
            guard let self else { return }
            guard ok, let id = credentialIdentity.recordIdentifier else { return self.cancel() }
            self.choose(id)
        }
    }

    // MARK: QuickType one-time code tapped (iOS 18+); requests of every type arrive here on iOS 17+

    override func provideCredentialWithoutUserInteraction(for credentialRequest: any ASCredentialRequest) {
        extensionContext.cancelRequest(withError: NSError(domain: ASExtensionErrorDomain, code: ASExtensionError.userInteractionRequired.rawValue))
    }

    override func prepareInterfaceToProvideCredential(for credentialRequest: any ASCredentialRequest) {
        let id = credentialRequest.credentialIdentity.recordIdentifier
        let isCode: Bool
        if #available(iOS 18.0, *) { isCode = credentialRequest.type == .oneTimeCode } else { isCode = false }
        show(Message(text: String(localized: "Unlocking…"), cancel: { [weak self] in self?.cancel() }))
        authenticate { [weak self] ok in
            guard let self else { return }
            guard ok, let id else { return self.cancel() }
            isCode ? self.chooseCode(id) : self.choose(id)
        }
    }

    // MARK: helpers

    private func chooseCode(_ id: String) {
        guard #available(iOS 18.0, *), let c = try? openReader().vaultCode(id: id) else {
            return extensionContext.cancelRequest(withError: NSError(domain: ASExtensionErrorDomain, code: ASExtensionError.credentialIdentityNotFound.rawValue))
        }
        extensionContext.completeOneTimeCodeRequest(using: ASOneTimeCodeCredential(code: c.code))
    }

    private func choose(_ id: String) {
        do {
            let d = try openReader().vaultGet(id: id)
            extensionContext.completeRequest(withSelectedCredential: ASPasswordCredential(user: d.username, password: d.password))
        } catch {
            extensionContext.cancelRequest(withError: NSError(domain: ASExtensionErrorDomain, code: ASExtensionError.credentialIdentityNotFound.rawValue))
        }
    }

    private func cancel() {
        extensionContext.cancelRequest(withError: NSError(domain: ASExtensionErrorDomain, code: ASExtensionError.userCanceled.rawValue))
    }

    private func authenticate(_ done: @escaping (Bool) -> Void) {
        let ctx = LAContext()
        var err: NSError?
        guard ctx.canEvaluatePolicy(.deviceOwnerAuthentication, error: &err) else {
            // A device with no passcode at all (e.g. a fresh simulator) has nothing to ask for.
            done((err as? LAError)?.code == .passcodeNotSet)
            return
        }
        ctx.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: String(localized: "Fill a password from Hush")) { ok, _ in
            DispatchQueue.main.async { done(ok) }
        }
    }

    private func show<V: View>(_ view: V) {
        children.forEach { $0.willMove(toParent: nil); $0.view.removeFromSuperview(); $0.removeFromParent() }
        let host = UIHostingController(rootView: view)
        addChild(host)
        host.view.frame = self.view.bounds
        host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        self.view.addSubview(host.view)
        host.didMove(toParent: self)
    }
}

private struct Message: View {
    let text: String
    let cancel: () -> Void
    var body: some View {
        NavigationStack {
            VStack(spacing: 16) { Text(text).foregroundStyle(.secondary).multilineTextAlignment(.center) }
                .frame(maxWidth: .infinity, maxHeight: .infinity).padding()
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel", action: cancel) } }
        }
    }
}

private struct CredentialList: View {
    let entries: [EntrySummary]
    let filtered: Bool
    let site: String
    var codes = false
    let pick: (String) -> Void
    let cancel: () -> Void
    @State private var query = ""
    @State private var showAll = false
    @State private var unlocked = false

    var body: some View {
        NavigationStack {
            List {
                if filtered && !site.isEmpty { Section { Text(codes ? "One-time codes for \(site)" : "Logins for \(site)").font(.footnote).foregroundStyle(.secondary) } }
                ForEach(entries.filter { query.isEmpty || $0.title.localizedCaseInsensitiveContains(query) || $0.username.localizedCaseInsensitiveContains(query) }) { e in
                    Button { pick(e.id) } label: {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(e.title.isEmpty ? Fmt.host(e.url) : e.title).foregroundStyle(.primary)
                            Text(e.username).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                }
                if entries.isEmpty { Text(codes ? "No logins with a one-time code yet." : "No passwords yet.").foregroundStyle(.secondary) }
            }
            .searchable(text: $query)
            .navigationTitle("Hush")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel", action: cancel) } }
        }
    }
}
