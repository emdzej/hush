//! The tray icon and its menu: recent clips, devices, pending approvals, pause/resume, quit.
//!
//! A tray menu is a static object, so it is rebuilt when what it shows changes (compared by a signature, so a
//! menu the user has open is not torn down by a refresh that changed nothing).

use hush_client::models::{ClipSummary, PendingJoin, Peer, Status};
use hush_win_core::display;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayAction {
    CopyClip(String),
    Approve(String),
    Deny(String),
    TogglePause,
    Quit,
}

#[derive(Default, Clone)]
pub struct Snapshot {
    pub status: Option<Status>,
    pub clips: Vec<ClipSummary>,
    pub peers: Vec<Peer>,
    pub pending: Vec<PendingJoin>,
    pub notice: Option<String>,
    pub now_ms: u64,
}

/// Set once the tray icon exists (the self-test reports it).
pub static TRAY_OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub struct Tray {
    icon: TrayIcon,
    signature: String,
}

fn icon_from_png(png_bytes: &[u8]) -> Result<Icon, String> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(png_bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; r.output_buffer_size().ok_or("bad icon")?];
    let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => buf[..info.buffer_size()].to_vec(),
        png::ColorType::Rgb => buf[..info.buffer_size()].chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        _ => return Err("unsupported icon format".into()),
    };
    Icon::from_rgba(rgba, info.width, info.height).map_err(|e| e.to_string())
}

fn signature(s: &Snapshot) -> String {
    let mut sig = String::new();
    if let Some(st) = &s.status {
        sig += &format!("{}|{}|{}|{}|{};", st.device_name, st.devices, st.connected, st.paused, st.initialized);
    }
    for c in &s.clips {
        sig += &format!("c{}:{}:{};", c.id, c.cached, c.online);
    }
    for p in &s.peers {
        sig += &format!("p{}:{};", p.key, p.connected);
    }
    for p in &s.pending {
        sig += &format!("j{}:{};", p.code, p.name);
    }
    sig += s.notice.as_deref().unwrap_or("");
    sig
}

impl Tray {
    pub fn new() -> Result<Self, String> {
        let icon = icon_from_png(include_bytes!("../assets/icon.png"))?;
        let icon = TrayIconBuilder::new().with_tooltip("Hush").with_icon(icon).build().map_err(|e| e.to_string())?;
        let mut t = Tray { icon, signature: String::new() };
        t.refresh(&Snapshot::default());
        t.signature.clear(); // force the first real snapshot to rebuild
        TRAY_OK.store(true, std::sync::atomic::Ordering::SeqCst);
        Ok(t)
    }

    pub fn refresh(&mut self, s: &Snapshot) {
        let sig = signature(s);
        if sig == self.signature {
            return;
        }
        self.signature = sig;
        let menu = Menu::new();
        let add = |m: &Menu, text: &str, id: &str, enabled: bool| {
            let _ = m.append(&MenuItem::with_id(id.to_owned(), text, enabled, None));
        };

        match &s.status {
            Some(st) if st.initialized => {
                add(&menu, &format!("Hush: {} ({} of {} devices connected)", st.device_name, st.connected + 1, st.devices.max(1)), "hdr", false);
            }
            Some(_) => add(&menu, "Hush: no identity yet (run `hush init` or `hush join`)", "hdr", false),
            None => add(&menu, "Hush: the background service is not running", "hdr", false),
        }
        if let Some(n) = &s.notice {
            add(&menu, &format!("Notice: {n}"), "notice", false);
        }
        let _ = menu.append(&PredefinedMenuItem::separator());

        if !s.pending.is_empty() {
            for p in &s.pending {
                add(&menu, &format!("Approve {} (code {})", p.name, p.code), &format!("approve:{}", p.code), true);
                add(&menu, &format!("Deny {}", p.name), &format!("deny:{}", p.code), true);
            }
            let _ = menu.append(&PredefinedMenuItem::separator());
        }

        let clips = Submenu::new("Recent clips (click to copy)", !s.clips.is_empty());
        for c in s.clips.iter().take(5) {
            let title: String = display::title(c).chars().take(60).collect();
            let _ = clips.append(&MenuItem::with_id(format!("clip:{}", c.id), format!("{title}  ({})", c.origin_name), true, None));
        }
        let _ = menu.append(&clips);

        let devices = Submenu::new("Devices", true);
        for p in &s.peers {
            let _ = devices.append(&MenuItem::new(format!("{}  {}", if p.connected { "connected:" } else { "offline:" }, p.name), false, None));
        }
        if s.peers.is_empty() {
            let _ = devices.append(&MenuItem::new("no other devices yet", false, None));
        }
        let _ = menu.append(&devices);
        let _ = menu.append(&PredefinedMenuItem::separator());

        let paused = s.status.as_ref().map(|st| st.paused).unwrap_or(false);
        add(&menu, if paused { "Resume recording copies" } else { "Pause recording copies" }, "pause", s.status.is_some());
        let _ = menu.append(&PredefinedMenuItem::separator());
        add(&menu, "Quit Hush", "quit", true);

        self.icon.set_menu(Some(Box::new(menu)));
        let tip = match &s.status {
            Some(st) if st.initialized => format!("Hush: {} connected", st.connected),
            Some(_) => "Hush: no identity".to_owned(),
            None => "Hush: service not running".to_owned(),
        };
        let _ = self.icon.set_tooltip(Some(tip));
    }
}

/// Menu clicks since the last call.
pub fn poll_actions() -> Vec<TrayAction> {
    let mut out = Vec::new();
    while let Ok(ev) = MenuEvent::receiver().try_recv() {
        let id = ev.id.0.as_str();
        if let Some(c) = id.strip_prefix("clip:") {
            out.push(TrayAction::CopyClip(c.to_owned()));
        } else if let Some(c) = id.strip_prefix("approve:") {
            out.push(TrayAction::Approve(c.to_owned()));
        } else if let Some(c) = id.strip_prefix("deny:") {
            out.push(TrayAction::Deny(c.to_owned()));
        } else if id == "pause" {
            out.push(TrayAction::TogglePause);
        } else if id == "quit" {
            out.push(TrayAction::Quit);
        }
    }
    out
}
