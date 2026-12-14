//! The management window's controller: first run (create / join / restore), then Clips, Passwords, Devices
//! and Settings. Lives on the UI thread; everything else reaches it through `on_ui`. What the screens do and
//! in which order is decided by `hush_win_core::flows` and `hush_win_core::manage` (pure, unit tested); this file
//! only connects them to the Slint window, the daemon, the clipboard and the file dialogs.

use hush_win_core::{i18n::tr, trf};
use crate::{autostart, clipboard, dialogs, ClipRowData, DeviceRowData, FieldData, FoundRowData, LoginRowData, MainWindow, PendingData, WordData};
use hush_client::models::{ClipSummary, Device, Discovered, EntrySummary, Peer, PendingJoin, Status};
use hush_client::{Client, EntryDto};
use hush_win_core::display::{self, ClipState};
use hush_win_core::flows::{JoinProgress, Onboarding, Screen};
use hush_win_core::manage::{self as logic, EntryForm};
use hush_win_core::phrase;
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::time::Duration;

/// The choices offered for how long, and how many, clips are kept (in the order of the drop-downs).
const KEEP_FOR_MS: [u64; 4] = [10 * 60_000, 3_600_000, 8 * 3_600_000, 24 * 3_600_000];
const KEEP_COUNT: [u32; 5] = [10, 25, 50, 100, 0];
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WDA_EXCLUDEFROMCAPTURE: u32 = 0x11;
const MAIN_SCREEN: i32 = 0;

/// What a pending "are you sure?" sheet will do when confirmed.
#[derive(Clone, Debug)]
enum Confirm {
    DeleteLogin { id: String },
    RemoveDevice { key: String, name: String },
    /// Approving a join, held by its code (not its row, which can move while the sheet is open: M19).
    Approve { code: String, name: String },
}

/// Everything one refresh of the window needs from the daemon.
#[derive(Default)]
struct Snapshot {
    status: Option<Result<Status, String>>,
    found: Vec<Discovered>,
    pending: Vec<PendingJoin>,
    peers: Vec<Peer>,
    devices: Vec<Device>,
    clips: Option<Vec<ClipSummary>>,
    entries: Option<Vec<EntrySummary>>,
}

pub struct Manage {
    pub win: MainWindow,
    client: Client,
    rt: tokio::runtime::Handle,
    onboarding: Onboarding,
    status: Option<Status>,
    own_key: String,
    found: Vec<logic::Candidate>,
    clips: Vec<ClipSummary>,
    shown_clips: Vec<ClipSummary>,
    logins: Vec<EntrySummary>,
    shown_logins: Vec<logic::LoginRow>,
    selected_login: Option<String>,
    revealed_login: Option<String>,
    /// Bumped whenever the shown login changes, so an old one-time-code ticker stops.
    otp_ticket: u64,
    /// `otp_ticket`, readable from the code task, so it stops when the login changes or goes (L18).
    otp_live: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pending: Vec<PendingJoin>,
    device_rows: Vec<logic::DeviceRow>,
    confirm: Option<Confirm>,
    editing: Option<String>,
    backup_to_import: Option<std::path::PathBuf>,
    export_to: Option<String>,
    generation: u64,
    capturable: bool,
    service_banner: bool,
    last_pending: Vec<String>,
    failed_hotkeys: Vec<String>,
    _timer: Timer,
}

thread_local! {
    static MANAGE: RefCell<Option<Manage>> = const { RefCell::new(None) };
}

pub fn install(m: Manage) {
    MANAGE.with(|s| *s.borrow_mut() = Some(m));
}

pub fn with<R>(f: impl FnOnce(&mut Manage) -> R) -> Option<R> {
    MANAGE.with(|s| s.borrow_mut().as_mut().map(f))
}

/// Run on the UI thread from anywhere.
pub fn on_ui(f: impl FnOnce(&mut Manage) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        with(f);
    });
}

