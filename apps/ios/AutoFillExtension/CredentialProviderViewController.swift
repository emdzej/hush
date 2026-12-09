import AuthenticationServices
import LocalAuthentication
import SwiftUI

/// Hush as a system password provider. Filling reads the app's database (no networking) and returns the chosen
/// login; every fill asks for Face ID / passcode first. Saving (iOS 26.2+) writes through the engine, offline.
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
            show(CredentialList(matching: matching, all: all, site: services.first.map(Fmt.host) ?? "",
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

    // MARK: saving what was typed into a password field (iOS 26.2+)

    /// New logins are saved at once; a changed password for a login Hush has is confirmed first unless the user
    /// asked to save. Writing needs the engine, which the extension starts offline for the moment it takes; the app
    /// sends the change to your other devices the next time it runs.
    @available(iOS 26.2, *)
    override func performWithoutUserInteractionIfPossible(savePasswordRequest r: ASSavePasswordRequest) {
        switch r.event {
        case .generatedPasswordFilled:
            // A suggestion filled into a form not sent yet: the submit (or the form going away) comes next.
            extensionContext.completeSavePasswordRequest(completionHandler: nil)
        default:
            switch decision(for: r) {
            case .unchanged: extensionContext.completeSavePasswordRequest(completionHandler: nil)
            case .new: finishSave(r, replacing: nil)
            case .update(let id) where r.event == .userInitiated: finishSave(r, replacing: id)
            case .update: extensionContext.cancelRequest(withError: NSError(domain: ASExtensionErrorDomain, code: ASExtensionError.userInteractionRequired.rawValue))
            }
        }
    }

    @available(iOS 26.2, *)
    override func prepareInterface(for r: ASSavePasswordRequest) {
        let d = decision(for: r)
        let site = Fmt.host(r.serviceIdentifier.identifier)
        show(SavePrompt(update: d != .new, site: site, user: r.credential.user,
                        save: { [weak self] in
                            guard let self else { return }
                            if case .update(let id) = d { self.finishSave(r, replacing: id) } else { self.finishSave(r, replacing: nil) }
                        },
                        cancel: { [weak self] in self?.cancel() }))
    }

    @available(iOS 26.2, *)
    private func decision(for r: ASSavePasswordRequest) -> SaveDecision {
        guard let reader = try? openReader(), let list = try? reader.vaultList() else { return .new }
        let logins = list.filter { !$0.wifi }.map { (id: $0.id, url: $0.url, username: $0.username) }
        return SavedLogins.decide(logins: logins, service: r.serviceIdentifier.identifier, username: r.credential.user,
                                  password: r.credential.password, passwordOf: { try? reader.vaultGet(id: $0).password })
    }

    @available(iOS 26.2, *)
    private func finishSave(_ r: ASSavePasswordRequest, replacing id: String?) {
        let service = r.serviceIdentifier.identifier
        let user = r.credential.user, password = r.credential.password
        let title = r.title ?? Fmt.host(service)
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            do {
                let h = try Hush.start(dataDir: HushShared.dataDir.path, deviceName: UIDevice.current.name, keychainGroup: HushShared.keychainGroup,
                                       useFileKeystore: false, listenPort: 0, discovery: false)
                defer { h.shutdown() }
                var notes = "", otp = "", fields: [FieldInfo] = []
                if let id, let old = try? h.vaultGet(id: id) { notes = old.notes; otp = old.otp; fields = old.fields }
                let newId = try h.vaultPut(id: id, title: id == nil ? title : ((try? h.vaultGet(id: id!).title) ?? title),
                                           url: SavedLogins.url(for: service), username: user, password: password, notes: notes, otp: otp, fields: fields)
                // Offer it in QuickType right away.
                let identity = ASPasswordCredentialIdentity(serviceIdentifier: ASCredentialServiceIdentifier(identifier: Fmt.host(service), type: .domain),
                                                            user: user, recordIdentifier: newId)
                ASCredentialIdentityStore.shared.saveCredentialIdentities([identity]) { _, _ in }
                DispatchQueue.main.async { self?.extensionContext.completeSavePasswordRequest(completionHandler: nil) }
            } catch {
                DispatchQueue.main.async {
                    self?.extensionContext.cancelRequest(withError: NSError(domain: ASExtensionErrorDomain, code: ASExtensionError.failed.rawValue))
                }
            }
        }
    }

    /// Hush's suggestion for a new password field, next to the system's.
    @available(iOS 26.2, *)
    override func performWithoutUserInteraction(generatePasswordsRequest r: ASGeneratePasswordsRequest) {
        let rules = r.passwordFieldPasswordRules ?? r.passwordRulesFromQuirks
        let p = SavedLogins.generate(rules: rules)
        extensionContext.completeGeneratePasswordRequest(results: [ASGeneratedPassword(kind: .strong, value: p)], completionHandler: nil)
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

private struct SavePrompt: View {
    let update: Bool
    let site: String
    let user: String
    let save: () -> Void
    let cancel: () -> Void
    var body: some View {
        NavigationStack {
            VStack(spacing: 14) {
                Image(systemName: "key.fill").font(.largeTitle).foregroundStyle(.tint)
                Text(update ? String(localized: "Update the password in Hush?") : String(localized: "Save this password in Hush?")).font(.headline)
                Text(user.isEmpty ? site : "\(user) · \(site)").foregroundStyle(.secondary).multilineTextAlignment(.center)
                Button(update ? String(localized: "Update password") : String(localized: "Save password"), action: save).buttonStyle(.borderedProminent)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity).padding()
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Not now", action: cancel) } }
        }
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
    /// The logins saved for this site, and every login (offered only on request, M23).
    let matching: [EntrySummary]
    let all: [EntrySummary]
    let site: String
    var codes = false
    let pick: (String) -> Void
    let cancel: () -> Void
    @State private var query = ""
    @State private var showAll = false

    private var entries: [EntrySummary] { showAll ? all : matching }

    var body: some View {
        NavigationStack {
            List {
                if matching.isEmpty && !showAll {
                    // The moment a look-alike site asks is when nothing matches: say so, and list nothing by default.
                    Section {
                        Text(site.isEmpty ? String(localized: "No login is saved for this site.") : String(localized: "No login is saved for \(site)."))
                        Text("Check the address before filling anything here. A site that only looks like yours is how passwords get stolen.")
                            .font(.footnote).foregroundStyle(.secondary)
                        Button("Show All Logins") { showAll = true }
                    }
                } else {
                    if showAll && !site.isEmpty {
                        Section { Text("None of these is saved for \(site).").font(.footnote).foregroundStyle(.orange) }
                    } else if !site.isEmpty {
                        Section { Text(codes ? "One-time codes for \(site)" : "Logins for \(site)").font(.footnote).foregroundStyle(.secondary) }
                    }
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
            }
            .searchable(text: $query)
            .navigationTitle("Hush")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel", action: cancel) } }
        }
    }
}
