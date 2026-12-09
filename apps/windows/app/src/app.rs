//! The popup controller: owns the Slint window and the popup state, reacts to hotkeys and keys, and carries
//! out the choices (paste a clip, type a login). Lives on the UI thread; everything else reaches it through
//! `slint::invoke_from_event_loop`.

use hush_win_core::trf;
use crate::input::{Hotkey, InputEvent, InputThread};
use crate::{capture, clipboard, typing, util, Picker, RowData};
use hush_client::models::ClipContent;
use hush_client::Client;
use hush_win_core::display::{self, context, ClipState};
use hush_win_core::geometry::{monitor_for, place, resolve_anchor, scaled, Anchor, Point, Rect, Size};
use hush_win_core::keys::{Action, Choose, Key, Mods, Mode};
use hush_win_core::model::{Icon, PopupModel, Target};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The popup as designed, in logical pixels (at 100% scale). Same as the macOS panel.
pub const LOGICAL: Size = Size { w: 520, h: 378 };
const GAP: i32 = 6;
const WDA_EXCLUDEFROMCAPTURE: u32 = 0x11;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;

/// What other threads (the self-test, the tray) may look at.
#[derive(Default)]
pub struct Shared {
    pub hwnd: AtomicUsize,
    pub visible: AtomicBool,
    pub capturable: AtomicBool,
    pub placement: Mutex<Option<Placement>>,
    pub rows: Mutex<Vec<String>>,
    pub mode_is_passwords: AtomicBool,
    pub chip: Mutex<Option<String>>,
    pub notice: Mutex<Option<String>>,
    pub opened: AtomicUsize,
    /// Index of the highlighted row within the whole (filtered) list.
    pub selected: AtomicUsize,
    pub query: Mutex<String>,
    /// Right-hand text of each visible row (masked or revealed passwords).
    pub trailing: Mutex<Vec<String>>,
}

#[derive(Clone, Debug)]
pub struct Placement {
    pub anchor: Option<Anchor>,
    pub origin: Point,
    pub size: Size,
    pub front: util::Front,
}

pub struct Controller {
    picker: Picker,
    model: PopupModel,
    input: Arc<InputThread>,
    client: Client,
    rt: tokio::runtime::Handle,
    pub shared: Arc<Shared>,
    front: util::Front,
    /// Bumped on every open so a slow reply for an earlier popup cannot overwrite a newer one.
    generation: u64,
}

thread_local! {
    static CTRL: RefCell<Option<Controller>> = const { RefCell::new(None) };
}

pub fn install(c: Controller) {
    CTRL.with(|s| *s.borrow_mut() = Some(c));
}

pub fn with<R>(f: impl FnOnce(&mut Controller) -> R) -> Option<R> {
    CTRL.with(|s| s.borrow_mut().as_mut().map(f))
}

/// Run on the UI thread from anywhere.
pub fn on_ui(f: impl FnOnce(&mut Controller) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        with(f);
    });
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn system_dark() -> bool {
    use windows_sys::Win32::System::Registry::*;
    unsafe {
        let mut v: u32 = 1;
        let mut len = 4u32;
        let key = util::wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let name = util::wide("AppsUseLightTheme");
        let r = RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut v as *mut u32 as _, &mut len);
        r == 0 && v == 0
    }
}

/// How long a copied password stays on the clipboard (30 s; the self-test shortens it).
fn copy_clear_after() -> Duration {
    // Only test builds let the environment shorten (or turn off) clearing (L16).
    let secs = if cfg!(feature = "test-hooks") { std::env::var("HUSH_COPY_CLEAR_SECS").ok().and_then(|v| v.parse().ok()) } else { None };
    Duration::from_secs(secs.unwrap_or(30))
}

fn badge(icon: Icon) -> &'static str {
    match icon {
        Icon::Text => "TXT",
        Icon::Image => "IMG",
        Icon::File => "FILE",
        Icon::Key => "KEY",
    }
}

impl Controller {
    pub fn new(picker: Picker, input: Arc<InputThread>, client: Client, rt: tokio::runtime::Handle, capturable: bool) -> Self {
        let shared = Arc::new(Shared::default());
        shared.capturable.store(capturable, Ordering::SeqCst);
        Controller { picker, model: PopupModel::new(), input, client, rt, shared, front: Default::default(), generation: 0 }
    }

    pub fn picker(&self) -> &Picker {
        &self.picker
    }