/// Run on the UI thread and wait for the result (used by the self-test).
pub fn ui_call<R: Send + 'static>(f: impl FnOnce(&mut Manage) -> R + Send + 'static) -> Option<R> {
    let (tx, rx) = std::sync::mpsc::channel();
    slint::invoke_from_event_loop(move || {
        let _ = tx.send(with(f));
    })
    .ok()?;
    rx.recv_timeout(Duration::from_secs(20)).ok().flatten()
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn s(x: &str) -> SharedString {
    x.into()
}

/// How long a copied password stays on the clipboard (30 s; the self-test shortens it).
fn copy_clear_after() -> Duration {
    // Only test builds let the environment shorten (or turn off) clearing (L16).
    let secs = if cfg!(feature = "test-hooks") { std::env::var("HUSH_COPY_CLEAR_SECS").ok().and_then(|v| v.parse().ok()) } else { None };
    Duration::from_secs(secs.unwrap_or(30))
}

impl Manage {
    pub fn new(win: MainWindow, client: Client, rt: tokio::runtime::Handle, status: Option<Status>, capturable: bool, failed_hotkeys: Vec<String>) -> Self {
        let initialized = status.as_ref().map(|st| st.initialized).unwrap_or(false);
        let timer = Timer::default();
        timer.start(TimerMode::Repeated, Duration::from_secs(2), || on_ui(|m| m.poll()));
        let mut m = Manage {
            win,
            client,
            rt,
            onboarding: Onboarding::new(initialized),
            own_key: status.as_ref().map(|st| st.device_key.clone()).unwrap_or_default(),
            status,
            found: vec![],
            clips: vec![],
            shown_clips: vec![],
            logins: vec![],
            shown_logins: vec![],
            selected_login: None,
            revealed_login: None,
            otp_ticket: 0,
            otp_live: Default::default(),
            pending: vec![],
            device_rows: vec![],
            confirm: None,
            editing: None,
            backup_to_import: None,
            export_to: None,
            generation: 0,
            capturable,
            service_banner: false,
            last_pending: vec![],
            failed_hotkeys,
            _timer: timer,
        };
        m.wire();
        m.win.set_version(s(&format!("Hush for Windows {}", env!("CARGO_PKG_VERSION"))));
        m.win.set_hotkeys(s(&m.hotkeys_text()));
        m.win.set_autostart(autostart::is_enabled());
        m.sync_screen();
        m
    }

    fn hotkeys_text(&self) -> String {
        let mut t: Vec<String> = logic::HOTKEYS.iter().map(|(what, keys)| format!("{keys}    {}", tr(what))).collect();
        for k in &self.failed_hotkeys {
            t.push(trf!("{keys} is already used by another program and is off.", keys = k));
        }
        t.join("\n")
    }

    // ---- window ------------------------------------------------------------------------------

    pub fn hwnd(&self) -> Option<HWND> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let wh = self.win.window().window_handle();
        match wh.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
            _ => None,
        }
    }

    /// Show the window and bring it to the front (a tray click gives us the right to).
    pub fn open(&mut self) {
        let _ = self.win.show();
        if let Some(h) = self.hwnd() {
            unsafe {
                ShowWindow(h, SW_RESTORE);
                self.fit_on_screen(h);
                SetForegroundWindow(h);
            }
        }
        self.apply_capture();
        self.poll();
    }

    /// The designed size (1000x680) does not fit every screen (the CI runner's display was about 894x638, and
    /// small laptops at 150% are similar): keep the whole window, title bar included, on the work area.
    unsafe fn fit_on_screen(&self, h: HWND) {
        use hush_win_core::geometry::{fit_window, Rect, Size};
        use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
        let (mut wr, mut cr): (windows_sys::Win32::Foundation::RECT, windows_sys::Win32::Foundation::RECT) = (std::mem::zeroed(), std::mem::zeroed());
        if GetWindowRect(h, &mut wr) == 0 || GetClientRect(h, &mut cr) == 0 {
            return;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
            return;
        }
        let window = Rect::new(wr.left, wr.top, wr.right, wr.bottom);
        let work = Rect::new(info.rcWork.left, info.rcWork.top, info.rcWork.right, info.rcWork.bottom);
        // The Slint minimum (780x560 logical) plus the frame around the client area.
        let scale = self.win.window().scale_factor();
        let frame = (window.width() - (cr.right - cr.left), window.height() - (cr.bottom - cr.top));
        let min = Size { w: (780.0 * scale) as i32 + frame.0, h: (560.0 * scale) as i32 + frame.1 };
        let fitted = fit_window(window, work, (8.0 * scale) as i32, min);
        if fitted != window {
            SetWindowPos(h, std::ptr::null_mut(), fitted.left, fitted.top, fitted.width(), fitted.height(), SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    pub fn open_page(&mut self, page: i32) {
        if self.onboarding.is_done() {
            self.win.set_page(page);
        }
        self.open();
    }

    pub fn is_visible(&self) -> bool {
        self.win.window().is_visible()
    }

    /// The recovery words are on screen: keep the window out of screen capture and recordings meanwhile.
    fn apply_capture(&self) {
        if let Some(h) = self.hwnd() {
            // Kept out of screen capture and recordings while any secret is up: the recovery words, a revealed
            // password, a one-time code or a Wi-Fi QR (M18, L22).
            let shown = self.onboarding.is_secret_on_screen()
                || self.revealed_login.is_some()
                || self.win.get_detail_qr_shown()
                || self.win.get_detail_has_otp();
            let secret = shown && !self.capturable;
            unsafe { SetWindowDisplayAffinity(h, if secret { WDA_EXCLUDEFROMCAPTURE } else { 0 }) };
        }
    }

    pub fn display_affinity(&self) -> Option<u32> {
        let h = self.hwnd()?;
        let mut a = 0u32;
        (unsafe { GetWindowDisplayAffinity(h, &mut a) } != 0).then_some(a)
    }

    pub fn set_capturable(&mut self, on: bool) {
        self.capturable = on;
        self.apply_capture();
    }

    fn sync_screen(&mut self) {
        let (n, failed, failed_text, code) = match &self.onboarding.screen {
            Screen::Done => (MAIN_SCREEN, false, String::new(), String::new()),
            Screen::Welcome => (1, false, String::new(), String::new()),
            Screen::CreateIntro => (2, false, String::new(), String::new()),
            Screen::Phrase { .. } => (3, false, String::new(), String::new()),
            Screen::JoinChoose => (4, false, String::new(), String::new()),
            Screen::JoinWaiting { code, .. } => (5, false, String::new(), code.clone()),
            Screen::JoinFailed { reason } => (5, true, reason.clone(), String::new()),
            Screen::Restore => (6, false, String::new(), String::new()),
            Screen::RestoreDone => (7, false, String::new(), String::new()),
        };
        // Capture protection first: the words must never be drawn into a window that can be recorded.
        self.apply_capture();
        let w = &self.win;
        w.set_join_failed(failed);
        w.set_join_failed_text(s(&failed_text));
        w.set_join_code(s(&code));
        w.set_screen(n);
        if n == 0 {
            w.set_page(w.get_page());
        }
    }

    // ---- messages ----------------------------------------------------------------------------

    pub fn info(&mut self, text: impl AsRef<str>) {
        self.win.set_banner(s(text.as_ref()));
        self.win.set_banner_error(false);
    }

    pub fn error(&mut self, text: impl AsRef<str>) {
        self.win.set_banner(s(text.as_ref()));
        self.win.set_banner_error(true);
    }

    fn spawn<F, T>(&self, fut: F, done: impl FnOnce(&mut Manage, T) + Send + 'static)
    where
        F: std::future::Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        self.rt.spawn(async move {
            let r = fut.await;
            on_ui(move |m| done(m, r));
        });
    }

    // ---- polling -----------------------------------------------------------------------------

    pub fn poll(&mut self) {
        self.generation += 1;
        let gen = self.generation;
        let client = self.client.clone();
        let want_found = matches!(self.onboarding.screen, Screen::JoinChoose);
        let in_app = self.onboarding.is_done();
        let page = self.win.get_page();
        self.rt.spawn(async move {
            let mut snap = Snapshot::default();
            match client.status().await {
                Ok(st) => {
                    let initialized = st.initialized;
                    snap.status = Some(Ok(st));
                    if want_found {
                        snap.found = client.discovered().await.unwrap_or_default();
                    }
                    if in_app && initialized {
                        snap.pending = client.pending().await.unwrap_or_default();
                        snap.peers = client.peers().await.unwrap_or_default();
                        snap.devices = client.devices().await.unwrap_or_default();
                        if page == 0 {
                            snap.clips = client.clips(200).await.ok();
                        }
                        if page == 1 {
                            snap.entries = client.entries().await.ok();
                        }
                    }
                }
                Err(e) => snap.status = Some(Err(e.to_string())),
            }
            on_ui(move |m| m.apply(gen, snap));
        });
    }

    fn apply(&mut self, gen: u64, snap: Snapshot) {
        if gen != self.generation {
            return; // a newer refresh is on its way
        }
        match snap.status {
            Some(Err(e)) => {
                self.status = None;
                self.win.set_service_text(s("The Hush background service is not running."));
                if !self.service_banner {
                    self.service_banner = true;
                    self.error(trf!("Cannot reach the Hush background service ({error}). Is hushd running?", error = e));
                }
                return;
            }
            Some(Ok(st)) => {
                if self.service_banner {
                    self.service_banner = false;
                    self.win.set_banner(s(""));
                }
                self.own_key = st.device_key.clone();
                self.win.set_paused(st.paused);
                self.win.set_previews(st.previews);
                let keep_ms = if st.clip_keep_ms == 0 { KEEP_FOR_MS[3] } else { st.clip_keep_ms };
                self.win.set_keep_for_index(KEEP_FOR_MS.iter().position(|&v| v == keep_ms).map_or(-1, |i| i as i32));
                self.win.set_keep_count_index(KEEP_COUNT.iter().position(|&v| v == st.clip_keep_count).map_or(-1, |i| i as i32));
                self.win.set_service_text(s(&if st.initialized {
                    trf!("{device} · {connected} of {total} devices connected", device = st.device_name, connected = st.connected + 1, total = st.devices.max(1))
                } else {
                    trf!("{device} · no identity yet", device = st.device_name)
                }));
                // Someone ran `hush init` / joined from elsewhere while we were on a start screen.
                if st.initialized && matches!(self.onboarding.screen, Screen::Welcome | Screen::JoinChoose | Screen::JoinFailed { .. }) {
                    self.onboarding.screen = Screen::Done;
                    self.sync_screen();
                }
                if matches!(self.onboarding.screen, Screen::JoinWaiting { .. }) {
                    self.win.set_join_confirmed(st.join_confirmed);
                    match self.onboarding.join_poll(&st, now_ms()) {
                        JoinProgress::Joined => {
                            self.sync_screen();
                            self.info(tr("This device joined your network. Your passwords and clips will appear in a moment."));
                        }
                        JoinProgress::Failed(_) => self.sync_screen(),
                        JoinProgress::Waiting => {}
                    }
                }
                self.win.set_identity_name(s(st.identity_name.as_deref().unwrap_or("")));
                self.win.set_removal_conflict(st.removal_conflict);
                self.win.set_backup_dir(s(st.backup_dir.as_deref().unwrap_or(tr("Off"))));
                self.win.set_backup_last(s(&st.last_backup_ms.map(logic::date_ymd).unwrap_or_else(|| tr("None yet").to_owned())));
                self.status = Some(st);
            }
            None => {}
        }

        if matches!(self.onboarding.screen, Screen::JoinChoose) {
            self.found = logic::candidates(&snap.found, &self.own_key);
            let rows: Vec<FoundRowData> =
                self.found.iter().map(|c| FoundRowData { key: s(&c.key), name: s(&c.name), detail: s(&c.detail) }).collect();
            self.win.set_found(ModelRc::new(VecModel::from(rows)));
        }

        if self.onboarding.is_done() && self.status.as_ref().map(|st| st.initialized).unwrap_or(false) {
            self.pending = snap.pending;
            self.device_rows = logic::device_rows(&snap.devices, &snap.peers);
            if let Some(c) = snap.clips {
                self.clips = c;
            }
            if let Some(e) = snap.entries {
                self.logins = e;
            }
            self.render_all();
            // Tell the user a request arrived while they are looking at something else.
            let codes: Vec<String> = self.pending.iter().map(|p| p.code.clone()).collect();
            let fresh = codes.iter().any(|c| !self.last_pending.contains(c));
            if fresh && self.win.get_page() != 2 && self.is_visible() {
                self.info(tr("Another device wants to join. Open Devices to approve it."));
            }
            self.last_pending = codes;
        }
    }

    // ---- rendering ---------------------------------------------------------------------------

    fn render_all(&mut self) {
        self.render_clips();
        self.render_logins();
        self.render_devices();
    }

    fn render_clips(&mut self) {
        let q = self.win.get_clip_search().to_string();
        let rows = logic::clip_rows(&self.clips, &q, now_ms());
        self.shown_clips = display::filter_clips(&self.clips, &q);
        let data: Vec<ClipRowData> = rows
            .into_iter()
            .map(|r| ClipRowData { id: s(&r.id), title: s(&r.title), subtitle: s(&r.subtitle), badge: s(r.badge), state: s(r.state), dim: r.dim, pinned: r.pinned })
            .collect();
        self.win.set_clips(ModelRc::new(VecModel::from(data)));
        self.win.set_clips_empty(s(logic::clips_empty_text(self.clips.len(), &q)));
    }

    fn render_logins(&mut self) {
        let q = self.win.get_login_search().to_string();
        self.shown_logins = logic::login_rows(&self.logins, &q);
        let data: Vec<LoginRowData> = self.shown_logins.iter().map(|r| LoginRowData { id: s(&r.id), title: s(&r.title), subtitle: s(&r.subtitle), wifi: r.wifi }).collect();
        self.win.set_logins(ModelRc::new(VecModel::from(data)));
        self.win.set_logins_empty(s(logic::logins_empty_text(self.logins.len(), &q)));
        let idx = self.selected_login.as_ref().and_then(|id| self.shown_logins.iter().position(|r| &r.id == id));
        self.win.set_login_selected(idx.map(|i| i as i32).unwrap_or(-1));
        if idx.is_none() && self.selected_login.is_some() && self.logins.iter().all(|e| Some(&e.id) != self.selected_login.as_ref()) {
            self.selected_login = None; // it was deleted (here or on another device)
            self.revealed_login = None;
        }
    }

    fn render_devices(&mut self) {
        let rows: Vec<DeviceRowData> = self
            .device_rows
            .iter()
            .map(|d| DeviceRowData { key: s(&d.key), name: s(&d.name), detail: s(&d.detail), state: s(&d.state), this_device: d.this_device, online: d.online })
            .collect();
        self.win.set_devices(ModelRc::new(VecModel::from(rows)));
        let p: Vec<PendingData> = self.pending.iter().map(|p| PendingData { code: s(&p.code), name: s(&p.name), key: s(&p.key) }).collect();
        self.win.set_pending(ModelRc::new(VecModel::from(p)));
    }

    // ---- first run: create ---------------------------------------------------------------------

    fn start_create(&mut self) {
        self.onboarding.choose_create();
        self.sync_screen();
    }

    fn show_phrase(&mut self) {
        if self.onboarding.screen != Screen::CreateIntro || self.win.get_busy() {
            return;
        }
        self.win.set_busy(true);
        let c = self.client.clone();
        let name = self.win.get_identity_name_input().trim().to_owned();
        self.spawn(async move { c.init_named((!name.is_empty()).then_some(name.as_str())).await.map_err(|e| e.to_string()) }, |m, r| m.phrase_result(r));
    }

    fn phrase_result(&mut self, r: Result<String, String>) {
        self.win.set_busy(false);
        match r {
            Ok(p) => {
                let words = phrase::words(&p);
                drop(p);
                match self.onboarding.phrase_ready(words.clone()) {
                    Ok(()) => {
                        // Out of capture first, then draw.
                        self.apply_capture();
                        let model: Vec<WordData> = words.iter().enumerate().map(|(i, w)| WordData { n: s(&format!("{}", i + 1)), w: s(w) }).collect();
                        self.win.set_wrote_down(false);
                        self.win.set_words(ModelRc::new(VecModel::from(model)));
                        self.sync_screen();
                        self.poll();
                    }
                    Err(e) => self.error(e),
                }
            }
            Err(e) => self.error(trf!("Could not create the identity: {error}", error = e)),
        }
    }

    fn finish_create(&mut self) {
        self.onboarding.set_confirmed(self.win.get_wrote_down());
        match self.onboarding.finish_create() {
            Ok(()) => {
                // The words are gone from the window and from memory held by this controller.
                self.win.set_words(ModelRc::new(VecModel::from(Vec::<WordData>::new())));
                self.win.set_wrote_down(false);
                self.sync_screen();
                self.win.set_page(0);
                self.info(tr("Your identity is ready. Add your other devices from Devices, or import your passwords from Passwords."));
                self.poll();
            }
            Err(e) => self.error(e),
        }
    }

    // ---- first run: join -------------------------------------------------------------------------

    fn start_join(&mut self) {
        self.onboarding.choose_join();
        self.win.set_join_error(s(""));
        self.sync_screen();
        self.poll();
    }

    fn join_selected(&mut self, i: usize) {
        if let Some(c) = self.found.get(i).cloned() {
            // By key, so the daemon tries every address the device advertised (some interfaces are unreachable).
            self.request_join(c.key);
        }
    }

    fn join_address(&mut self, text: String) {
        match logic::parse_address(&text) {
            Ok(addr) => self.request_join(addr),
            Err(e) => self.win.set_join_error(s(e)),
        }
    }

    pub fn request_join(&mut self, target: String) {
        if self.win.get_busy() {
            return;
        }
        self.win.set_busy(true);
        self.win.set_join_error(s(""));
        let c = self.client.clone();
        self.spawn(async move { c.join(&target).await.map_err(|e| e.to_string()) }, |m, r| m.join_result(r));
    }

    fn join_result(&mut self, r: Result<String, String>) {
        self.win.set_busy(false);
        match r {
            Ok(code) => {
                self.onboarding.join_started(code, now_ms());
                self.sync_screen();
                self.poll();
            }
            Err(e) => self.win.set_join_error(s(&format!("Could not reach that device: {e}"))),
        }
    }

    // ---- first run: restore ---------------------------------------------------------------------

    fn restore_edited(&mut self, text: String) {
        let st = phrase::check(&text);
        self.win.set_restore_ok(st.is_valid());
        self.win.set_restore_status(s(&st.message()));
    }

    fn do_restore(&mut self) {
        let text = self.win.get_restore_text().to_string();
        if !phrase::check(&text).is_valid() || self.win.get_busy() {
            return;
        }
        self.win.set_busy(true);
        let c = self.client.clone();
        let normalized = phrase::normalize(&text);
        self.spawn(async move { c.restore(&normalized).await.map_err(|e| e.to_string()) }, |m, r| m.restore_result(r));
    }

    fn restore_result(&mut self, r: Result<(), String>) {
        self.win.set_busy(false);
        match r {
            Ok(()) => {
                self.win.set_restore_text(s(""));
                self.win.set_restore_ok(false);
                self.onboarding.restore_done();
                self.sync_screen();
            }
            Err(e) => self.error(trf!("Could not restore: {error}", error = e)),
        }
    }

    fn restore_finish(&mut self) {
        self.onboarding.finish_restore();
        self.sync_screen();
        self.poll();
    }

    fn restore_import_backup(&mut self) {
        self.restore_finish();
        self.win.set_page(1);
        self.import_backup();
    }

    // ---- shared navigation -----------------------------------------------------------------------

    fn go_back(&mut self) {
        self.onboarding.back();
        self.win.set_restore_text(s(""));
        self.win.set_join_error(s(""));
        self.sync_screen();
    }

    fn goto(&mut self, page: i32) {
        self.revealed_login = None;
        self.win.set_page(page);
        self.poll();
    }

    // ---- clips -----------------------------------------------------------------------------------

    fn clip_copy(&mut self, i: usize) {
        let Some(c) = self.shown_clips.get(i).cloned() else { return };
        if display::state(&c) == ClipState::DeviceOffline {
            return self.error(trf!("{device} is offline, so this clip cannot be fetched. Try again when it is back.", device = c.origin_name));
        }
        let client = self.client.clone();
        self.info(trf!("Fetching from {device}…", device = if c.origin_name.is_empty() { tr("your device") } else { &c.origin_name }));
        self.spawn(async move { client.clip_content(&c.id).await.map_err(|e| e.to_string()) }, |m, r| match r {
            // Marked so Win+V history and cloud clipboard skip it, like what the pickers paste.
            Ok(content) => match clipboard::write_clip(&content, true) {
                Ok(()) => m.info(tr("Copied to the clipboard.")),
                Err(e) => m.error(e),
            },
            Err(e) => m.error(e),
        });
    }

    fn clip_pin(&mut self, i: usize) {
        let Some(c) = self.shown_clips.get(i).cloned() else { return };
        let client = self.client.clone();
        self.spawn(async move { client.pin_clip(&c.id, !c.pinned).await.map_err(|e| e.to_string()) }, |m, r| {
            if let Err(e) = r {
                m.error(e);
            }
            m.poll();
        });
    }

    fn send_clipboard(&mut self) {
        let text = clipboard::read_text().filter(|t| !t.is_empty());
        let Some(text) = text else {
            return self.error(tr("The clipboard has no text to send. (Images and files: use Send file.)"));
        };
        let client = self.client.clone();
        self.spawn(async move { client.send_clip(text.as_bytes(), "text/plain", None, false).await.map_err(|e| e.to_string()) }, |m, r| match r {
            Ok(_) => {
                m.info(tr("Sent to your other devices."));
                m.poll();
            }
            Err(e) => m.error(e),
        });
    }

    fn send_file(&mut self) {
        let owner = self.hwnd();
        if let Some(p) = dialogs::open_file(owner, tr("Send a file to your other devices"), &[]) {
            self.send_file_path(p);
        }
    }

    /// The part of "Send file" after the dialog (the self-test calls this with a path).
    pub fn send_file_path(&mut self, path: std::path::PathBuf) {
        let client = self.client.clone();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
        self.spawn(
            async move {
                let md = tokio::fs::metadata(&path).await.map_err(|e| e.to_string())?;
                if md.len() > logic::MAX_FILE_BYTES {
                    return Err(trf!("{name} is larger than 100 MB.", name = name));
                }
                let bytes = tokio::fs::read(&path).await.map_err(|e| e.to_string())?;
                client.send_clip(&bytes, logic::mime_for_name(&name), Some(&name), false).await.map_err(|e| e.to_string())?;
                Ok(name)
            },
            |m, r: Result<String, String>| match r {
                Ok(n) => {
                    m.info(trf!("Sent {name}.", name = n));
                    m.poll();
                }
                Err(e) => m.error(e),
            },
        );
    }

    // ---- passwords -------------------------------------------------------------------------------

    fn login_select(&mut self, i: usize) {
        let Some(row) = self.shown_logins.get(i).cloned() else { return };
        self.selected_login = Some(row.id.clone());
        self.revealed_login = None;
        self.win.set_login_selected(i as i32);
        self.win.set_detail_revealed(false);
        self.win.set_detail_title(s(&row.title));
        self.win.set_detail_pass(s(&display::mask(10)));
        self.win.set_detail_url(s(""));
        self.win.set_detail_user(s(&row.subtitle));
        self.win.set_detail_notes(s(""));
        self.win.set_detail_has_otp(false);
        self.win.set_detail_wifi(row.wifi);
        self.win.set_detail_ssid(s(""));
        self.win.set_detail_qr(slint::Image::default());
        self.win.set_detail_qr_shown(false);
        self.win.set_detail_fields(ModelRc::new(VecModel::from(Vec::<FieldData>::new())));
        self.win.set_detail_login_rows(true);
        self.otp_ticket += 1;
        self.otp_live.store(self.otp_ticket, std::sync::atomic::Ordering::Relaxed);
        self.apply_capture();
        // The password comes along but is dropped at once: only what is not secret is kept for display.
        let client = self.client.clone();
        let id = row.id;
        self.spawn(async move { client.credential(&id).await.map_err(|e| e.to_string()) }, move |m, r| {
            if let Ok(cred) = r {
                if m.selected_login.as_deref() == Some(cred.id.as_str()) {
                    m.win.set_detail_title(s(&cred.title));
                    m.win.set_detail_url(s(&cred.url));
                    m.win.set_detail_user(s(&cred.username));
                    m.win.set_detail_notes(s(&cred.notes));
                    // Secret field values stay masked until revealed; plain ones are shown.
                    let rows: Vec<FieldData> = cred.fields.iter().map(|f| FieldData {
                        label: s(&f.label),
                        value: s(&if f.secret { display::mask(10) } else { f.value.clone() }),
                        secret: f.secret,
                        shown: false,
                    }).collect();
                    m.win.set_detail_login_rows(!(cred.username.is_empty() && cred.password.is_empty() && !cred.fields.is_empty()));
                    m.win.set_detail_fields(ModelRc::new(VecModel::from(rows)));
                    if !cred.otp.is_empty() { m.start_otp(cred.id.clone()); }
                    if let Some(w) = &cred.wifi {
                        m.win.set_detail_wifi(true);
                        m.win.set_detail_ssid(s(&w.ssid));
                        m.win.set_detail_wifi_security(s(logic::wifi_security_label(&w.security)));
                        m.win.set_detail_wifi_open(w.security == "none");
                        m.win.set_detail_wifi_hidden(w.hidden);
                    }
                }
            }
        });
    }

    /// The network's join QR code, drawn from the modules hushd computes, on request only (it encodes the password),
    /// and taken down again after a minute (M18).
    fn show_wifi_qr(&mut self) {
        let Some(id) = self.selected_login.clone() else { return };
        let client = self.client.clone();
        self.spawn(async move { client.vault_wifi(&id).await.map_err(|e| e.to_string()) }, |m, r| match r {
            Ok(share) if m.selected_login.as_deref() == Some(share.id.as_str()) => {
                let (side, px) = logic::qr_rgba(share.qr_size, &share.qr_modules, 6);
                let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&px, side as u32, side as u32);
                m.win.set_detail_qr(slint::Image::from_rgba8(buf));
                m.win.set_detail_qr_shown(true);
                m.apply_capture();
                let id = share.id.clone();
                m.rt.spawn(async move {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                    on_ui(move |m| {
                        if m.selected_login.as_deref() == Some(id.as_str()) && m.win.get_detail_qr_shown() {
                            m.win.set_detail_qr(slint::Image::default());
                            m.win.set_detail_qr_shown(false);
                            m.apply_capture();
                        }
                    });
                });
            }
            Ok(_) => {}
            Err(e) => m.error(e),
        });
    }

    fn detail_copy_ssid(&mut self) {
        let ssid = self.win.get_detail_ssid().to_string();
        match clipboard::set_text(&ssid) {
            Ok(()) => self.info(tr("Network name copied.")),
            Err(e) => self.error(e),
        }
    }

    /// Connect this PC through `netsh wlan` (a per-user profile, then connect).
    fn detail_wifi_join(&mut self) {
        let Some(id) = self.selected_login.clone() else { return };
        let client = self.client.clone();
        self.spawn(
            async move {
                let share = client.vault_wifi(&id).await.map_err(|e| e.to_string())?;
                let w = hush_client::WifiDto { ssid: share.ssid.clone(), security: share.security.clone(), hidden: share.hidden };
                let password = share.password.clone();
                tokio::task::spawn_blocking(move || hush_client::wifi::join(&w, &password)).await.map_err(|e| e.to_string())??;
                Ok::<String, String>(share.ssid)
            },
            |m, r| match r {
                Ok(ssid) => m.info(trf!("Joining {name}.", name = ssid)),
                Err(e) => m.error(e),
            },
        );
    }

    fn login_add_wifi(&mut self) {
        self.editing = None;
        self.clear_form();
        self.win.set_form_ssid(s(""));
        self.win.set_form_wifi_security(0);
        self.win.set_form_wifi_hidden(false);
        self.win.set_form_heading(s(tr("Add Wi-Fi network")));
        self.win.set_sheet_error(s(""));
        self.win.set_sheet(5);
    }

    fn wifi_form_save(&mut self) {
        let ssid = self.win.get_form_ssid().trim().to_owned();
        let security = logic::WIFI_SECURITY.get(self.win.get_form_wifi_security().max(0) as usize).copied().unwrap_or("wpa").to_owned();
        let password = if security == "none" { String::new() } else { self.win.get_form_pass().to_string() };
        if let Some(p) = logic::wifi_form_problem(&ssid, &security, &password) {
            return self.win.set_sheet_error(s(p));
        }
        let title = if self.editing.is_some() { self.win.get_form_title().trim().to_owned() } else { String::new() };
        let dto = EntryDto {
            title,
            url: String::new(),
            username: String::new(),
            password,
            notes: self.win.get_form_notes().to_string(),
            otp: String::new(),
            wifi: Some(hush_client::WifiDto { ssid, security, hidden: self.win.get_form_wifi_hidden() }),
            fields: None,
        };
        let editing = self.editing.clone();
        let client = self.client.clone();
        self.spawn(
            async move {
                match &editing {
                    Some(id) => client.vault_update(id, dto).await.map(|_| id.clone()),
                    None => client.vault_add(dto).await,
                }
                .map_err(|e| e.to_string())
            },
            |m, r| match r {
                Ok(id) => {
                    m.close_sheet();
                    m.selected_login = Some(id);
                    m.info(tr("Saved."));
                    m.poll();
                }
                Err(e) => m.win.set_sheet_error(s(&e)),
            },
        );
    }

    /// Save the networks Windows knows (`netsh wlan export profile key=clear`) that are not in the vault yet.
    fn wifi_import(&mut self) {
        let client = self.client.clone();
        let have: Vec<String> = self.logins.iter().filter(|e| e.wifi).map(|e| e.title.clone()).collect();
        self.spawn(
            async move {
                let saved = tokio::task::spawn_blocking(|| hush_client::wifi::saved(None)).await.map_err(|e| e.to_string())??;
                let mut added = 0usize;
                for n in saved {
                    if have.contains(&n.wifi.ssid) {
                        continue;
                    }
                    let dto = EntryDto { title: String::new(), url: String::new(), username: String::new(), password: n.password, notes: String::new(), otp: String::new(), wifi: Some(n.wifi), fields: None };
                    if client.vault_add(dto).await.is_ok() {
                        added += 1;
                    }
                }
                Ok::<usize, String>(added)
            },
            |m, r| match r {
                Ok(0) => m.info(tr("No new Wi-Fi networks to import.")),
                Ok(n) => { m.info(trf!("Imported {count} Wi-Fi networks.", count = n)); m.poll(); }
                Err(e) => m.error(e),
            },
        );
    }

    /// Show the login's one-time code and count it down; fetch the next one when it runs out.
    fn start_otp(&mut self, id: String) {
        self.otp_ticket += 1;
        self.otp_live.store(self.otp_ticket, std::sync::atomic::Ordering::Relaxed);
        let ticket = self.otp_ticket;
        let client = self.client.clone();
        let live = self.otp_live.clone();
        self.rt.spawn(async move {
            let current = || live.load(std::sync::atomic::Ordering::Relaxed) == ticket;
            let mut failures = 0;
            loop {
                if !current() { return; }
                let c = match client.vault_code(&id).await {
                    Ok(c) => { failures = 0; c }
                    Err(_) => {
                        // The login was deleted or its code removed: stop after a few tries rather than forever.
                        failures += 1;
                        if failures >= 3 { return; }
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        continue;
                    }
                };
                let mut left = c.remaining;
                let code = display_code(&c.code);
                let period = c.period;
                while left > 0 {
                    let (code, alive) = (code.clone(), std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)));
                    let a = alive.clone();
                    on_ui(move |m| {
                        if m.otp_ticket != ticket { a.store(false, std::sync::atomic::Ordering::Relaxed); return; }
                        if !m.win.get_detail_has_otp() {
                            m.win.set_detail_has_otp(true);
                            m.apply_capture();
                        }
                        m.win.set_detail_otp_code(s(&code));
                        m.win.set_detail_otp_left(left as i32);
                        m.win.set_detail_otp_period(period as i32);
                    });
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    if !alive.load(std::sync::atomic::Ordering::Relaxed) { return; }
                    left -= 1;
                }
            }
        });
    }

    fn rename_identity(&mut self) {
        let name = self.win.get_rename_input().trim().to_owned();
        if name.is_empty() { return; }
        let client = self.client.clone();
        let n = name.clone();
        self.spawn(async move { client.set_identity_name(&n).await.map_err(|e| e.to_string()) }, move |m, r| match r {
            Ok(()) => { m.win.set_rename_input(s("")); m.win.set_identity_name(s(&name)); m.info(trf!("Identity renamed to {name}.", name = name)); }
            Err(e) => m.error(e),
        });
    }

    fn detail_copy_code(&mut self) {
        let Some(id) = self.selected_login.clone() else { return };
        let client = self.client.clone();
        self.spawn(
            async move {
                let c = client.vault_code(&id).await.map_err(|e| e.to_string())?;
                crate::clipboard::copy_secret_via(&client, &c.code, copy_clear_after()).await
            },
            |m, r| match r {
                Ok(()) => m.info(trf!("Code copied. It is removed from the clipboard in {seconds} seconds.", seconds = copy_clear_after().as_secs())),
                Err(e) => m.error(e),
            },
        );
    }

    fn detail_reveal(&mut self) {
        let Some(id) = self.selected_login.clone() else { return };
        if self.revealed_login.is_some() {
            self.revealed_login = None;
            self.win.set_detail_revealed(false);
            self.win.set_detail_pass(s(&display::mask(10)));
            self.apply_capture();
            return;
        }
        let client = self.client.clone();
        self.spawn(async move { client.credential(&id).await.map_err(|e| e.to_string()) }, |m, r| match r {
            Ok(cred) if m.selected_login.as_deref() == Some(cred.id.as_str()) => {
                m.revealed_login = Some(cred.id.clone());
                m.apply_capture(); // before the password is drawn
                m.win.set_detail_pass(s(&cred.password));
                m.win.set_detail_revealed(true);
                // Hide it again after 10 s, like the picker does.
                let id = cred.id.clone();
                m.rt.spawn(async move {
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    on_ui(move |m| {
                        if m.revealed_login.as_deref() == Some(id.as_str()) {
                            m.revealed_login = None;
                            m.win.set_detail_revealed(false);
                            m.win.set_detail_pass(s(&display::mask(10)));
                            m.apply_capture();
                        }
                    });
                });
            }
            Ok(_) => {}
            Err(e) => m.error(e),
        });
    }

    fn detail_copy_pass(&mut self) {
        let Some(id) = self.selected_login.clone() else { return };
        let client = self.client.clone();
        self.spawn(
            async move {
                let cred = client.credential(&id).await.map_err(|e| e.to_string())?;
                crate::clipboard::copy_secret_via(&client, &cred.password, copy_clear_after()).await
            },
            |m, r| match r {
                Ok(()) => m.info(trf!("Password copied. It is removed from the clipboard in {seconds} seconds.", seconds = copy_clear_after().as_secs())),
                Err(e) => m.error(e),
            },
        );
    }

    fn detail_copy_user(&mut self) {
        let user = self.win.get_detail_user().to_string();
        match clipboard::set_text(&user) {
            Ok(()) => self.info(tr("Username copied.")),
            Err(e) => self.error(e),
        }
    }

    /// Show (fetched now) or mask a secret field in the detail pane.
    fn detail_field_reveal(&mut self, i: usize) {
        let Some(id) = self.selected_login.clone() else { return };
        let rows = self.win.get_detail_fields();
        let Some(mut row) = rows.row_data(i) else { return };
        if row.shown {
            row.value = s(&display::mask(10));
            row.shown = false;
            rows.set_row_data(i, row);
            return self.apply_capture();
        }
        let client = self.client.clone();
        self.spawn(async move { client.credential(&id).await.map_err(|e| e.to_string()) }, move |m, r| match r {
            Ok(cred) if m.selected_login.as_deref() == Some(cred.id.as_str()) => {
                let rows = m.win.get_detail_fields();
                if let (Some(mut row), Some(f)) = (rows.row_data(i), cred.fields.get(i)) {
                    m.revealed_login = Some(cred.id.clone());
                    m.apply_capture(); // before the value is drawn
                    row.value = s(&f.value);
                    row.shown = true;
                    rows.set_row_data(i, row);
                }
            }
            Ok(_) => {}
            Err(e) => m.error(e),
        });
    }

    /// Copy a field, fetched now; a secret one is cleared from the clipboard like a password.
    fn detail_field_copy(&mut self, i: usize) {
        let Some(id) = self.selected_login.clone() else { return };
        let client = self.client.clone();
        self.spawn(
            async move {
                let cred = client.credential(&id).await.map_err(|e| e.to_string())?;
                let f = cred.fields.get(i).ok_or_else(|| tr("This entry changed; open it again").to_string())?;
                if f.secret {
                    crate::clipboard::copy_secret_via(&client, &f.value, copy_clear_after()).await.map(|_| true)
                } else {
                    clipboard::set_text(&f.value).map(|_| false)
                }
            },
            |m, r| match r {
                Ok(true) => m.info(trf!("Copied. It is removed from the clipboard in {seconds} seconds.", seconds = copy_clear_after().as_secs())),
                Ok(false) => m.info(tr("Copied.")),
                Err(e) => m.error(e),
            },
        );
    }

    /// Kind buttons of a new entry: suggested fields swap in only while nothing has been typed into them.
    fn form_kind_set(&mut self, kind: i32) {
        self.win.set_form_kind(kind);
        let rows = self.win.get_form_fields();
        if (0..rows.row_count()).all(|i| rows.row_data(i).is_none_or(|f| f.value.is_empty())) {
            let preset: Vec<FieldData> = match kind {
                1 => vec![
                    FieldData { label: s(tr("Access key ID")), value: s(""), secret: false, shown: false },
                    FieldData { label: s(tr("Secret access key")), value: s(""), secret: true, shown: false },
                ],
                2 => vec![FieldData { label: s(""), value: s(""), secret: true, shown: false }],
                _ => vec![],
            };
            self.win.set_form_fields(ModelRc::new(VecModel::from(preset)));
        }
        if kind != 0 {
            for set in [MainWindow::set_form_user, MainWindow::set_form_pass, MainWindow::set_form_otp] {
                set(&self.win, s(""));
            }
        }
    }

    fn form_fields_edit(&mut self, f: impl FnOnce(&mut Vec<FieldData>)) {
        let rows = self.win.get_form_fields();
        let mut v: Vec<FieldData> = (0..rows.row_count()).filter_map(|i| rows.row_data(i)).collect();
        f(&mut v);
        self.win.set_form_fields(ModelRc::new(VecModel::from(v)));
    }

    fn login_add(&mut self) {
        self.editing = None;
        self.clear_form();
        self.win.set_form_new(true);
        self.win.set_form_heading(s(tr("Add login")));
        self.win.set_sheet_error(s(""));
        self.win.set_sheet(1);
    }

    fn detail_edit(&mut self) {
        let Some(id) = self.selected_login.clone() else { return };
        let client = self.client.clone();
        self.spawn(async move { client.credential(&id).await.map_err(|e| e.to_string()) }, |m, r| match r {
            Ok(cred) if cred.wifi.is_some() => {
                let w = cred.wifi.clone().unwrap_or_default();
                m.clear_form();
                m.editing = Some(cred.id.clone());
                m.win.set_form_title(s(&cred.title));
                m.win.set_form_ssid(s(&w.ssid));
                m.win.set_form_wifi_security(logic::wifi_security_index(&w.security));
                m.win.set_form_wifi_hidden(w.hidden);
                m.win.set_form_pass(s(&cred.password));
                m.win.set_form_notes(s(&cred.notes));
                m.win.set_form_heading(s(tr("Edit Wi-Fi network")));
                m.win.set_sheet_error(s(""));
                m.win.set_sheet(5);
            }
            Ok(cred) => {
                m.editing = Some(cred.id.clone());
                m.win.set_form_title(s(&cred.title));
                m.win.set_form_url(s(&cred.url));
                m.win.set_form_user(s(&cred.username));
                m.win.set_form_pass(s(&cred.password));
                m.win.set_form_notes(s(&cred.notes));
                m.win.set_form_otp(s(&cred.otp));
                m.win.set_form_show_pass(false);
                m.win.set_form_new(false);
                // A key or other credential with only fields: no username, password or code rows.
                m.win.set_form_kind(if cred.username.is_empty() && cred.password.is_empty() && cred.otp.is_empty() && !cred.fields.is_empty() { 2 } else { 0 });
                let rows: Vec<FieldData> = cred.fields.iter().map(|f| FieldData { label: s(&f.label), value: s(&f.value), secret: f.secret, shown: false }).collect();
                m.win.set_form_fields(ModelRc::new(VecModel::from(rows)));
                m.win.set_form_heading(s(tr("Edit login")));
                m.win.set_sheet_error(s(""));
                m.win.set_sheet(1);
            }
            Err(e) => m.error(e),
        });
    }

    fn clear_form(&mut self) {
        for set in [MainWindow::set_form_title, MainWindow::set_form_url, MainWindow::set_form_user, MainWindow::set_form_pass, MainWindow::set_form_notes, MainWindow::set_form_otp] {
            set(&self.win, s(""));
        }
        self.win.set_form_show_pass(false);
        self.win.set_form_kind(0);
        // Wipes typed values: the old model goes away with its strings.
        self.win.set_form_fields(ModelRc::new(VecModel::from(Vec::<FieldData>::new())));
    }

    fn form_save(&mut self) {
        let form = EntryForm {
            title: self.win.get_form_title().to_string(),
            url: self.win.get_form_url().to_string(),
            username: self.win.get_form_user().to_string(),
            password: self.win.get_form_pass().to_string(),
            notes: self.win.get_form_notes().to_string(),
            fields: {
                let rows = self.win.get_form_fields();
                (0..rows.row_count())
                    .filter_map(|i| rows.row_data(i))
                    .map(|f| hush_client::FieldDto { label: f.label.trim().to_owned(), value: f.value.to_string(), secret: f.secret })
                    .filter(|f| !(f.label.is_empty() && f.value.is_empty()))
                    .collect()
            },
        };
        if let Err(e) = form.validate() {
            return self.win.set_sheet_error(s(e));
        }
        let dto = EntryDto { title: form.title.trim().to_owned(), url: form.url.trim().to_owned(), username: form.username.clone(), password: form.password.clone(), notes: form.notes.clone(), otp: self.win.get_form_otp().trim().to_owned(), wifi: None, fields: Some(form.fields.clone()) };
        let editing = self.editing.clone();
        let client = self.client.clone();
        self.spawn(
            async move {
                match &editing {
                    Some(id) => client.vault_update(id, dto).await.map(|_| id.clone()),
                    None => client.vault_add(dto).await,
                }
                .map_err(|e| e.to_string())
            },
            |m, r| match r {
                Ok(id) => {
                    m.close_sheet();
                    m.selected_login = Some(id);
                    m.info(tr("Saved."));
                    m.poll();
                }
                Err(e) => m.win.set_sheet_error(s(&e)),
            },
        );
    }

    fn detail_delete(&mut self) {
        let Some(id) = self.selected_login.clone() else { return };
        let title = self.win.get_detail_title().to_string();
        self.confirm = Some(Confirm::DeleteLogin { id });
        self.win.set_confirm_title(s(&trf!("Delete {title}?", title = title)));
        self.win.set_confirm_text(s(tr("This removes the login from all your devices. It cannot be undone, unless you have a backup.")));
        self.win.set_confirm_button(s(tr("Delete")));
        self.win.set_sheet(2);
    }

    /// `i` indexes the device list as shown (this device first); this device itself cannot be removed.
    fn remove_device_row(&mut self, i: usize) {
        if let Some(d) = self.device_rows.get(i).cloned() {
            if !d.this_device {
                self.confirm_remove(d.key, d.name);
            }
        }
    }

    fn confirm_remove(&mut self, key: String, name: String) {
        self.win.set_confirm_title(s(&format!("Remove {name}?")));
        self.win.set_confirm_text(s(&logic::removal_text(&name)));
        // Two devices removed each other: only a removal the recovery words sign settles it (H1).
        let conflict = self.status.as_ref().map(|st| st.removal_conflict).unwrap_or(false);
        self.win.set_confirm_needs_phrase(conflict);
        self.win.set_confirm_phrase(s(""));
        self.win.set_confirm_button(s("Remove device"));
        self.confirm = Some(Confirm::RemoveDevice { key, name });
        self.win.set_sheet(2);
    }

    fn confirm_sheet(&mut self) {
        let Some(c) = self.confirm.take() else { return };
        let client = self.client.clone();
        match c {
            Confirm::DeleteLogin { id } => {
                self.spawn(async move { client.vault_remove(&id).await.map_err(|e| e.to_string()) }, |m, r| {
                    m.close_sheet();
                    match r {
                        Ok(()) => {
                            m.selected_login = None;
                            m.revealed_login = None;
                            m.info(tr("Deleted."));
                        }
                        Err(e) => m.error(e),
                    }
                    m.poll();
                });
            }
            Confirm::Approve { code, name } => {
                self.spawn(async move { client.approve(&code).await.map_err(|e| e.to_string()) }, move |m, r| {
                    m.close_sheet();
                    match r {
                        Ok(()) => m.info(trf!("{name} was added to your network.", name = name)),
                        Err(e) => m.error(e),
                    }
                    m.poll();
                });
            }
            Confirm::RemoveDevice { key, name } => {
                let phrase = self.win.get_confirm_phrase().split_whitespace().collect::<Vec<_>>().join(" ");
                if self.win.get_confirm_needs_phrase() {
                    if phrase.split(' ').count() != 24 {
                        self.confirm = Some(Confirm::RemoveDevice { key, name });
                        return self.win.set_sheet_error(s(tr("Type all 24 recovery words.")));
                    }
                    self.win.set_confirm_phrase(s(""));
                    self.spawn(async move { client.remove_device_with_phrase(&key, &phrase).await.map_err(|e| e.to_string()) }, move |m, r| {
                        m.close_sheet();
                        match r {
                            Ok(()) => m.info(trf!("{name} was removed.", name = name)),
                            Err(e) => m.error(e),
                        }
                        m.poll();
                    });
                    return;
                }
                self.spawn(async move { client.remove_device(&key).await.map_err(|e| e.to_string()) }, move |m, r| {
                    m.close_sheet();
                    match r {
                        Ok(()) => m.info(trf!("{name} was removed.", name = name)),
                        Err(e) => m.error(e),
                    }
                    m.poll();
                });
            }
        }
    }

    fn close_sheet(&mut self) {
        self.win.set_confirm_needs_phrase(false);
        self.win.set_confirm_phrase(s(""));
        self.win.set_sheet(0);
        self.confirm = None;
        self.editing = None;
        self.clear_form();
        self.win.set_sheet_error(s(""));
        self.win.set_export_pass1(s(""));
        self.win.set_export_pass2(s(""));
        self.win.set_backup_pass(s(""));
        self.backup_to_import = None;
        self.export_to = None;
    }

    // ---- import and export ------------------------------------------------------------------------

    fn import_csv(&mut self) {
        let owner = self.hwnd();
        if let Some(p) = dialogs::open_file(owner, tr("Import passwords from a CSV file"), &[(tr("CSV files"), "*.csv")]) {
            self.import_csv_path(p);
        }
    }

    pub fn import_csv_path(&mut self, path: std::path::PathBuf) {
        let client = self.client.clone();
        let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.spawn(
            async move {
                let bytes = tokio::fs::read(&path).await.map_err(|e| e.to_string())?;
                client.import_csv(&bytes).await.map_err(|e| e.to_string())
            },
            move |m, r| match r {
                Ok(n) => {
                    m.info(logic::csv_reminder(n, &file));
                    m.poll();
                }
                Err(e) => m.error(trf!("Could not import: {error}", error = e)),
            },
        );
    }

    fn export_backup(&mut self) {
        self.close_sheet();
        self.win.set_sheet(3);
    }

    fn export_run(&mut self) {
        let (a, b) = (self.win.get_export_pass1().to_string(), self.win.get_export_pass2().to_string());
        if let Err(e) = logic::backup_passphrase(&a, &b) {
            return self.win.set_sheet_error(s(e));
        }
        let owner = self.hwnd();
        let name = logic::backup_file_name(&logic::date_ymd(now_ms()));
        if let Some(p) = dialogs::save_file(owner, tr("Save the encrypted backup"), &[(tr("Hush backups"), "*.hush")], &name, "hush") {
            self.export_to_path(p, a);
        }
    }

    /// The part of "Export backup" after the dialog (the self-test calls this with a path).
    pub fn export_to_path(&mut self, path: std::path::PathBuf, passphrase: String) {
        let client = self.client.clone();
        let shown = path.display().to_string();
        self.spawn(
            async move {
                let bytes = client.export_backup(&passphrase).await.map_err(|e| e.to_string())?;
                // Owner-only, like the recovery phrase (L16).
                tokio::task::spawn_blocking(move || hush_client::winsec::write_private(&path, &bytes)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
            },
            move |m, r| match r {
                Ok(()) => {
                    m.close_sheet();
                    m.info(trf!("Backup saved to {path}. Keep it, and your 24 recovery words, somewhere safe.", path = shown));
                }
                Err(e) => m.win.set_sheet_error(s(&e)),
            },
        );
    }

    /// Write a backup now, into the backup folder (H3).
    fn backup_now(&mut self) {
        let client = self.client.clone();
        self.spawn(async move { client.backup_now(None).await.map_err(|e| e.to_string()) }, |m, r| match r {
            Ok(path) => {
                m.info(trf!("Backed up to {path}.", path = path));
                m.poll();
            }
            Err(e) => m.error(e),
        });
    }

    fn import_backup(&mut self) {
        let owner = self.hwnd();
        if let Some(p) = dialogs::open_file(owner, tr("Import a Hush backup"), &[(tr("Hush backups"), "*.hush;*.hushbackup")]) {
            self.open_backup_sheet(p);
        }
    }

    pub fn open_backup_sheet(&mut self, path: std::path::PathBuf) {
        self.close_sheet();
        self.win.set_backup_file(s(&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        // A daily backup (opened with the recovery words) or an export (with its passphrase), told apart by its start.
        let daily = std::fs::File::open(&path).ok().and_then(|mut f| {
            let mut head = [0u8; 8];
            std::io::Read::read_exact(&mut f, &mut head).ok().map(|_| &head == b"HUSHBK01")
        });
        self.win.set_backup_is_phrase(daily.unwrap_or(false));
        self.backup_to_import = Some(path);
        self.win.set_sheet(4);
    }

    fn backup_run(&mut self) {
        let Some(path) = self.backup_to_import.clone() else { return };
        let pass = self.win.get_backup_pass().to_string();
        if pass.is_empty() {
            return self.win.set_sheet_error(s("Enter the backup's passphrase."));
        }
        let client = self.client.clone();
        if self.win.get_backup_is_phrase() {
            let phrase = pass.split_whitespace().collect::<Vec<_>>().join(" ");
            if phrase.split(' ').count() != 24 {
                return self.win.set_sheet_error(s(tr("Type all 24 recovery words.")));
            }
            self.win.set_backup_pass(s(""));
            return self.spawn(
                async move {
                    let bytes = tokio::fs::read(&path).await.map_err(|e| e.to_string())?;
                    client.restore_backup(&phrase, &bytes).await.map_err(|e| e.to_string())
                },
                |m, r| match r {
                    Ok(n) => {
                        m.close_sheet();
                        m.info(trf!("Restored {n} logins from the backup.", n = n));
                        m.poll();
                    }
                    Err(e) => m.win.set_sheet_error(s(&e)),
                },
            );
        }
        self.spawn(
            async move {
                let bytes = tokio::fs::read(&path).await.map_err(|e| e.to_string())?;
                client.import_backup(&bytes, &pass).await.map_err(|e| e.to_string())
            },
            |m, r| match r {
                Ok(n) => {
                    m.close_sheet();
                    m.info(trf!("Imported {n} logins from the backup.", n = n));
                    m.poll();
                }
                Err(e) => m.win.set_sheet_error(s(&e)),
            },
        );
    }

    // ---- devices ---------------------------------------------------------------------------------

    /// Approve asks first, repeating the name and the code, and then acts on that code (M14, M19).
    fn approve(&mut self, i: usize) {
        let Some(p) = self.pending.get(i).cloned() else { return };
        self.win.set_confirm_title(s(&trf!("Approve “{name}”?", name = p.name)));
        self.win.set_confirm_text(s(&trf!(
            "Approve only if “{name}” shows exactly {code}. Approving gives it every password and clip.",
            name = p.name,
            code = p.code
        )));
        self.win.set_confirm_button(s(tr("Approve")));
        self.confirm = Some(Confirm::Approve { code: p.code, name: p.name });
        self.win.set_sheet(2);
    }

    /// On this (joining) device: the other device shows the same code, or not.
    fn join_confirm(&mut self, same: bool) {
        let client = self.client.clone();
        self.spawn(async move { client.join_confirm(same).await.map_err(|e| e.to_string()) }, move |m, r| {
            match r {
                Ok(()) if same => m.win.set_join_confirmed(true),
                Ok(()) => m.info(tr("Join cancelled. If a code appeared that you did not expect, another device may be posing as yours.")),
                Err(e) => m.error(e),
            }
            m.poll();
        });
    }

    fn deny(&mut self, i: usize) {
        let Some(p) = self.pending.get(i).cloned() else { return };
        let client = self.client.clone();
        self.spawn(async move { client.deny(&p.code).await.map_err(|e| e.to_string()).map(|_| p.name) }, |m, r| {
            match r {
                Ok(name) => m.info(trf!("Denied {name}.", name = name)),
                Err(e) => m.error(e),
            }
            m.poll();
        });
    }

    // ---- settings --------------------------------------------------------------------------------

    fn pause_toggled(&mut self, paused: bool) {
        let client = self.client.clone();
        self.spawn(async move { client.set_paused(paused).await.map_err(|e| e.to_string()) }, |m, r| {
            if let Err(e) = r {
                m.error(e);
            }
            m.poll();
        });
    }

    fn keep_changed(&mut self, for_index: i32, count_index: i32) {
        let (Some(&ms), Some(&count)) = (KEEP_FOR_MS.get(for_index.max(0) as usize), KEEP_COUNT.get(count_index.max(0) as usize)) else { return };
        if for_index < 0 || count_index < 0 {
            return;
        }
        let client = self.client.clone();
        self.spawn(async move { client.set_clip_keep(ms, count).await.map_err(|e| e.to_string()) }, |m, r| {
            if let Err(e) = r {
                m.error(e);
            }
            m.poll();
        });
    }

    fn previews_toggled(&mut self, on: bool) {
        let client = self.client.clone();
        self.spawn(async move { client.set_previews(on).await.map_err(|e| e.to_string()) }, |m, r| {
            if let Err(e) = r {
                m.error(e);
            }
            m.poll();
        });
    }

    fn autostart_toggled(&mut self, on: bool) {
        match autostart::set(on) {
            Ok(()) => self.info(tr(if on { "Hush will start when you sign in." } else { "Hush will no longer start when you sign in." })),
            Err(e) => {
                self.win.set_autostart(autostart::is_enabled());
                self.error(e);
            }
        }
    }

    // ---- wiring ------------------------------------------------------------------------------------

    fn wire(&mut self) {
        let w = &self.win;
        w.on_dismiss_banner(|| on_ui(|m| m.win.set_banner(s(""))));
        w.on_goto(|p| on_ui(move |m| m.goto(p)));
        w.on_start_create(|| on_ui(|m| m.start_create()));
        w.on_start_join(|| on_ui(|m| m.start_join()));
        w.on_start_restore(|| {
            on_ui(|m| {
                m.onboarding.choose_restore();
                m.restore_edited(String::new());
                m.sync_screen();
            })
        });
        w.on_back(|| on_ui(|m| m.go_back()));
        w.on_show_phrase(|| on_ui(|m| m.show_phrase()));
        w.on_finish_create(|| on_ui(|m| m.finish_create()));
        w.on_join_selected(|i| on_ui(move |m| m.join_selected(i.max(0) as usize)));
        w.on_join_address(|t| {
            let t = t.to_string();
            on_ui(move |m| m.join_address(t))
        });
        w.on_cancel_join(|| {
            on_ui(|m| {
                m.onboarding.cancel_join();
                m.sync_screen();
            })
        });
        w.on_try_again(|| {
            on_ui(|m| {
                m.onboarding.try_join_again();
                m.sync_screen();
            })
        });
        w.on_restore_edited(|t| {
            let t = t.to_string();
            on_ui(move |m| m.restore_edited(t))
        });
        w.on_do_restore(|| on_ui(|m| m.do_restore()));
        w.on_restore_import_backup(|| on_ui(|m| m.restore_import_backup()));
        w.on_restore_finish(|| on_ui(|m| m.restore_finish()));

        w.on_clip_search_edited(|_| on_ui(|m| m.render_clips()));
        w.on_send_clipboard(|| on_ui(|m| m.send_clipboard()));
        w.on_send_file(|| on_ui(|m| m.send_file()));
        w.on_clip_copy(|i| on_ui(move |m| m.clip_copy(i.max(0) as usize)));
        w.on_clip_pin(|i| on_ui(move |m| m.clip_pin(i.max(0) as usize)));

        w.on_login_search_edited(|_| on_ui(|m| m.render_logins()));
        w.on_login_select(|i| on_ui(move |m| m.login_select(i.max(0) as usize)));
        w.on_login_add(|| on_ui(|m| m.login_add()));
        w.on_login_add_wifi(|| on_ui(|m| m.login_add_wifi()));
        w.on_wifi_form_save(|| on_ui(|m| m.wifi_form_save()));
        w.on_wifi_import(|| on_ui(|m| m.wifi_import()));
        w.on_detail_copy_ssid(|| on_ui(|m| m.detail_copy_ssid()));
        w.on_detail_wifi_join(|| on_ui(|m| m.detail_wifi_join()));
        w.on_import_csv(|| on_ui(|m| m.import_csv()));
        w.on_export_backup(|| on_ui(|m| m.export_backup()));
        w.on_import_backup(|| on_ui(|m| m.import_backup()));
        w.on_restore_backup(|| on_ui(|m| m.import_backup()));
        w.on_backup_now(|| on_ui(|m| m.backup_now()));
        w.on_detail_reveal(|| on_ui(|m| m.detail_reveal()));
        w.on_detail_show_qr(|| on_ui(|m| m.show_wifi_qr()));
        w.on_detail_copy_pass(|| on_ui(|m| m.detail_copy_pass()));
        w.on_detail_copy_user(|| on_ui(|m| m.detail_copy_user()));
        w.on_detail_copy_code(|| on_ui(|m| m.detail_copy_code()));
        w.on_rename_identity(|| on_ui(|m| m.rename_identity()));
        w.on_detail_edit(|| on_ui(|m| m.detail_edit()));
        w.on_detail_delete(|| on_ui(|m| m.detail_delete()));
        w.on_detail_field_reveal(|i| on_ui(move |m| m.detail_field_reveal(i.max(0) as usize)));
        w.on_detail_field_copy(|i| on_ui(move |m| m.detail_field_copy(i.max(0) as usize)));
        w.on_form_kind_set(|k| on_ui(move |m| m.form_kind_set(k)));
        w.on_form_field_add(|| on_ui(|m| m.form_fields_edit(|v| v.push(FieldData { label: s(""), value: s(""), secret: true, shown: false }))));
        w.on_form_field_remove(|i| on_ui(move |m| m.form_fields_edit(|v| if (i.max(0) as usize) < v.len() { v.remove(i.max(0) as usize); })));

        w.on_cancel_sheet(|| on_ui(|m| m.close_sheet()));
        w.on_form_save(|| on_ui(|m| m.form_save()));
        w.on_confirm_sheet(|| on_ui(|m| m.confirm_sheet()));
        w.on_export_run(|| on_ui(|m| m.export_run()));
        w.on_backup_run(|| on_ui(|m| m.backup_run()));

        w.on_approve(|i| on_ui(move |m| m.approve(i.max(0) as usize)));
        w.on_deny(|i| on_ui(move |m| m.deny(i.max(0) as usize)));
        w.on_join_confirm(|b| on_ui(move |m| m.join_confirm(b)));
        w.on_remove_device(|i| on_ui(move |m| m.remove_device_row(i.max(0) as usize)));

        w.on_pause_toggled(|b| on_ui(move |m| m.pause_toggled(b)));
        w.on_previews_toggled(|b| on_ui(move |m| m.previews_toggled(b)));
        w.on_keep_changed(|f, c| on_ui(move |m| m.keep_changed(f, c)));
        w.on_autostart_toggled(|b| on_ui(move |m| m.autostart_toggled(b)));
    }

    // ---- hooks for the self-test ---------------------------------------------------------------------
    //
    // The self-test drives the same methods the buttons call (and, for a few controls, real pointer events
    // through Slint's hit-testing), then reads state back. Nothing here is used in normal operation.

    pub fn t_start_create(&mut self) {
        self.start_create()
    }
    pub fn t_start_join(&mut self) {
        self.start_join()
    }
    pub fn t_start_restore(&mut self) {
        self.onboarding.choose_restore();
        self.restore_edited(String::new());
        self.sync_screen();
    }
    pub fn t_show_phrase(&mut self) {
        self.show_phrase()
    }
    pub fn t_finish_create(&mut self) {
        self.finish_create()
    }
    pub fn t_set_wrote_down(&mut self, yes: bool) {
        self.win.set_wrote_down(yes)
    }
    pub fn t_restore_type(&mut self, text: &str) {
        self.win.set_restore_text(s(text));
        self.restore_edited(text.to_owned());
    }
    pub fn t_do_restore(&mut self) {
        self.do_restore()
    }
    pub fn t_restore_finish(&mut self) {
        self.restore_finish()
    }
    pub fn t_join_confirm(&mut self, same: bool) {
        self.join_confirm(same)
    }

    pub fn t_join_address(&mut self, text: &str) {
        self.win.set_manual_address(s(text));
        self.join_address(text.to_owned())
    }
    pub fn t_poll(&mut self) {
        self.poll()
    }
    pub fn t_goto(&mut self, page: i32) {
        self.goto(page)
    }
    pub fn t_search_logins(&mut self, q: &str) {
        self.win.set_login_search(s(q));
        self.render_logins();
    }
    pub fn t_select_login_titled(&mut self, title: &str) -> bool {
        match self.shown_logins.iter().position(|r| r.title == title) {
            Some(i) => {
                self.login_select(i);
                true
            }
            None => false,
        }
    }
    pub fn t_show_qr(&mut self) {
        self.show_wifi_qr()
    }
    pub fn t_reveal(&mut self) {
        self.detail_reveal()
    }
    pub fn t_copy_pass(&mut self) {
        self.detail_copy_pass()
    }
    pub fn t_login_add(&mut self) {
        self.login_add()
    }
    pub fn t_detail_edit(&mut self) {
        self.detail_edit()
    }
    pub fn t_form(&mut self, title: &str, url: &str, user: &str, pass: &str, notes: &str) {
        self.win.set_form_title(s(title));
        self.win.set_form_url(s(url));
        self.win.set_form_user(s(user));
        self.win.set_form_pass(s(pass));
        self.win.set_form_notes(s(notes));
    }
    pub fn t_login_add_wifi(&mut self) {
        self.login_add_wifi();
    }
    pub fn t_wifi_form(&mut self, ssid: &str, security: i32, pass: &str, hidden: bool) {
        self.win.set_form_ssid(s(ssid));
        self.win.set_form_wifi_security(security);
        self.win.set_form_pass(s(pass));
        self.win.set_form_wifi_hidden(hidden);
    }
    pub fn t_wifi_form_save(&mut self) {
        self.wifi_form_save();
    }
    pub fn t_form_save(&mut self) {
        self.form_save()
    }
    pub fn t_detail_delete(&mut self) {
        self.detail_delete()
    }
    pub fn t_confirm(&mut self) {
        self.confirm_sheet()
    }
    pub fn t_cancel_sheet(&mut self) {
        self.close_sheet()
    }
    pub fn t_import_csv(&mut self, p: std::path::PathBuf) {
        self.import_csv_path(p)
    }
    pub fn t_export_open(&mut self) {
        self.export_backup()
    }
    pub fn t_export_passphrases(&mut self, a: &str, b: &str) {
        self.win.set_export_pass1(s(a));
        self.win.set_export_pass2(s(b));
    }
    pub fn t_export_validate(&mut self) -> Result<(), &'static str> {
        logic::backup_passphrase(&self.win.get_export_pass1(), &self.win.get_export_pass2())
    }
    pub fn t_export_to(&mut self, p: std::path::PathBuf, pass: &str) {
        self.export_to_path(p, pass.to_owned())
    }
    pub fn t_backup_open(&mut self, p: std::path::PathBuf, pass: &str) {
        self.open_backup_sheet(p);
        self.win.set_backup_pass(s(pass));
    }
    pub fn t_backup_run(&mut self) {
        self.backup_run()
    }
    pub fn t_approve_first(&mut self) {
        self.approve(0)
    }
    pub fn t_deny_first(&mut self) {
        self.deny(0)
    }
    pub fn t_remove_device_named(&mut self, name: &str) -> bool {
        match self.device_rows.iter().position(|d| d.name == name && !d.this_device) {
            Some(i) => {
                self.remove_device_row(i);
                true
            }
            None => false,
        }
    }
    pub fn t_pause(&mut self, on: bool) {
        self.win.set_paused(on);
        self.pause_toggled(on)
    }
    pub fn t_autostart(&mut self, on: bool) {
        self.win.set_autostart(on);
        self.autostart_toggled(on)
    }
    pub fn t_set_client(&mut self, c: Client) {
        self.client = c;
        self.generation += 1;
        self.status = None;
    }
    pub fn t_send_file(&mut self, p: std::path::PathBuf) {
        self.send_file_path(p)
    }
    pub fn t_send_clipboard(&mut self) {
        self.send_clipboard()
    }
    /// Copy the first listed clip whose title contains `needle`, as the Copy button does.
    pub fn t_copy_clip_containing(&mut self, needle: &str) -> bool {
        match self.shown_clips.iter().position(|c| display::title(c).contains(needle)) {
            Some(i) => {
                self.clip_copy(i);
                true
            }
            None => false,
        }
    }
    pub fn t_pin_clip_containing(&mut self, needle: &str) -> bool {
        match self.shown_clips.iter().position(|c| display::title(c).contains(needle)) {
            Some(i) => {
                self.clip_pin(i);
                true
            }
            None => false,
        }
    }
    /// Start over for a different daemon: as if the window had just been opened on a device with (or without)
    /// an identity.
    pub fn t_reset_onboarding(&mut self, initialized: bool) {
        self.onboarding = Onboarding::new(initialized);
        self.win.set_banner(s(""));
        self.win.set_sheet(0);
        self.win.set_join_error(s(""));
        self.win.set_busy(false);
        self.selected_login = None;
        self.revealed_login = None;
        self.clips.clear();
        self.logins.clear();
        self.sync_screen();
        self.poll();
    }
    pub fn t_clear_banner(&mut self) {
        self.win.set_banner(s(""));
    }

    /// A pointer click at window coordinates, through Slint's own hit-testing (move, press, release).
    pub fn t_click(&self, x: f32, y: f32) {
        use slint::platform::{PointerEventButton, WindowEvent};
        let position = slint::LogicalPosition::new(x, y);
        let w = self.win.window();
        w.dispatch_event(WindowEvent::PointerMoved { position });
        w.dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
        w.dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
    }

    pub fn t_targets(&self) -> Targets {
        let w = &self.win;
        Targets {
            create: (w.get_t_create_x(), w.get_t_create_y()),
            wrote: (w.get_t_wrote_x(), w.get_t_wrote_y()),
            cont: (w.get_t_continue_x(), w.get_t_continue_y()),
            approve: (w.get_t_approve_x(), w.get_t_approve_y()),
        }
    }

    /// Whether the whole window is on its monitor's work area, with both rectangles.
    pub fn t_on_screen(&self) -> (bool, String) {
        use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
        let Some(h) = self.hwnd() else { return (false, "no window".into()) };
        unsafe {
            let mut wr: windows_sys::Win32::Foundation::RECT = std::mem::zeroed();
            GetWindowRect(h, &mut wr);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info);
            let w = info.rcWork;
            let ok = wr.left >= w.left && wr.top >= w.top && wr.right <= w.right && wr.bottom <= w.bottom;
            (ok, format!("window ({},{})-({},{}), work area ({},{})-({},{})", wr.left, wr.top, wr.right, wr.bottom, w.left, w.top, w.right, w.bottom))
        }
    }

    /// (Slint's window size in physical px, its scale factor, the native client area in px).
    pub fn t_sizes(&self) -> ((u32, u32), f32, (i32, i32)) {
        let s = self.win.window().size();
        let mut rc: windows_sys::Win32::Foundation::RECT = unsafe { std::mem::zeroed() };
        if let Some(h) = self.hwnd() {
            unsafe { GetClientRect(h, &mut rc) };
        }
        ((s.width, s.height), self.win.window().scale_factor(), (rc.right - rc.left, rc.bottom - rc.top))
    }

    /// What the window currently shows. Passwords appear only masked (or revealed, when asked for).
    pub fn t_state(&self) -> UiState {
        let w = &self.win;
        UiState {
            screen: w.get_screen(),
            page: w.get_page(),
            sheet: w.get_sheet(),
            banner: w.get_banner().to_string(),
            banner_error: w.get_banner_error(),
            words: w.get_words().iter().map(|x| x.w.to_string()).collect(),
            wrote_down: w.get_wrote_down(),
            found: w.get_found().iter().map(|f| f.name.to_string()).collect(),
            join_code: w.get_join_code().to_string(),
            join_failed: w.get_join_failed(),
            join_confirmed: w.get_join_confirmed(),
            restore_status: w.get_restore_status().to_string(),
            restore_ok: w.get_restore_ok(),
            clips: w.get_clips().iter().map(|c| format!("{} | {} | {}", c.title, c.state, c.badge)).collect(),
            logins: w.get_logins().iter().map(|l| l.title.to_string()).collect(),
            detail_title: w.get_detail_title().to_string(),
            detail_user: w.get_detail_user().to_string(),
            detail_pass_revealed: w.get_detail_revealed(),
            detail_pass: w.get_detail_pass().to_string(),
            detail_wifi: w.get_detail_wifi(),
            detail_ssid: w.get_detail_ssid().to_string(),
            detail_qr_px: w.get_detail_qr().size().width,
            devices: w.get_devices().iter().map(|d| format!("{} | {}", d.name, d.state)).collect(),
            pending: w.get_pending().iter().map(|p| format!("{} | {}", p.name, p.code)).collect(),
            sheet_error: w.get_sheet_error().to_string(),
            confirm_text: w.get_confirm_text().to_string(),
            paused: w.get_paused(),
            autostart: w.get_autostart(),
            service_text: w.get_service_text().to_string(),
            hotkeys: w.get_hotkeys().to_string(),
            display_affinity: self.display_affinity(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Targets {
    pub create: (f32, f32),
    pub wrote: (f32, f32),
    pub cont: (f32, f32),
    pub approve: (f32, f32),
}

#[derive(Debug, Clone)]
pub struct UiState {
    pub screen: i32,
    pub page: i32,
    pub sheet: i32,
    pub banner: String,
    pub banner_error: bool,
    pub words: Vec<String>,
    pub wrote_down: bool,
    pub found: Vec<String>,
    pub join_code: String,
    pub join_failed: bool,
    pub join_confirmed: bool,
    pub restore_status: String,
    pub restore_ok: bool,
    pub clips: Vec<String>,
    pub logins: Vec<String>,
    pub detail_title: String,
    pub detail_user: String,
    pub detail_pass_revealed: bool,
    pub detail_pass: String,
    pub detail_wifi: bool,
    pub detail_ssid: String,
    /// Width of the shown QR code image, 0 when there is none.
    pub detail_qr_px: u32,
    pub devices: Vec<String>,
    pub pending: Vec<String>,
    pub sheet_error: String,
    pub confirm_text: String,
    pub paused: bool,
    pub autostart: bool,
    pub service_text: String,
    pub hotkeys: String,
    pub display_affinity: Option<u32>,
}

/// "123 456": easier to read and type.
fn display_code(c: &str) -> String {
    if c.len() >= 6 { let h = c.len() / 2; format!("{} {}", &c[..h], &c[h..]) } else { c.to_owned() }
}
