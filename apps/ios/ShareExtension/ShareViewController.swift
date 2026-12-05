import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// "Share → Hush": queues text, links, images and files for the app to send to your other devices.
final class ShareViewController: UIViewController {
    private let model = ShareModel()

    override func viewDidLoad() {
        super.viewDidLoad()
        model.finish = { [weak self] in self?.extensionContext?.completeRequest(returningItems: nil) }
        model.cancel = { [weak self] in
            self?.model.discardFiles()
            self?.extensionContext?.cancelRequest(withError: NSError(domain: "pl.emdzej.hush.share", code: NSUserCancelledError))
        }
        let host = UIHostingController(rootView: ShareView(model: model))
        addChild(host); view.addSubview(host.view); host.view.frame = view.bounds
        host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]; host.didMove(toParent: self)
        Task { await model.load(extensionContext?.inputItems as? [NSExtensionItem] ?? []) }
    }
}

/// One thing being shared, already copied out of the host app.
struct SharedThing: Identifiable {
    enum Payload { case text(String), file(URL) }
    let id = UUID()
    var payload: Payload
    var mime: String
    var name: String?
    var size: Int64

    var summary: String {
        switch payload {
        case .text(let t): return t.count > 140 ? String(t.prefix(140)) + "…" : t
        case .file: return name ?? String(localized: "File")
        }
    }
    var isText: Bool { if case .text = payload { return true } else { return false } }
}

@MainActor
final class ShareModel: ObservableObject {
    @Published var things: [SharedThing] = []
    @Published var loading = true
    @Published var secret = false
    @Published var error: String?
    @Published var queued = false
    var finish: () -> Void = {}
    var cancel: () -> Void = {}

    /// Same cap as the engine (100 MB).
    static let maxBytes: Int64 = 100 * 1024 * 1024

    func load(_ items: [NSExtensionItem]) async {
        defer { loading = false }
        for item in items {
            for p in item.attachments ?? [] {
                if let t = await Self.loadThing(p) { things.append(t) }
            }
        }
        if things.isEmpty { error = String(localized: "Nothing Hush can send here.") }
        if let big = things.first(where: { $0.size > Self.maxBytes }) {
            error = String(localized: "\(big.name ?? "This item") is larger than 100 MB, the most Hush sends.")
        }
    }

    func send() {
        let box = Outbox.shared
        let now = UInt64(Date().timeIntervalSince1970 * 1000)
        do {
            for t in things {
                switch t.payload {
                case .text(let s):
                    try box.enqueue(data: Data(s.utf8), meta: .init(mime: t.mime, name: nil, concealed: secret, createdMs: now))
                case .file(let url):
                    try box.enqueue(file: url, meta: .init(mime: t.mime, name: t.name, concealed: secret, createdMs: now))
                }
            }
            queued = true
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) { self.finish() }
        } catch {
            self.error = String(localized: "Could not queue it: \(error.localizedDescription)")
        }
    }

    /// Deletes the temporary copies of shared files when nothing is sent (L15).
    func discardFiles() {
        for t in things { if case .file(let u) = t.payload { try? FileManager.default.removeItem(at: u) } }
    }

    /// Prefer a URL or plain text; otherwise copy the file representation (never loading it into memory).
    private static func loadThing(_ p: NSItemProvider) async -> SharedThing? {
        if p.hasItemConformingToTypeIdentifier(UTType.url.identifier), !p.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier),
           let u = try? await p.loadItem(forTypeIdentifier: UTType.url.identifier) as? URL {
            return SharedThing(payload: .text(u.absoluteString), mime: "text/plain", name: nil, size: Int64(u.absoluteString.utf8.count))
        }
        if p.hasItemConformingToTypeIdentifier(UTType.plainText.identifier),
           let s = try? await p.loadItem(forTypeIdentifier: UTType.plainText.identifier) as? String {
            return SharedThing(payload: .text(s), mime: "text/plain", name: nil, size: Int64(s.utf8.count))
        }
        let type = [UTType.image, .movie, .pdf, .data].first { p.hasItemConformingToTypeIdentifier($0.identifier) }
        guard let type else { return nil }
        return await withCheckedContinuation { cont in
            _ = p.loadFileRepresentation(forTypeIdentifier: type.identifier) { url, _ in
                // The provided file disappears when this returns: copy it somewhere we own first.
                guard let url else { return cont.resume(returning: nil) }
                let copy = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + "-" + url.lastPathComponent)
                do { try FileManager.default.copyItem(at: url, to: copy) } catch { return cont.resume(returning: nil) }
                let size = (try? copy.resourceValues(forKeys: [.fileSizeKey]).fileSize).map(Int64.init) ?? 0
                let ut = UTType(filenameExtension: url.pathExtension) ?? type
                cont.resume(returning: SharedThing(payload: .file(copy), mime: ut.preferredMIMEType ?? "application/octet-stream",
                                                   name: p.suggestedName.map { n in n.contains(".") ? n : n + "." + url.pathExtension } ?? url.lastPathComponent,
                                                   size: size))
            }
        }
    }
}

struct ShareView: View {
    @ObservedObject var model: ShareModel

    var body: some View {
        NavigationStack {
            Form {
                if model.loading {
                    ProgressView()
                } else if model.queued {
                    Label("Queued. Hush sends it to your devices as soon as the app is open.", systemImage: "checkmark.circle.fill")
                        .foregroundStyle(.green)
                } else {
                    Section {
                        ForEach(model.things) { t in
                            Label {
                                Text(t.summary).lineLimit(4)
                            } icon: {
                                Image(systemName: t.isText ? "text.alignleft" : (t.mime.hasPrefix("image/") ? "photo" : "doc"))
                            }
                        }
                    } header: { Text("Send to your devices") } footer: {
                        Text("Your other devices see it in their clips (last 24 hours). It goes out when Hush is open: iOS does not let it send in the background.")
                    }
                    if model.things.contains(where: \.isText) {
                        Section {
                            Toggle("Send as a secret", isOn: $model.secret)
                        } footer: { Text("No preview on other devices, and it expires after 60 seconds.") }
                    }
                    if let e = model.error { Text(e).foregroundStyle(.red) }
                }
            }
            .navigationTitle("Hush")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", action: model.cancel) }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Send", action: model.send).disabled(model.loading || model.queued || model.things.isEmpty || model.error != nil)
                }
            }
        }
    }
}
