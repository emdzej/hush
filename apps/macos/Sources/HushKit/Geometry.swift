import CoreGraphics

public enum Geometry {
    /// Convert a rectangle from Accessibility coordinates (origin top-left of the *primary* display, y down)
    /// to Cocoa screen coordinates (origin bottom-left of the primary display, y up).
    /// Other displays hang off the primary one in both systems, so only the primary's height matters.
    public static func cocoaRect(fromAX r: CGRect, primaryHeight: CGFloat) -> CGRect {
        CGRect(x: r.minX, y: primaryHeight - r.maxY, width: r.width, height: r.height)
    }

    /// Where to put a popup (its bottom-left corner, Cocoa coordinates) relative to `anchor`.
    /// Prefers just below the anchor, flips above if there is no room, then clamps to the screen
    /// that holds the anchor (or has the most overlap with it).
    public static func popupOrigin(anchor: CGRect, size: CGSize, screens: [CGRect], gap: CGFloat = 6) -> CGPoint {
        guard let screen = screen(for: anchor, in: screens) else { return anchor.origin }
        var x = anchor.minX
        var y = anchor.minY - gap - size.height // below: popup's top edge sits `gap` under the anchor
        if y < screen.minY { // no room below
            let above = anchor.maxY + gap
            y = above + size.height <= screen.maxY ? above : max(screen.minY, screen.maxY - size.height)
        }
        x = min(max(x, screen.minX + 8), screen.maxX - size.width - 8)
        y = min(max(y, screen.minY), screen.maxY - size.height)
        return CGPoint(x: x, y: y)
    }

    public static func screen(for anchor: CGRect, in screens: [CGRect]) -> CGRect? {
        let p = CGPoint(x: anchor.midX, y: anchor.midY)
        if let s = screens.first(where: { $0.contains(p) }) { return s }
        let best = screens.max { overlap($0, anchor) < overlap($1, anchor) }
        return best ?? screens.first
    }

    private static func overlap(_ a: CGRect, _ b: CGRect) -> CGFloat {
        let i = a.intersection(b)
        return i.isNull ? 0 : i.width * i.height
    }

    /// A caret rectangle some apps report as empty or off-screen is not usable.
    public static func usable(_ r: CGRect) -> Bool {
        !r.isNull && !r.isInfinite && r.origin.x.isFinite && r.origin.y.isFinite && (r.width > 0 || r.height > 0)
            && !(r.origin.x == 0 && r.origin.y == 0 && r.width == 0 && r.height == 0)
    }
}
