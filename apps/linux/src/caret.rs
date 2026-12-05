//! Where is the user typing? Asks the AT-SPI accessibility bus.
//!
//! A background task remembers the last element that took keyboard focus (cheap, event driven);
//! `locate` then asks that element for the caret rectangle, falling back to the element's own
//! rectangle. It also reports the window title and application name as the "context" used to
//! narrow the credentials list.
//!
//! Wayland: AT-SPI screen coordinates are not meaningful for native Wayland clients (a client
//! does not know where its window is), so `Located::screen_coords_trusted` is false there and the
//! caller falls back to the pointer or the screen centre.

use atspi::connection::AccessibilityConnection;
use atspi::events::{Event, ObjectEvents};
use atspi::proxy::accessible::AccessibleProxy;
use atspi::proxy::component::ComponentProxy;
use atspi::proxy::text::TextProxy;
use atspi::{CoordType, Role, State};
use futures_lite::StreamExt;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Caret,
    Element,
}

#[derive(Debug, Clone, Default)]
pub struct Located {
    pub rect: Option<(Rect, Source)>,
    pub window_title: Option<String>,
    pub app_name: Option<String>,
}

type Focus = Arc<Mutex<Option<(String, String)>>>;

#[derive(Clone)]
pub struct Tracker {
    focus: Focus,
    conn: Arc<tokio::sync::OnceCell<Option<Arc<AccessibilityConnection>>>>,
}

impl Tracker {
    pub fn new() -> Self {
        Self { focus: Arc::default(), conn: Arc::default() }
    }

    async fn connection(&self) -> Option<Arc<AccessibilityConnection>> {
        self.conn
            .get_or_init(|| async {
                // Ask the session to turn accessibility on (toolkits only publish when asked).
                let _ = atspi::connection::set_session_accessibility(true).await;
                AccessibilityConnection::new().await.ok().map(Arc::new)
            })
            .await
            .clone()
    }

    /// Start following focus changes. Returns false when there is no accessibility bus.
    pub async fn start(&self) -> bool {
        let Some(c) = self.connection().await else { return false };
        if c.register_event::<atspi::events::object::StateChangedEvent>().await.is_err() {
            return false;
        }
        let focus = self.focus.clone();
        tokio::spawn(async move {
            let mut ev = std::pin::pin!(c.event_stream());
            while let Some(Ok(e)) = ev.next().await {
                if let Event::Object(ObjectEvents::StateChanged(s)) = e {
                    if s.state == State::Focused && s.enabled {
                        if let Some(name) = s.item.name() {
                            *focus.lock().unwrap() = Some((name.to_string(), s.item.path().to_string()));
                        }
                    }
                }
            }
        });
        true
    }

    /// The accessibility bus name of the app that last took keyboard focus (one per process), if AT-SPI reports it.
    pub fn focused_app(&self) -> Option<String> {
        self.focus.lock().unwrap().as_ref().map(|(bus, _)| bus.clone())
    }

