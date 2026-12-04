import SwiftUI
import HushKit

struct ClipsView: View {
    @ObservedObject var model: AppModel
    @State private var query = ""
    @State private var selected: String?

    private var shown: [ClipSummary] { Display.filter(model.clips, query: query) }

    var body: some View {
        HSplitView {
            Group {
                if shown.isEmpty {
                    VStack(spacing: 8) {
                        Image(systemName: "doc.on.clipboard").font(.largeTitle).foregroundStyle(.secondary)
                        Text(model.clips.isEmpty ? String(localized: "No clips in the last 24 hours") : String(localized: "No matches")).font(.headline)
                        if model.clips.isEmpty {
                            Text("Copy something on any of your devices and it shows up here.").foregroundStyle(.secondary)
                        }
                    }
                    .multilineTextAlignment(.center).padding().frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    List(shown, selection: $selected) { c in
                        ClipListRow(clip: c)
                            .accessibilityLabel("\(Display.title(c)), \(c.originName)")
                            .testID("clip-\(Display.title(c).prefix(30))")
                    }
                    .listStyle(.inset)
                }
            }
            .frame(minWidth: 280, idealWidth: 340, maxWidth: 520)
            Group {
                if let id = selected, let clip = model.clips.first(where: { $0.id == id }) {
                    ClipDetail(clip: clip, model: model)
                } else {
                    Text("Select a clip").foregroundStyle(.secondary).frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            .frame(minWidth: 320, maxWidth: .infinity)
        }
        .searchable(text: $query, prompt: "Search clips")
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    Button("Send what is on the clipboard") { Task { await sendClipboard() } }.testID("clips-send-clipboard")
                    Button("Send a file…") { Task { await sendFile() } }.testID("clips-send-file")
                } label: { Label("Send", systemImage: "paperplane") }
                .testID("clips-send")
            }
        }
    }

    private func sendClipboard() async {
        let pb = NSPasteboard.general
        if let s = pb.string(forType: .string), !s.isEmpty {
            if await model.attempt({ try await model.client.clipSend(Data(s.utf8), mime: "text/plain") }) != nil {
                model.show(String(localized: "Sent to your other devices"))
                await model.refresh()
            }
        } else if let png = pb.data(forType: .png) ?? pb.data(forType: .tiff) {
            let mime = pb.data(forType: .png) != nil ? "image/png" : "image/tiff"
            if await model.attempt({ try await model.client.clipSend(png, mime: mime) }) != nil {
                model.show(String(localized: "Image sent to your other devices"))
                await model.refresh()
            }
        } else {
            model.show(String(localized: "The clipboard has no text or image to send"), error: true)
        }
    }

    private func sendFile() async {
        guard let url = Files.open(message: String(localized: "Choose a file to send to your other devices")) else { return }
        let size = (try? FileManager.default.attributesOfItem(atPath: url.path)[.size] as? Int) ?? 0
        if size > Files.maxClipBytes {
            model.show(String(localized: "That file is \(Display.size(UInt64(size))); the limit is 100 MB"), error: true)
            return
        }
        guard let data = await model.attempt({ try Data(contentsOf: url) }) else { return }
        if await model.attempt({ try await model.client.clipSend(data, mime: Files.mime(for: url), name: url.lastPathComponent) }) != nil {
            model.show("Sent \(url.lastPathComponent)")
            await model.refresh()
        }
    }
}

struct ClipListRow: View {
    let clip: ClipSummary

    private var icon: String {
        switch Display.kind(mime: clip.mime) { case .text: "text.alignleft"; case .image: "photo"; case .file: "doc" }
    }

    var body: some View {
        let state = Display.state(clip)
        HStack(spacing: 10) {
            Image(systemName: icon).frame(width: 22).foregroundStyle(.secondary)
            VStack(alignment: .leading, spacing: 2) {
                Text(Display.title(clip)).lineLimit(1)
                Text(Display.subtitle(clip, nowMs: UInt64(Date().timeIntervalSince1970 * 1000)))
                    .font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 4)
            if clip.pinned { Image(systemName: "pin.fill").font(.caption).foregroundStyle(.tint) }
            if state == .onDemand { Image(systemName: "icloud.and.arrow.down").font(.caption).foregroundStyle(.secondary) }
        }
        .padding(.vertical, 2)
        .opacity(state == .deviceOffline ? 0.5 : 1)
    }
}

struct ClipDetail: View {
    let clip: ClipSummary
    @ObservedObject var model: AppModel
    @State private var content: ClipContent?
    @State private var problem: String?
    @State private var loading = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(clip.name ?? Display.title(clip)).font(.title3.weight(.semibold)).lineLimit(2)
                    Text("\(clip.originName) · \(clip.mime) · \(Display.size(clip.size))").font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                if clip.secret == true { Badge(text: "secret", tint: .red) }
                if Display.state(clip) == .deviceOffline { Badge(text: String(localized: "device offline"), tint: .secondary) }
            }
            Group {
                if loading {
                    ProgressView("Fetching from \(clip.originName)…").frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if let problem {
                    Text(problem).foregroundStyle(.red).frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if let c = content {
                    preview(c)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            HStack {
                Button("Copy to clipboard") { copy() }.buttonStyle(.borderedProminent).disabled(content == nil).testID("clip-copy")
                if Display.kind(mime: clip.mime) != .text {
                    Button("Save…") { save() }.disabled(content == nil).testID("clip-save")
                }
                Button(clip.pinned ? String(localized: "Unpin") : String(localized: "Pin")) {
                    Task {
                        _ = await model.attempt { try await model.client.clipPin(id: clip.id, pinned: !clip.pinned) }
                        await model.refresh()
                    }
                }
                .testID("clip-pin")
                Spacer()
            }
        }
        .padding(18)
        .task(id: clip.id) { await load() }
    }

    @ViewBuilder
    private func preview(_ c: ClipContent) -> some View {
        switch Display.kind(mime: clip.mime) {
        case .text:
            ScrollView { Text(String(decoding: c.bytes, as: UTF8.self)).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding(10) }
                .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 8))
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(Color(nsColor: .separatorColor)))
        case .image:
            if let img = NSImage(data: c.bytes) {
                Image(nsImage: img).resizable().scaledToFit().frame(maxWidth: .infinity, maxHeight: .infinity)
                    .accessibilityLabel("Image preview")
            } else { Text("This image cannot be previewed").foregroundStyle(.secondary) }
        case .file:
            VStack(spacing: 8) {
                Image(systemName: "doc").font(.system(size: 44)).foregroundStyle(.secondary)
                Text(clip.name ?? String(localized: "File")).font(.headline)
                Text(Display.size(clip.size)).foregroundStyle(.secondary)
            }
        }
    }

    private func load() async {
        content = nil; problem = nil; loading = true
        defer { loading = false }
        do { content = try await model.client.clipGet(id: clip.id) }
        catch { problem = Display.state(clip) == .deviceOffline ? String(localized: "The device that has this clip is offline. It can be fetched when that device is back.") : error.localizedDescription }
    }

    private func copy() {
        guard let c = content else { return }
        do { try Paster.write(c, to: .general); model.show(String(localized: "Copied")) }
        catch { model.show(error.localizedDescription, error: true) }
    }

    private func save() {
        guard let c = content, let url = Files.save(suggested: clip.name ?? "clip.\(Paster.mimeExtension(clip.mime))", message: String(localized: "Save this clip")) else { return }
        do { try c.bytes.write(to: url, options: .atomic); model.show("Saved \(url.lastPathComponent)") }
        catch { model.show(error.localizedDescription, error: true) }
    }
}