    fn hwnd(&self) -> HWND {
        self.shared.hwnd.load(Ordering::SeqCst) as HWND
    }

    // ---- window setup ----------------------------------------------------------------------

    /// Called once the native window exists: make it a tool window that never activates, keep it out of
    /// screen capture, hide it, and hand focus back to whoever had it (creating the window activated it).
    pub fn prepare_window(&mut self, hwnd: HWND, previous_foreground: HWND) {
        self.shared.hwnd.store(hwnd as usize, Ordering::SeqCst);
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let ex = (ex | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as isize) & !(WS_EX_APPWINDOW as isize);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            let round: u32 = 2; // DWMWCP_ROUND; best effort (Windows 11)
            DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const u32 as _, 4);
            self.apply_capture_protection();
            ShowWindow(hwnd, SW_HIDE);
            if !previous_foreground.is_null() && util::foreground() != previous_foreground {
                SetForegroundWindow(previous_foreground);
            }
        }
    }

    /// Exclude the popup from screen capture and recording, unless a debug flag asked for screenshots.
    pub fn apply_capture_protection(&self) {
        let hwnd = self.hwnd();
        if hwnd.is_null() {
            return;
        }
        let affinity = if self.shared.capturable.load(Ordering::SeqCst) { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE };
        unsafe { SetWindowDisplayAffinity(hwnd, affinity) };
    }

    // ---- showing and hiding -------------------------------------------------------------------

    pub fn is_visible(&self) -> bool {
        self.shared.visible.load(Ordering::SeqCst)
    }

    pub fn toggle(&mut self, mode: Mode) {
        if self.is_visible() {
            let same = self.model.mode == mode;
            self.hide();
            if same {
                return;
            }
        }
        self.present(mode);
    }

    pub fn present(&mut self, mode: Mode) {
        let hwnd = self.hwnd();
        if hwnd.is_null() {
            return; // the window is not ready yet
        }
        // Look at the window the user is typing in BEFORE showing anything: we never take focus, so this is
        // still the foreground window afterwards, but its caret is only meaningful until we draw on top of it.
        let front = util::inspect_front();
        let monitors = util::monitors();
        let works: Vec<Rect> = monitors.iter().map(|m| m.work).collect();
        let anchor = resolve_anchor(front.caret, front.element, util::pointer(), front.window);
        let (origin, size) = match anchor {
            Some(a) => {
                let mon = monitor_for(&a.rect, &works);
                let dpi = mon.and_then(|r| monitors.iter().find(|m| m.work == r)).map(|m| m.dpi).unwrap_or(96);
                let size = scaled(LOGICAL, dpi);
                (place(&a, size, &works, GAP), size)
            }
            None => (Point { x: 100, y: 100 }, LOGICAL),
        };

        self.generation += 1;
        self.front = front.clone();
        self.model.reset(mode, now_ms());
        self.picker.set_dark(system_dark());
        self.sync_ui();

        unsafe {
            SetWindowPos(hwnd, HWND_TOPMOST, origin.x, origin.y, size.w, size.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        self.picker.window().request_redraw();
        self.input.set_hook(true);
        crate::input::install_thread_hook(); // for keys that go to our own windows (see input.rs)
        self.shared.visible.store(true, Ordering::SeqCst);
        self.shared.opened.fetch_add(1, Ordering::SeqCst);
        self.shared.mode_is_passwords.store(mode == Mode::Passwords, Ordering::SeqCst);
        *self.shared.placement.lock().unwrap() = Some(Placement { anchor, origin, size, front });
        self.load(mode);
    }

    /// Test aid: remove and reinstall the keyboard hook (to tell a hook Windows dropped from one never called).
    pub fn t_reinstall_hook(&self) {
        self.input.set_hook(false);
        self.input.set_hook(true);
    }

    pub fn hide(&mut self) {
        let hwnd = self.hwnd();
        self.input.set_hook(false);
        crate::input::uninstall_thread_hook();
        self.shared.visible.store(false, Ordering::SeqCst);
        if !hwnd.is_null() {
            unsafe { ShowWindow(hwnd, SW_HIDE) };
        }
        self.model.revealed.clear();
        self.generation += 1;
    }

    fn load(&mut self, mode: Mode) {
        let (client, gen) = (self.client.clone(), self.generation);
        let terms = context::terms(self.front.app.as_deref(), self.front.title.as_deref());
        self.rt.spawn(async move {
            match mode {
                Mode::Clips => {
                    let r = client.clips(50).await;
                    on_ui(move |c| c.loaded(gen, r.map(Loaded::Clips).map_err(|e| e.to_string())));
                }
                Mode::Passwords => {
                    let r = client.entries().await;
                    on_ui(move |c| c.loaded(gen, r.map(|e| Loaded::Entries(e, terms)).map_err(|e| e.to_string())));
                }
            }
        });
    }

    fn loaded(&mut self, gen: u64, r: Result<Loaded, String>) {
        if gen != self.generation || !self.is_visible() {
            return; // an earlier popup's reply
        }
        match r {
            Ok(Loaded::Clips(v)) => {
                self.model.now_ms = now_ms();
                self.model.set_clips(v)
            }
            Ok(Loaded::Entries(v, terms)) => self.model.set_entries(v, &terms),
            Err(e) => {
                self.model.loading = false;
                self.model.message = Some(e);
            }
        }
        self.sync_ui();
    }

    // ---- input -------------------------------------------------------------------------------------

    pub fn on_input(&mut self, ev: InputEvent) {
        match ev {
            InputEvent::Hotkey(Hotkey::ClipsPicker) => self.toggle(Mode::Clips),
            InputEvent::Hotkey(Hotkey::Passwords) => self.toggle(Mode::Passwords),
            InputEvent::Hotkey(Hotkey::PasteNewest) => self.paste_newest_remote(),
            InputEvent::Key(key, mods) => {
                crate::input::HANDLED.fetch_add(1, Ordering::Relaxed);
                if self.is_visible() {
                    self.on_key(key, mods);
                }
            }
        }
    }

    fn on_key(&mut self, key: Key, mods: Mods) {
        let action = self.model.decide(key, mods);
        match self.model.apply(action) {
            None => self.sync_ui(),
            Some(Action::Close) => self.hide(),
            Some(Action::Choose(kind)) => self.choose(kind),
            Some(Action::Pin) => self.pin(),
            Some(Action::Reveal) => self.reveal(),
            Some(_) => {}
        }
    }

    pub fn on_row_clicked(&mut self, index_in_window: usize) {
        let first = self.model.first;
        self.model.selected = first + index_in_window;
        self.choose(Choose::Primary);
    }

    // ---- choosing ----------------------------------------------------------------------------------

    fn notice(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        *self.shared.notice.lock().unwrap() = Some(msg.clone());
        if self.is_visible() {
            self.model.message = Some(msg);
            self.sync_ui();
        }
    }

    fn choose(&mut self, kind: Choose) {
        match self.model.selected_target() {
            Some(Target::Clip(c)) => self.choose_clip(c),
            Some(Target::Entry(e)) => self.choose_entry(e.id, kind),
            Some(Target::Field(e, pick)) => self.choose_field(e.id, pick, kind == Choose::Copy),
            None => {}
        }
    }

    fn choose_clip(&mut self, c: hush_client::models::ClipSummary) {
        if display::state(&c) == ClipState::DeviceOffline {
            return self.notice(trf!("{device} is offline, so this clip cannot be fetched", device = c.origin_name));
        }
        if !c.cached {
            self.model.message = Some(trf!("Fetching from {device}…", device = c.origin_name));
            self.sync_ui();
        }
        let client = self.client.clone();
        self.rt.spawn(async move {
            match client.clip_content(&c.id).await {
                Ok(content) => on_ui(move |ctl| ctl.hide_then_paste(content)),
                Err(e) => on_ui(move |ctl| ctl.notice(e.to_string())),
            }
        });
    }

    fn hide_then_paste(&mut self, content: ClipContent) {
        self.hide();
        self.rt.spawn_blocking(move || {
            std::thread::sleep(Duration::from_millis(60)); // let the previous window settle
            if let Err(e) = paste_clip_blocking(&content) {
                on_ui(move |ctl| ctl.notice(e));
            }
        });
    }

    fn choose_entry(&mut self, id: String, kind: Choose) {
        let client = self.client.clone();
        if kind == Choose::Code {
            // Computed by hushd now; typed like a password, never put on the clipboard.
            self.rt.spawn(async move {
                match client.vault_code(&id).await {
                    Ok(c) => on_ui(move |ctl| {
                        ctl.hide();
                        let front = ctl.front.hwnd;
                        ctl.rt.spawn_blocking(move || {
                            if back_in_front(front) {
                                typing::type_text(&c.code);
                            } else {
                                window_changed();
                            }
                        });
                    }),
                    Err(e) => on_ui(move |ctl| ctl.notice(e.to_string())),
                }
            });
            return;
        }
        // The password is fetched now, at the moment of choosing, never when listing.
        self.rt.spawn(async move {
            match client.credential(&id).await {
                Ok(cred) => on_ui(move |ctl| ctl.hide_then_type(cred, kind)),
                Err(e) => on_ui(move |ctl| ctl.notice(e.to_string())),
            }
        });
    }

    /// One row of a login's field list: fetched now, then typed into the window the picker opened over, or copied
    /// (cleared after 30 s like a password).
    fn choose_field(&mut self, id: String, pick: hush_win_core::model::Pick, copy: bool) {
        let client = self.client.clone();
        self.rt.spawn(async move {
            let cred = match client.credential(&id).await {
                Ok(c) => c,
                Err(e) => return on_ui(move |ctl| ctl.notice(e.to_string())),
            };
            let value = match pick {
                hush_win_core::model::Pick::Username => cred.username.clone(),
                hush_win_core::model::Pick::Password => cred.password.clone(),
                hush_win_core::model::Pick::Field(i) => match cred.fields.get(i) {
                    Some(f) => f.value.clone(),
                    None => return on_ui(|ctl| ctl.notice(hush_win_core::i18n::tr("This entry changed; open it again"))),
                },
            };
            drop(cred);
            on_ui(move |ctl| {
                ctl.hide();
                if copy {
                    let client = ctl.client.clone();
                    ctl.rt.spawn(async move {
                        if let Err(e) = clipboard::copy_secret_via(&client, &value, copy_clear_after()).await {
                            on_ui(move |ctl| ctl.notice(e));
                        }
                    });
                    return;
                }
                let front = ctl.front.hwnd;
                ctl.rt.spawn_blocking(move || {
                    if back_in_front(front) {
                        typing::type_text(&value);
                    } else {
                        window_changed();
                    }
                });
            });
        });
    }

    fn hide_then_type(&mut self, cred: hush_client::models::Credential, kind: Choose) {
        self.hide();
        if matches!(kind, Choose::Copy) {
            let client = self.client.clone();
            self.rt.spawn(async move {
                if let Err(e) = clipboard::copy_secret_via(&client, &cred.password, copy_clear_after()).await {
                    on_ui(move |ctl| ctl.notice(e));
                }
            });
            return;
        }
        let front = self.front.hwnd;
        self.rt.spawn_blocking(move || {
            // Typed only into the window the picker opened over, checked again before every part (M17).
            if !back_in_front(front) {
                return window_changed();
            }
            match kind {
                Choose::Copy => {}
                Choose::UserOnly => typing::type_text(&cred.username),
                Choose::UserThenPass => {
                    typing::type_text(&cred.username);
                    std::thread::sleep(Duration::from_millis(60));
                    if !still_in_front(front) {
                        return window_changed();
                    }
                    typing::tap(windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_TAB);
                    std::thread::sleep(Duration::from_millis(80));
                    if !still_in_front(front) {
                        return window_changed();
                    }
                    typing::type_text(&cred.password);
                }
                Choose::Primary => typing::type_text(&cred.password),
                Choose::Code => {} // handled in choose_entry: the code, not the credential
            }
            // `cred` drops here: its strings are not kept anywhere else.
        });
    }

    fn pin(&mut self) {
        if let Some(Target::Clip(c)) = self.model.selected_target() {
            let client = self.client.clone();
            let pinned = !c.pinned;
            self.rt.spawn(async move {
                let _ = client.raw(hush_client::IpcReq::ClipPin { id: c.id, pinned }).await;
                let r = client.clips(50).await;
                on_ui(move |ctl| {
                    if let Ok(v) = r {
                        ctl.model.set_clips(v);
                        ctl.sync_ui();
                    }
                });
            });
        }
    }

    fn reveal(&mut self) {
        let Some(Target::Entry(e)) = self.model.selected_target() else { return };
        if self.model.revealed.remove(&e.id).is_some() {
            return self.sync_ui();
        }
        let client = self.client.clone();
        let gen = self.generation;
        self.rt.spawn(async move {
            if let Ok(cred) = client.credential(&e.id).await {
                let (id, id2) = (e.id.clone(), e.id.clone());
                on_ui(move |ctl| {
                    if ctl.generation == gen {
                        ctl.model.revealed.insert(id, cred.password.clone());
                        ctl.sync_ui();
                    }
                });
                tokio::time::sleep(Duration::from_secs(10)).await; // hide it again after 10 s
                on_ui(move |ctl| {
                    if ctl.model.revealed.remove(&id2).is_some() {
                        ctl.sync_ui();
                    }
                });
            }
        });
    }

    fn paste_newest_remote(&mut self) {
        let client = self.client.clone();
        self.rt.spawn(async move {
            match client.newest_clip(true).await {
                Ok(content) => on_ui(move |ctl| ctl.hide_then_paste(content)),
                Err(e) => on_ui(move |ctl| ctl.notice(e.to_string())),
            }
        });
    }

    // ---- drawing ------------------------------------------------------------------------------------

    fn sync_ui(&mut self) {
        let m = &self.model;
        let rows: Vec<RowData> = m
            .rows()
            .into_iter()
            .enumerate()
            .map(|(i, r)| RowData {
                number: if i < 9 { format!("{}", i + 1).into() } else { SharedString::new() },
                badge: badge(r.icon).into(),
                title: r.title.into(),
                subtitle: r.subtitle.into(),
                trailing: r.trailing.into(),
                dim: r.dim,
                on_demand: r.on_demand,
            })
            .collect();
        *self.shared.rows.lock().unwrap() = rows.iter().map(|r| r.title.to_string()).collect();
        *self.shared.chip.lock().unwrap() = m.chip.clone();
        *self.shared.trailing.lock().unwrap() = rows.iter().map(|r| r.trailing.to_string()).collect();
        self.shared.selected.store(m.selected, Ordering::SeqCst);
        *self.shared.query.lock().unwrap() = m.query.clone();
        let p = &self.picker;
        p.set_rows(ModelRc::new(VecModel::from(rows)));
        p.set_selected(m.selected_in_window() as i32);
        p.set_query(m.query.as_str().into());
        p.set_placeholder(m.placeholder().into());
        p.set_chip(m.chip.clone().unwrap_or_default().into());
        p.set_hint(m.hints().into());
        p.set_message(m.message.clone().unwrap_or_default().into());
        p.set_empty_text(m.empty_text().unwrap_or_default().into());
        p.set_mode_label(if m.mode == Mode::Clips { "CLIPS" } else { "LOGINS" }.into());
        p.window().request_redraw();
    }

    // ---- debug / self-test helpers --------------------------------------------------------------------

    pub fn set_capturable(&mut self, on: bool) {
        self.shared.capturable.store(on, Ordering::SeqCst);
        self.apply_capture_protection();
    }

    pub fn screenshot(&self, path: std::path::PathBuf) -> Result<(u32, u32), String> {
        capture::save_png(self.hwnd(), &path)
    }
}

enum Loaded {
    Clips(Vec<hush_client::models::ClipSummary>),
    Entries(Vec<hush_client::models::EntrySummary>, Vec<String>),
}

/// Paste: snapshot the clipboard, write the clip, Ctrl+V, give the target time to read it, put it back.
pub fn paste_clip_blocking(content: &ClipContent) -> Result<(), String> {
    let saved = clipboard::snapshot().ok();
    clipboard::write_clip(content, true)?;
    typing::chord(&[typing::VK_CTRL], 0x56);
    std::thread::sleep(Duration::from_millis(300));
    if let Some(s) = saved {
        clipboard::restore(&s)?;
    }
    Ok(())
}

/// Whether the window the picker opened over (`front`, its top-level handle) is the foreground window again. The
/// picker waits up to about a second and a half for it after hiding (longer after a Windows Hello prompt); nothing
/// is typed into any other window (M17).
fn back_in_front(front: usize) -> bool {
    std::thread::sleep(Duration::from_millis(120));
    for _ in 0..50 {
        if still_in_front(front) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    false
}

fn still_in_front(front: usize) -> bool {
    front != 0 && util::foreground_root_is(util::root(front as windows_sys::Win32::Foundation::HWND))
}

fn window_changed() {
    on_ui(|ctl| ctl.notice(hush_win_core::i18n::tr("Another window came to the front, so nothing was typed.")));
}
