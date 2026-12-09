#if DEBUG
import AppKit
import SwiftUI

/// Hidden `--render NAME --out DIR`: draw one sheet into a window that is never put on screen and save it as a PNG,
/// in light and dark. For checking layout without opening anything on the desktop. Names: login-form, wifi-form.
@MainActor
enum Render {
    static func run(_ name: String, model: AppModel, out: String) async {
        try? FileManager.default.createDirectory(atPath: out, withIntermediateDirectories: true)
        for (suffix, look) in [("light", NSAppearance.Name.aqua), ("dark", .darkAqua)] {
            let view: AnyView
            switch name {
            case "login-form": view = AnyView(LoginFormView(model: model, mode: .add, done: { _ in }))
            case "wifi-form": view = AnyView(WifiFormView(model: model, editing: nil, done: { _ in }))
            default: print("unknown --render \(name)"); return
            }
            let host = NSHostingView(rootView: view.background(Color(nsColor: .windowBackgroundColor)))
            host.frame.size = host.fittingSize
            let window = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
            window.appearance = NSAppearance(named: look)
            window.contentView = host
            try? await Task.sleep(nanoseconds: 400_000_000)   // let SwiftUI lay out and draw
            host.layoutSubtreeIfNeeded()
            guard let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds) else { continue }
            host.cacheDisplay(in: host.bounds, to: rep)
            let path = "\(out)/\(name)-\(suffix).png"
            try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
            print("rendered \(path)")
        }
    }
}
#endif