    pub async fn locate(&self) -> Located {
        let mut out = Located::default();
        let Some(c) = self.connection().await else { return out };
        let Some((bus, path)) = self.focus.lock().unwrap().clone() else { return out };
        let conn = c.connection();
        let Ok(b) = AccessibleProxy::builder(conn).destination(bus.clone()).and_then(|b| b.path(path.clone())) else { return out };
        let Ok(acc) = b.build().await else { return out };

        // Caret first.
        if let Ok(tb) = TextProxy::builder(conn).destination(bus.clone()).and_then(|b| b.path(path.clone())) {
            if let Ok(text) = tb.build().await {
                if let Ok(off) = text.caret_offset().await {
                    if let Ok((x, y, w, h)) = text.get_character_extents(off, CoordType::Screen).await {
                        if h > 0 {
                            out.rect = Some((Rect { x, y, w, h }, Source::Caret));
                        }
                    }
                }
            }
        }
        // Then the element's own frame.
        if out.rect.is_none() {
            if let Ok(cb) = ComponentProxy::builder(conn).destination(bus.clone()).and_then(|b| b.path(path.clone())) {
                if let Ok(comp) = cb.build().await {
                    if let Ok((x, y, w, h)) = comp.get_extents(CoordType::Screen).await {
                        if w > 0 && h > 0 {
                            out.rect = Some((Rect { x, y, w, h }, Source::Element));
                        }
                    }
                }
            }
        }
        // Walk up to the window for its title.
        let mut cur = acc;
        for _ in 0..40 {
            let Ok(role) = cur.get_role().await else { break };
            if matches!(role, Role::Frame | Role::Window | Role::Dialog) {
                out.window_title = cur.name().await.ok().filter(|n| !n.is_empty());
                break;
            }
            let Ok(parent) = cur.parent().await else { break };
            let (Some(n), p) = (parent.name(), parent.path().as_str()) else { break };
            if p == "/org/a11y/atspi/null" {
                break;
            }
            let Ok(pb) = AccessibleProxy::builder(conn).destination(n.to_string()).and_then(|b| b.path(p.to_string())) else { break };
            let Ok(next) = pb.build().await else { break };
            cur = next;
        }
        if let Ok(app) = cur.get_application().await {
            if let (Some(n), p) = (app.name(), app.path().as_str()) {
                if let Ok(ab) = AccessibleProxy::builder(conn).destination(n.to_string()).and_then(|b| b.path(p.to_string())) {
                    if let Ok(a) = ab.build().await {
                        out.app_name = a.name().await.ok().filter(|n| !n.is_empty());
                    }
                }
            }
        }
        out
    }
}

/// Popup top-left for a caret/element rectangle: just below the line, left-aligned with it.
pub fn anchor_below(r: Rect) -> (i32, i32, i32) {
    (r.x, r.y + r.h + 4, r.h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_goes_below_the_caret_line() {
        assert_eq!(anchor_below(Rect { x: 100, y: 200, w: 1, h: 18 }), (100, 222, 18));
    }
}

/// The X11 window that has focus (`_NET_ACTIVE_WINDOW`), or None off X11 or without a window manager that sets it.
pub fn x11_active_window() -> Option<u32> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};
    let (c, screen) = x11rb::connect(None).ok()?;
    let root = c.setup().roots.get(screen)?.root;
    let atom = c.intern_atom(false, b"_NET_ACTIVE_WINDOW").ok()?.reply().ok()?.atom;
    let r = c.get_property(false, root, atom, AtomEnum::WINDOW, 0, 1).ok()?.reply().ok()?;
    let w = r.value32()?.next()?;
    (w != 0).then_some(w)
}

/// The window the picker opened over, so a password is typed only while it is back in front (M17, M22).
///
/// On X11 the active window is compared. Where AT-SPI reports focus, the app holding it must be the one from before
/// the picker opened, or still the picker's own (the target may not publish focus events); any other app that takes
/// focus in between gets nothing.
#[derive(Clone)]
pub struct Front {
    tracker: Tracker,
    before: Option<String>,
    picker: Arc<Mutex<Option<String>>>,
    x11: Option<u32>,
}

impl Front {
    pub fn capture(tracker: &Tracker, x11: bool) -> Self {
        Front { tracker: tracker.clone(), before: tracker.focused_app(), picker: Arc::default(), x11: if x11 { x11_active_window() } else { None } }
    }

    /// Note which app held focus as the picker closed (the picker itself, when AT-SPI follows it).
    pub fn picker_closing(&self) {
        *self.picker.lock().unwrap() = self.tracker.focused_app();
    }

    pub fn is_back(&self) -> bool {
        if let Some(w) = self.x11 {
            if x11_active_window() != Some(w) {
                return false;
            }
        }
        match self.tracker.focused_app() {
            Some(now) => self.before.as_deref() == Some(now.as_str()) || self.picker.lock().unwrap().as_deref() == Some(now.as_str()),
            None => true,
        }
    }

    /// Waits up to about a second and a half for the window to be back (after an unlock prompt, focus returns late).
    pub fn wait_back(&self) -> bool {
        for _ in 0..50 {
            if self.is_back() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        false
    }
}
