import SwiftUI

struct ClipsView: View {
    @EnvironmentObject var model: AppModel
    @State private var shareURL: URL?

    var body: some View {
        NavigationStack {
            List {
                if model.clips.isEmpty {
                    ContentUnavailableView("No clips yet", systemImage: "doc.on.clipboard",
                        description: Text("Copy something on another device, or send what is on this one with the button above. Clips are kept for 24 hours."))
                }
                ForEach(model.clips) { c in
                    ClipRow(clip: c)
                        .contentShape(Rectangle())
                        .onTapGesture { Task { if let u = await model.copy(c) { shareURL = u } } }
                        .swipeActions(edge: .leading) { Button(c.pinned ? String(localized: "Unpin") : String(localized: "Pin")) { Task { await model.pin(c) } }.tint(Brand.deepIndigo) }
                }
            }
            .navigationTitle("Clips")
            .toolbar {
                Button { Task { await model.sendPasteboard() } } label: { Label("Send pasteboard", systemImage: "paperplane") }
            }
            .sheet(item: Binding(get: { shareURL.map(ShareItem.init) }, set: { shareURL = $0?.url })) { ActivityView(url: $0.url) }
        }
    }
}

struct ShareItem: Identifiable { let url: URL; var id: URL { url } }

struct ClipRow: View {
    @EnvironmentObject var model: AppModel
    let clip: ClipInfo
    @State private var image: UIImage?

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: icon).frame(width: 26).foregroundStyle(Brand.accent).padding(.top, 2)
            VStack(alignment: .leading, spacing: 4) {
                Text(Fmt.clipTitle(name: clip.name, snippet: clip.snippet, mime: clip.mime, size: clip.size)).lineLimit(2)
                if let image { Image(uiImage: image).resizable().scaledToFit().frame(maxHeight: 120).clipShape(RoundedRectangle(cornerRadius: 8)) }
                HStack(spacing: 6) {
                    Text(clip.originName.isEmpty ? "unknown" : clip.originName)
                    Text("·"); Text(Fmt.age(ms: clip.createdMs))
                    if clip.size > 0 && clip.snippet == nil && clip.name != nil { Text("·"); Text(Fmt.bytes(clip.size)) }
                }.font(.caption).foregroundStyle(Brand.secondaryText)
            }
            Spacer()
            if clip.pinned { Image(systemName: "pin.fill").font(.caption).foregroundStyle(Brand.accent) }
            if !clip.cached { Badge(text: clip.online ? String(localized: "on demand") : String(localized: "offline"), tint: clip.online ? Brand.accent : .gray) }
        }
        .opacity(clip.cached || clip.online ? 1 : 0.55)
        .task(id: clip.cached) { if clip.mime.hasPrefix("image/") { image = await model.image(for: clip) } }
    }

    private var icon: String {
        if clip.mime.hasPrefix("image/") { return "photo" }
        if clip.mime.hasPrefix("text/") { return "text.alignleft" }
        return "doc"
    }
}

struct ActivityView: UIViewControllerRepresentable {
    let url: URL
    func makeUIViewController(context: Context) -> UIActivityViewController { UIActivityViewController(activityItems: [url], applicationActivities: nil) }
    func updateUIViewController(_ vc: UIActivityViewController, context: Context) {}
}
