import AppKit
import HushKit
import SwiftUI
import UniformTypeIdentifiers

/// "Share → Hush" on the Mac: sends text, links, images and files to your other devices straight away,
/// through the running hushd (App Group socket).
final class ShareViewController: NSViewController {
    private let model = MacShareModel()

    override func loadView() { view = NSView(frame: NSRect(x: 0, y: 0, width: 380, height: 220)) }

    override func viewDidLoad() {
        super.viewDidLoad()
        model.finish = { [weak self] in self?.extensionContext?.completeRequest(returningItems: nil) }
        model.cancel = { [weak self] in
            self?.extensionContext?.cancelRequest(withError: NSError(domain: NSCocoaErrorDomain, code: NSUserCancelledError))
        }
        let host = NSHostingView(rootView: MacShareView(model: model))
        host.frame = view.bounds; host.autoresizingMask = [.width, .height]
        view.addSubview(host)
        Task { await model.load(extensionContext?.inputItems as? [NSExtensionItem] ?? []) }
    }
}

struct MacShared: Identifiable {
    let id = UUID()
    var data: Data
    var mime: String
    var name: String?
    var summary: String
    var isText: Bool
}

@MainActor
final class MacShareModel: ObservableObject {
    @Published var things: [MacShared] = []
    @Published var loading = true
    @Published var sending = false
    @Published var secret = false
    @Published var error: String?
    @Published var done = false
    var finish: () -> Void = {}
    var cancel: () -> Void = {}
    static let maxBytes = 100 * 1024 * 1024

    func load(_ items: [NSExtensionItem]) async {
        defer { loading = false }
        for item in items { for p in item.attachments ?? [] { if let t = await Self.load(p) { things.append(t) } } }
        if things.isEmpty { error = String(localized: "Nothing Hush can send here.") }
        if let big = things.first(where: { $0.data.count > Self.maxBytes }) { error = String(localized: "\(big.name ?? "This item") is larger than 100 MB.") }
    }

    func send() {
        guard let path = HushPaths.groupSocketPath() else { error = String(localized: "Open Hush once to set it up."); return }
        let client = HushClient(socketPath: path)
        sending = true
        Task {
            do {
                for t in things { _ = try await client.clipSend(t.data, mime: t.mime, name: t.name, concealed: secret) }
                done = true
                try? await Task.sleep(nanoseconds: 900_000_000)
                finish()
            } catch {
                self.error = String(localized: "Hush is not running. Open Hush, then share again.")
                sending = false
            }
        }
    }

    private static func load(_ p: NSItemProvider) async -> MacShared? {
        if p.hasItemConformingToTypeIdentifier(UTType.url.identifier), !p.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier),
           let u = try? await p.loadItem(forTypeIdentifier: UTType.url.identifier) as? URL {
            return MacShared(data: Data(u.absoluteString.utf8), mime: "text/plain", name: nil, summary: u.absoluteString, isText: true)
        }
        if p.hasItemConformingToTypeIdentifier(UTType.plainText.identifier),
           let s = try? await p.loadItem(forTypeIdentifier: UTType.plainText.identifier) as? String {
            return MacShared(data: Data(s.utf8), mime: "text/plain", name: nil, summary: String(s.prefix(160)), isText: true)
        }
        let type = [UTType.fileURL, .image, .movie, .pdf, .data].first { p.hasItemConformingToTypeIdentifier($0.identifier) }
        guard let type else { return nil }
        if type == .fileURL, let u = try? await p.loadItem(forTypeIdentifier: UTType.fileURL.identifier) as? URL,
           let d = try? Data(contentsOf: u, options: .mappedIfSafe) {
            let mime = UTType(filenameExtension: u.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
            return MacShared(data: d, mime: mime, name: u.lastPathComponent, summary: u.lastPathComponent, isText: false)
        }
        return await withCheckedContinuation { cont in
            _ = p.loadFileRepresentation(forTypeIdentifier: type.identifier) { url, _ in
                guard let url, let d = try? Data(contentsOf: url, options: .mappedIfSafe) else { return cont.resume(returning: nil) }
                let mime = (UTType(filenameExtension: url.pathExtension) ?? type).preferredMIMEType ?? "application/octet-stream"
                let name = p.suggestedName ?? url.lastPathComponent
                cont.resume(returning: MacShared(data: d, mime: mime, name: name, summary: name, isText: false))
            }
        }
    }
}

struct MacShareView: View {
    @ObservedObject var model: MacShareModel
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                MeshMark(ink: .secondary.opacity(0.6), lit: .accentColor).frame(height: 18)
                Text("Send to your devices").font(.headline)
            }
            if model.loading {
                ProgressView().frame(maxWidth: .infinity)
            } else if model.done {
                Label("Sent. It is in your other devices' clips.", systemImage: "checkmark.circle.fill").foregroundStyle(.green)
            } else {
                ForEach(model.things.prefix(4)) { t in
                    Label(t.summary, systemImage: t.isText ? "text.alignleft" : (t.mime.hasPrefix("image/") ? "photo" : "doc"))
                        .lineLimit(2)
                }
                if model.things.count > 4 { Text("and \(model.things.count - 4) more").foregroundStyle(.secondary) }
                if model.things.contains(where: \.isText) {
                    Toggle("Send as a secret (no preview, expires in 60 seconds)", isOn: $model.secret)
                }
                if let e = model.error { Text(e).foregroundStyle(.red) }
            }
            Spacer(minLength: 0)
            HStack {
                Spacer()
                Button("Cancel", action: model.cancel).keyboardShortcut(.cancelAction)
                Button("Send", action: model.send).keyboardShortcut(.defaultAction)
                    .disabled(model.loading || model.sending || model.done || model.things.isEmpty || model.error != nil)
            }
        }
        .padding(16)
    }
}
