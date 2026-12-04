//! Popup placement. All coordinates are Windows screen pixels: origin at the top-left of the primary
//! monitor, x to the right, y **down**, like `RECT`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { left, top, right, bottom }
    }
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
    pub fn center(&self) -> Point {
        Point { x: self.left + self.width() / 2, y: self.top + self.height() / 2 }
    }
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.left && p.x < self.right && p.y >= self.top && p.y < self.bottom
    }
    fn overlap_area(&self, o: &Rect) -> i64 {
        let w = (self.right.min(o.right) - self.left.max(o.left)).max(0) as i64;
        let h = (self.bottom.min(o.bottom) - self.top.max(o.top)).max(0) as i64;
        w * h
    }
}

/// Where the popup is anchored, best first: the text caret, the focused element, the pointer, the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorKind {
    Caret,
    Element,
    Pointer,
    Window,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub rect: Rect,
    pub kind: AnchorKind,
}

/// A rectangle some apps report as empty, huge or off-screen is not a real anchor. A caret is legitimately
/// zero-width but must have height.
pub fn usable(r: &Rect, kind: AnchorKind) -> bool {
    let sane = |v: i32| v.abs() < 100_000;
    if !(sane(r.left) && sane(r.top) && sane(r.right) && sane(r.bottom)) {
        return false;
    }
    if r.right < r.left || r.bottom < r.top {
        return false;
    }
    if r.left == 0 && r.top == 0 && r.right == 0 && r.bottom == 0 {
        return false; // Win32 reports "no caret" as an all-zero rectangle
    }
    match kind {
        AnchorKind::Caret => r.height() > 0,
        _ => r.width() > 0 && r.height() > 0,
    }
}

/// Choose the first usable anchor, falling back through the chain. `pointer` is the mouse position.
pub fn resolve_anchor(caret: Option<Rect>, element: Option<Rect>, pointer: Option<Point>, window: Option<Rect>) -> Option<Anchor> {
    if let Some(r) = caret.filter(|r| usable(r, AnchorKind::Caret)) {
        return Some(Anchor { rect: r, kind: AnchorKind::Caret });
    }
    if let Some(r) = element.filter(|r| usable(r, AnchorKind::Element)) {
        return Some(Anchor { rect: r, kind: AnchorKind::Element });
    }
    if let Some(p) = pointer {
        // The pointer has no extent; give it the height of a cursor so "below" clears it.
        return Some(Anchor { rect: Rect::new(p.x, p.y, p.x + 1, p.y + 20), kind: AnchorKind::Pointer });
    }
    window.filter(|r| usable(r, AnchorKind::Window)).map(|r| Anchor { rect: r, kind: AnchorKind::Window })
}

/// The monitor work area that holds the anchor's centre, else the one with the most overlap, else the first.
pub fn monitor_for(anchor: &Rect, monitors: &[Rect]) -> Option<Rect> {
    let c = anchor.center();
    if let Some(m) = monitors.iter().find(|m| m.contains(c)) {
        return Some(*m);
    }
    // Most overlap wins; with no overlap at all (an anchor on no monitor) use the first, not an arbitrary one.
    let best = monitors.iter().copied().max_by_key(|m| m.overlap_area(anchor))?;
    if best.overlap_area(anchor) > 0 {
        Some(best)
    } else {
        monitors.first().copied()
    }
}

/// Top-left corner for the popup. Below the anchor if it fits, otherwise above, otherwise clamped; always
/// fully inside the monitor's work area. A window anchor centres the popup in the window instead.
pub fn place(anchor: &Anchor, size: Size, monitors: &[Rect], gap: i32) -> Point {
    let Some(mon) = monitor_for(&anchor.rect, monitors) else {
        return Point { x: anchor.rect.left, y: anchor.rect.bottom + gap };
    };
    let margin = 8;
    let clamp_x = |x: i32| x.min(mon.right - size.w - margin).max(mon.left + margin);
    let clamp_y = |y: i32| y.min(mon.bottom - size.h).max(mon.top);

    if anchor.kind == AnchorKind::Window {
        let c = anchor.rect.center();
        return Point { x: clamp_x(c.x - size.w / 2), y: clamp_y(c.y - size.h / 2) };
    }

    let below = anchor.rect.bottom + gap;
    let y = if below + size.h <= mon.bottom {
        below
    } else {
        let above = anchor.rect.top - gap - size.h;
        if above >= mon.top {
            above
        } else {
            mon.bottom - size.h
        }
    };
    Point { x: clamp_x(anchor.rect.left), y: clamp_y(y) }
}

