import SwiftUI
#if canImport(AppKit)
import AppKit
#endif

/// The Hush mark: four devices, each linked to every other, one of them (ours) lit.
/// Same geometry as scripts/icon.py (a 1000-unit square); keep them in step.
public struct MeshMark: View {
    public static let nodes: [(x: CGFloat, y: CGFloat, r: CGFloat)] = [(344, 278, 66), (748, 382, 50), (288, 668, 54), (676, 702, 86)]
    public static let edges = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]
    /// Bounding box of the mark inside the 1000-unit square.
    public static let box = CGRect(x: 222, y: 212, width: 612, height: 576)

    var ink: Color
    var lit: Color
    public init(ink: Color, lit: Color) { self.ink = ink; self.lit = lit }

    public var body: some View {
        Canvas { ctx, size in
            let k = min(size.width / Self.box.width, size.height / Self.box.height)
            func p(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: (x - Self.box.minX) * k, y: (y - Self.box.minY) * k) }
            var lines = Path()
            for (a, b) in Self.edges {
                lines.move(to: p(Self.nodes[a].x, Self.nodes[a].y)); lines.addLine(to: p(Self.nodes[b].x, Self.nodes[b].y))
            }
            ctx.stroke(lines, with: .color(ink), style: StrokeStyle(lineWidth: 20 * k, lineCap: .round))
            for (i, n) in Self.nodes.enumerated() {
                let r = n.r * k, c = p(n.x, n.y)
                ctx.fill(Path(ellipseIn: CGRect(x: c.x - r, y: c.y - r, width: 2 * r, height: 2 * r)),
                         with: .color(i == Self.nodes.count - 1 ? lit : ink))
            }
        }
        .aspectRatio(Self.box.width / Self.box.height, contentMode: .fit)
        .accessibilityHidden(true)
    }
}

/// A large, faint mark bleeding off the bottom-right corner, behind a screen's content.
public struct MeshWatermark: View {
    var tint: Color
    public init(tint: Color) { self.tint = tint }
    public var body: some View {
        GeometryReader { g in
            MeshMark(ink: tint.opacity(0.06), lit: tint.opacity(0.10))
                .frame(width: max(g.size.width, g.size.height) * 0.75)
                .position(x: g.size.width * 0.92, y: g.size.height * 0.86)
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

#if canImport(AppKit)
public extension MeshMark {
    /// A monochrome template image of the mark for the menu bar (the system tints it).
    /// Lines are a touch heavier than in the icon so they survive at 18 pt.
    static func templateImage(height: CGFloat = 16) -> NSImage {
        let k = height / box.height
        let img = NSImage(size: NSSize(width: box.width * k, height: height), flipped: true) { _ in
            func p(_ x: CGFloat, _ y: CGFloat) -> NSPoint { NSPoint(x: (x - box.minX) * k, y: (y - box.minY) * k) }
            NSColor.black.setStroke(); NSColor.black.setFill()
            let lines = NSBezierPath(); lines.lineWidth = max(1.2, 34 * k); lines.lineCapStyle = .round
            for (a, b) in edges { lines.move(to: p(nodes[a].x, nodes[a].y)); lines.line(to: p(nodes[b].x, nodes[b].y)) }
            lines.stroke()
            for n in nodes {
                let r = n.r * k * 1.1, c = p(n.x, n.y)
                NSBezierPath(ovalIn: NSRect(x: c.x - r, y: c.y - r, width: 2 * r, height: 2 * r)).fill()
            }
            return true
        }
        img.isTemplate = true
        img.accessibilityDescription = "Hush"
        return img
    }
}
#endif