/// Scale a logical size (as designed) to physical pixels for a monitor at `dpi` (96 = 100%).
pub fn scaled(logical: Size, dpi: u32) -> Size {
    let f = |v: i32| ((v as i64 * dpi as i64 + 48) / 96) as i32;
    Size { w: f(logical.w), h: f(logical.h) }
}

/// Where a normal (framed) window should go so all of it is on the work area: unchanged when it already fits,
/// otherwise shrunk to the work area less `margin` on each side and centred on it. Never smaller than `min`
/// (then it is pinned to the work area's top-left so at least the title bar and the start of the content show).
pub fn fit_window(window: Rect, work: Rect, margin: i32, min: Size) -> Rect {
    let fits = window.left >= work.left && window.top >= work.top && window.right <= work.right && window.bottom <= work.bottom;
    if fits {
        return window;
    }
    let w = window.width().min(work.width() - 2 * margin).max(min.w);
    let h = window.height().min(work.height() - 2 * margin).max(min.h);
    let left = (work.left + (work.width() - w) / 2).max(work.left);
    let top = (work.top + (work.height() - h) / 2).max(work.top);
    Rect::new(left, top, left + w, top + h)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: Rect = Rect::new(0, 0, 1920, 1040); // work area: 40 px taskbar at the bottom
    const SIZE: Size = Size { w: 520, h: 378 };

    #[test]
    fn a_window_that_fits_is_left_alone() {
        let w = Rect::new(100, 100, 1116, 819);
        assert_eq!(fit_window(w, MON, 16, Size { w: 796, h: 599 }), w);
    }

    #[test]
    fn a_window_bigger_than_the_screen_is_shrunk_and_centred() {
        // What the CI runner did: a 1016x719 window on a ~894x590 work area.
        let work = Rect::new(0, 0, 894, 590);
        let r = fit_window(Rect::new(0, 0, 1016, 719), work, 8, Size { w: 796, h: 400 });
        assert_eq!((r.width(), r.height()), (878, 574));
        assert!(r.left >= 0 && r.top >= 0 && r.right <= 894 && r.bottom <= 590);
    }

    #[test]
    fn a_window_partly_off_screen_is_moved_back_on() {
        let r = fit_window(Rect::new(1500, 900, 2516, 1619), MON, 16, Size { w: 796, h: 599 });
        assert_eq!((r.width(), r.height()), (1016, 719));
        assert!(r.left >= 0 && r.right <= 1920 && r.bottom <= 1040);
    }

    #[test]
    fn never_smaller_than_the_minimum() {
        let r = fit_window(Rect::new(0, 0, 1016, 719), Rect::new(0, 0, 640, 440), 8, Size { w: 796, h: 599 });
        assert_eq!((r.left, r.top, r.width(), r.height()), (0, 0, 796, 599));
    }

    fn caret(x: i32, y: i32) -> Anchor {
        Anchor { rect: Rect::new(x, y, x, y + 18), kind: AnchorKind::Caret }
    }

    #[test]
    fn prefers_below_the_anchor() {
        let p = place(&caret(300, 200), SIZE, &[MON], 6);
        assert_eq!(p, Point { x: 300, y: 224 }); // 200 + 18 + 6
    }

    #[test]
    fn flips_above_when_there_is_no_room_below() {
        let p = place(&caret(300, 900), SIZE, &[MON], 6);
        assert_eq!(p.y, 900 - 6 - 378);
        assert!(p.y >= 0);
    }

    #[test]
    fn clamps_when_it_fits_neither_above_nor_below() {
        let short = Rect::new(0, 0, 1920, 400);
        let p = place(&caret(100, 200), SIZE, &[short], 6);
        assert_eq!(p.y, 400 - 378, "pinned to the bottom edge of the work area");
    }

    #[test]
    fn stays_inside_the_work_area_horizontally() {
        assert_eq!(place(&caret(1900, 100), SIZE, &[MON], 6).x, 1920 - 520 - 8);
        assert_eq!(place(&caret(-50, 100), SIZE, &[MON], 6).x, 8);
    }

    #[test]
    fn picks_the_monitor_that_holds_the_anchor() {
        let left = Rect::new(-1920, 0, 0, 1040);
        let right = MON;
        let p = place(&caret(-900, 100), SIZE, &[right, left], 6);
        assert_eq!(p.x, -900, "placed on the left monitor, not dragged to the primary one");
        assert!(left.contains(Point { x: p.x, y: p.y }));
        // Near that monitor's right edge it is pulled back inside, rather than spilling onto the next one.
        assert_eq!(place(&caret(-500, 100), SIZE, &[right, left], 6).x, -528);
    }

    #[test]
    fn an_anchor_straddling_two_monitors_goes_to_the_one_with_most_overlap() {
        let a = Rect::new(1900, 100, 2100, 140); // centre is on the right monitor
        let right = Rect::new(1920, 0, 3840, 1040);
        assert_eq!(monitor_for(&a, &[MON, right]), Some(right));
        let off = Rect::new(5000, 5000, 5100, 5100); // nowhere: fall back to the first monitor
        assert_eq!(monitor_for(&off, &[MON, right]), Some(MON));
    }

    #[test]
    fn window_anchor_centres_the_popup() {
        let a = Anchor { rect: Rect::new(400, 300, 1400, 900), kind: AnchorKind::Window };
        let p = place(&a, SIZE, &[MON], 6);
        assert_eq!(p, Point { x: 900 - 260, y: 600 - 189 });
    }

    #[test]
    fn anchor_chain_falls_back_in_order() {
        let caret_ok = Some(Rect::new(10, 10, 10, 28));
        let el = Some(Rect::new(0, 0, 400, 300));
        let win = Some(Rect::new(0, 0, 800, 600));
        let ptr = Some(Point { x: 50, y: 60 });
        assert_eq!(resolve_anchor(caret_ok, el, ptr, win).unwrap().kind, AnchorKind::Caret);
        // "No caret" is an all-zero rect: use the element.
        assert_eq!(resolve_anchor(Some(Rect::new(0, 0, 0, 0)), el, ptr, win).unwrap().kind, AnchorKind::Element);
        // A zero-height caret and an empty element: use the pointer.
        assert_eq!(resolve_anchor(Some(Rect::new(5, 5, 5, 5)), Some(Rect::new(0, 0, 0, 0)), ptr, win).unwrap().kind, AnchorKind::Pointer);
        // No pointer either: the window.
        assert_eq!(resolve_anchor(None, None, None, win).unwrap().kind, AnchorKind::Window);
        assert!(resolve_anchor(None, None, None, None).is_none());
    }

    #[test]
    fn rejects_garbage_rectangles() {
        assert!(!usable(&Rect::new(10, 10, 10, 10), AnchorKind::Caret), "a caret needs height");
        assert!(usable(&Rect::new(10, 10, 10, 30), AnchorKind::Caret), "but not width");
        assert!(!usable(&Rect::new(10, 10, 10, 30), AnchorKind::Element), "an element needs both");
        assert!(!usable(&Rect::new(0, 0, 0, 0), AnchorKind::Caret));
        assert!(!usable(&Rect::new(-1_000_000, 0, 5, 20), AnchorKind::Caret), "absurd coordinates");
        assert!(!usable(&Rect::new(50, 50, 40, 70), AnchorKind::Element), "inverted");
    }

    #[test]
    fn dpi_scaling_rounds_to_the_nearest_pixel() {
        assert_eq!(scaled(SIZE, 96), SIZE);
        assert_eq!(scaled(SIZE, 144), Size { w: 780, h: 567 }); // 150%
        assert_eq!(scaled(SIZE, 192), Size { w: 1040, h: 756 }); // 200%
        assert_eq!(scaled(Size { w: 101, h: 1 }, 120), Size { w: 126, h: 1 }); // 125%: 126.25 and 1.25
    }
}
