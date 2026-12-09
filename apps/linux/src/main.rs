//! Hush for Linux: tray, global shortcuts, pickers. A thin client of `hushd`.

// Helpers only the test drivers call are unused without them.
#![cfg_attr(not(feature = "test-hooks"), allow(dead_code, unused_imports))]

mod caret;
mod inject;
mod i18n;
mod wifi;
use i18n::{fmt, plural, tr};
mod ipc;
mod manage;
mod model;
#[cfg(feature = "test-hooks")]
mod selftest;
mod shortcuts;
mod tray;
mod ui;
#[cfg(feature = "test-hooks")]
mod uitest;

use gtk4 as gtk;
use gtk::{gdk, gio, glib, prelude::*};
use ksni::TrayMethods;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use zeroize_lite::wipe;

/// Commands that drive the app, from shortcuts, the tray, `--cmd`, or the pickers.
#[derive(Clone, Debug)]
pub enum Cmd {
    PasteLatest,
    Picker(ui::Kind),
    CopyClip(String),
    TogglePause,
    /// Open the management window (first run, clips, passwords, devices, settings).
    Manage,
    Quit,
    Act(ui::Action),
}

mod zeroize_lite {
    /// Best-effort overwrite of a password buffer we own (the daemon reply is parsed JSON, so
    /// other copies may exist in freed memory; see README "Known gaps").
    pub fn wipe(s: &mut String) {
        unsafe { s.as_bytes_mut().iter_mut().for_each(|b| std::ptr::write_volatile(b, 0)) }
        s.clear();
    }
}

struct IpcBackend(ipc::Client);

impl ui::Backend for IpcBackend {
    fn clips(&self) -> Result<Vec<ipc::Clip>, String> {
        self.0.clips(200)
    }
    fn entries(&self) -> Result<Vec<ipc::EntrySummary>, String> {
        // Wi-Fi networks are not logins: the credential picker never offers them.
        self.0.vault_list().map(|v| v.into_iter().filter(|e| !e.wifi).collect())
    }
    fn pin(&self, id: &str, pinned: bool) -> Result<(), String> {
        self.0.pin(id, pinned)
    }
    fn reveal(&self, id: &str) -> Result<String, String> {
        self.0.vault_get(id).map(|e| e.password)
    }
}

fn flag(args: &[String], f: &str) -> Option<String> {
    args.iter().position(|a| a == f).and_then(|i| args.get(i + 1).cloned())
}

pub fn snapshot(window: &gtk::Window, path: &str) {
    let (w, h) = (window.width(), window.height());
    let paintable = gtk::WidgetPaintable::new(Some(window));
    let snap = gtk::Snapshot::new();
    paintable.snapshot(&snap, w as f64, h as f64);
    if let (Some(node), Some(native)) = (snap.to_node(), window.native()) {
        if let Some(r) = native.renderer() {
            match r.render_texture(node, None).save_to_png(path) {
                Ok(()) => eprintln!("snapshot saved to {path}"),
                Err(e) => eprintln!("snapshot failed: {e}"),
            }
        }
    }
}

fn display_is_x11() -> bool {
    gdk::Display::default().map(|d| d.type_().name().contains("X11")).unwrap_or(false)
}

/// Everything the main-thread handlers need.
struct App {
    gtk: gtk::Application,
    client: ipc::Client,
    rt: Arc<tokio::runtime::Runtime>,
    tracker: caret::Tracker,
    injector: Arc<dyn inject::Injector>,
    tx: async_channel::Sender<Cmd>,
    tray: RefCell<Option<ksni::Handle<tray::HushTray>>>,
    open_picker: RefCell<Option<ui::Picker>>,
    /// The window the open (or last) picker opened over.
    front: RefCell<Option<caret::Front>>,
    paused: RefCell<bool>,
    manager: RefCell<Option<Rc<manage::Manager>>>,
    announced_pending: RefCell<usize>,
    first_run_shown: std::cell::Cell<bool>,
}

fn notify(app: &gtk::Application, title: &str, body: &str) {
    let n = gio::Notification::new(title);
    n.set_body(Some(body));
    app.send_notification(None, &n);
}

impl App {
    pub(crate) fn clipboard() -> gdk::Clipboard {
        gdk::Display::default().expect("display").clipboard()
    }

    pub(crate) fn set_clipboard(content: &ipc::Content, transient: bool) {
        let cb = Self::clipboard();
        let provider = if content.mime.starts_with("text/") {
            gdk::ContentProvider::for_value(&String::from_utf8_lossy(&content.data).to_value())
        } else {
            gdk::ContentProvider::for_bytes(&content.mime, &glib::Bytes::from(&content.data[..]))
        };
        // Tell clipboard managers not to record this (KDE Klipper, GNOME, Clipman honour it).
        let hint = gdk::ContentProvider::for_bytes("x-kde-passwordManagerHint", &glib::Bytes::from_static(b"secret"));
        let _ = if transient { cb.set_content(Some(&gdk::ContentProvider::new_union(&[provider, hint]))) } else { cb.set_content(Some(&provider)) };
    }

    /// Copy a password or one-time code for 30 seconds. hushd places it, so its clipboard watcher never records it
    /// as a clip; without a reachable hushd the app does it itself (nothing records it then either). Marked for
    /// clipboard managers either way, and cleared after 30 s unless something else was copied meanwhile.
    pub(crate) fn copy_secret(client: &ipc::Client, mut text: String) {
        if client.copy_secret(&text, 30).is_ok() {
            wipe(&mut text);
            return;
        }
        Self::set_clipboard(&ipc::Content { mime: "text/plain".into(), name: None, data: text.clone().into_bytes() }, true);
        let expect = text.clone();
        wipe(&mut text);
        glib::spawn_future_local(async move {
            glib::timeout_future(std::time::Duration::from_secs(30)).await;
            let cb = Self::clipboard();
            if cb.read_text_future().await.ok().flatten().map(|s| s.as_str() == expect).unwrap_or(false) {
                let _ = cb.set_content(None::<&gdk::ContentProvider>);
            }
        });
    }

    /// Put `content` on the clipboard, send Ctrl+V, then put back what was there (text only).
    fn paste_content(self: &Rc<Self>, content: ipc::Content) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            let cb = Self::clipboard();
            let previous = cb.read_text_future().await.ok().flatten().map(|s| s.to_string());
            Self::set_clipboard(&content, true);
            glib::timeout_future(std::time::Duration::from_millis(80)).await;
            let inj = this.injector.clone();
            let r = gio::spawn_blocking(move || inj.play(&inject::steps_for_paste())).await;
            match r {
                Ok(Ok(())) => {}
                Ok(Err(e)) => notify(&this.gtk, tr("Hush: could not paste"), &fmt(tr("%@. The clip is on the clipboard; press Ctrl+V."), &[&e])),
                Err(_) => {}
            }
            glib::timeout_future(std::time::Duration::from_millis(300)).await;
            if let Some(p) = previous {
                Self::set_clipboard(&ipc::Content { mime: "text/plain".into(), name: None, data: p.into_bytes() }, false);
            }
        });
    }

    fn handle(self: &Rc<Self>, cmd: Cmd) {
        match cmd {
            Cmd::Quit => self.gtk.quit(),
            Cmd::TogglePause => {
                let now = !*self.paused.borrow();
                let c = self.client.clone();
                let this = self.clone();
                glib::spawn_future_local(async move {
                    if gio::spawn_blocking(move || c.pause(now)).await.map(|r| r.is_ok()).unwrap_or(false) {
                        *this.paused.borrow_mut() = now;
                        this.refresh_tray();
                    }
                });
            }
            Cmd::PasteLatest => {
                let (c, this) = (self.client.clone(), self.clone());
                glib::spawn_future_local(async move {
                    match gio::spawn_blocking(move || c.newest_remote()).await {
                        Ok(Ok(content)) => this.paste_content(content),
                        Ok(Err(e)) => notify(&this.gtk, "Hush", &fmt(tr("Nothing to paste: %@"), &[&e])),
                        Err(_) => {}
                    }
                });
            }
            Cmd::CopyClip(id) => {
                let (c, this) = (self.client.clone(), self.clone());
                glib::spawn_future_local(async move {
                    if let Ok(Ok(content)) = gio::spawn_blocking(move || c.clip_content(&id)).await {
                        Self::set_clipboard(&content, false);
                        let _ = this;
                    }
                });
            }
            Cmd::Picker(kind) => self.open_picker(kind),
            Cmd::Manage => self.open_manager(),
            Cmd::Act(a) => self.act(a),
        }
    }

    pub(crate) fn open_manager_for_test(self: &Rc<Self>) {
        self.open_manager();
    }

    pub(crate) fn manager_for_test(&self) -> Option<Rc<manage::Manager>> {
        self.manager.borrow().clone()
    }

    fn open_manager(self: &Rc<Self>) {
        if let Some(m) = self.manager.borrow().as_ref() {
            if m.window.is_visible() {
                m.window.present();
                m.poll_now();
                return;
            }
        }
        let m = manage::Manager::open(&self.gtk, self.client.clone());
        *self.manager.borrow_mut() = Some(m);
    }

    fn open_picker(self: &Rc<Self>, kind: ui::Kind) {
        if let Some(p) = self.open_picker.borrow_mut().take() {
            p.window.close();
        }
        let this = self.clone();
        glib::spawn_future_local(async move {
            // Ask AT-SPI where the caret is *before* showing our window (which takes focus).
            let (tx, rx) = async_channel::bounded(1);
            let tracker = this.tracker.clone();
            this.rt.spawn(async move {
                let r = tokio::time::timeout(std::time::Duration::from_millis(400), tracker.locate()).await.unwrap_or_default();
                let _ = tx.send(r).await;
            });
            let located = rx.recv().await.unwrap_or_default();
            let front = caret::Front::capture(&this.tracker, display_is_x11());
            let (anchor, context) = this.placement(&located);
            let ctx = if kind == ui::Kind::Passwords { context } else { None };
            let backend: Rc<dyn ui::Backend> = Rc::new(IpcBackend(this.client.clone()));
            let tx = this.tx.clone();
            let p = ui::Picker::open(&this.gtk, kind, backend, anchor, ctx, move |a| {
                let _ = tx.try_send(Cmd::Act(a));
            });
            let f = front.clone();
            p.window.connect_close_request(move |_| {
                f.picker_closing();
                glib::Propagation::Proceed
            });
            *this.front.borrow_mut() = Some(front);
            *this.open_picker.borrow_mut() = Some(p);
        });
    }

    /// Where to put the popup, and the context chip text. Coordinates from AT-SPI are only
    /// trusted on X11 (or with HUSH_TRUST_ATSPI_COORDS=1): a native Wayland client cannot know its
    /// global position, so its numbers are window-relative and would put the popup in a corner.
    fn placement(&self, l: &caret::Located) -> (Option<ui::Anchor>, Option<String>) {
        let trusted = display_is_x11() || std::env::var_os("HUSH_TRUST_ATSPI_COORDS").is_some();
        let anchor = match l.rect {
            Some((r, _)) if trusted => {
                let (x, y, h) = caret::anchor_below(r);
                Some(ui::Anchor { x, y, line_h: h })
            }
            _ => None,
        };
        let context = l.window_title.clone().or_else(|| l.app_name.clone());
        (anchor, context)
    }

    fn act(self: &Rc<Self>, a: ui::Action) {
        let this = self.clone();
        match a.clone() {
            ui::Action::PasteClip(id) => {
                let c = self.client.clone();
                glib::spawn_future_local(async move {
                    match gio::spawn_blocking(move || c.clip_content(&id)).await {
                        Ok(Ok(content)) => this.paste_content(content),
                        Ok(Err(e)) => notify(&this.gtk, tr("Hush: clip unavailable"), &e),
                        Err(_) => {}
                    }
                });
            }
            ui::Action::TypeField(id, pick) | ui::Action::CopyField(id, pick) => {
                let (c, inj, copy) = (self.client.clone(), self.injector.clone(), matches!(a, ui::Action::CopyField(..)));
                let front = self.front.borrow().clone();
                glib::spawn_future_local(async move {
                    // Fetched now, used, and dropped inside the worker; typed only into the window the picker opened over.
                    let r = gio::spawn_blocking(move || -> Result<Option<(String, bool)>, String> {
                        let mut e = c.vault_get(&id)?;
                        let (mut value, secret) = match pick {
                            ui::Pick::Username => (e.username.clone(), false),
                            ui::Pick::Password => (e.password.clone(), true),
                            ui::Pick::Field(i) => match e.fields.get(i) {
                                Some(f) => (f.value.clone(), f.secret),
                                None => return Err(tr("This entry changed; open it again").to_owned()),
                            },
                        };
                        wipe(&mut e.password);
                        for f in e.fields.iter_mut() {
                            wipe(&mut f.value);
                        }
                        if copy {
                            return Ok(Some((value, secret)));
                        }
                        if !front.as_ref().map(|f| f.wait_back()).unwrap_or(true) {
                            wipe(&mut value);
                            return Err(tr("Another window came to the front, so nothing was typed.").to_owned());
                        }
                        let r = inj.play(&inject::steps_for_text(&value));
                        wipe(&mut value);
                        r.map(|_| None)
                    })
                    .await;
                    match r {
                        Ok(Ok(Some((v, true)))) => Self::copy_secret(&this.client, v),
                        Ok(Ok(Some((v, false)))) => Self::set_clipboard(&ipc::Content { mime: "text/plain".into(), name: None, data: v.into_bytes() }, false),
                        Ok(Ok(None)) => {}
                        Ok(Err(e)) => notify(&this.gtk, tr("Hush: could not type"), &e),
                        Err(_) => {}
                    }
                });
            }
            ui::Action::TypePassword(id) | ui::Action::TypeUserTabPassword(id) | ui::Action::TypeUsername(id) | ui::Action::CopyPassword(id) | ui::Action::TypeCode(id) => {
                let (c, inj, kind) = (self.client.clone(), self.injector.clone(), a.clone());
                let front = self.front.borrow().clone();
                glib::spawn_future_local(async move {
                    // The secret is requested now, used, and dropped inside the worker.
                    let r = gio::spawn_blocking(move || -> Result<Option<String>, String> {
                        // Typed only into the window the picker opened over, checked before every part (M17, M22).
                        let changed = || tr("Another window came to the front, so nothing was typed.").to_owned();
                        let back = |wait: bool| front.as_ref().map(|f| if wait { f.wait_back() } else { f.is_back() }).unwrap_or(true);
                        // Fetched first: hushd may ask to unlock, and its prompt takes the focus for a moment.
                        let mut e = c.vault_get(&id)?;
                        if !matches!(kind, ui::Action::CopyPassword(_)) && !back(true) {
                            wipe(&mut e.password);
                            return Err(changed());
                        }
                        let out = match kind {
                            ui::Action::TypePassword(_) => {
                                inj.play(&inject::steps_for_text(&e.password))?;
                                None
                            }
                            ui::Action::TypeUserTabPassword(_) => {
                                inj.play(&inject::steps_for_text(&e.username))?;
                                std::thread::sleep(std::time::Duration::from_millis(60));
                                if !back(false) {
                                    wipe(&mut e.password);
                                    return Err(changed());
                                }
                                inj.play(&[inject::Step::Tap(inject::KEYSYM_TAB)])?;
                                std::thread::sleep(std::time::Duration::from_millis(80));
                                if !back(false) {
                                    wipe(&mut e.password);
                                    return Err(changed());
                                }
                                inj.play(&inject::steps_for_text(&e.password))?;
                                None
                            }
                            ui::Action::TypeUsername(_) => {
                                inj.play(&inject::steps_for_text(&e.username))?;
                                None
                            }
                            ui::Action::TypeCode(_) => {
                                // The code is computed by hushd now and typed; it never touches the clipboard.
                                let mut c = c.vault_code(&id)?;
                                let r = inj.play(&inject::steps_for_text(&c.code));
                                wipe(&mut c.code);
                                r?;
                                None
                            }
                            _ => Some(e.password.clone()),
                        };
                        wipe(&mut e.password);
                        Ok(out)
                    })
                    .await;
                    match r {
                        Ok(Ok(Some(pw))) => {
                            // Clipboard fallback with a short life: cleared after 30 s if unchanged.
                            Self::copy_secret(&this.client, pw);
                        }
                        Ok(Ok(None)) => {}
                        Ok(Err(e)) => notify(&this.gtk, tr("Hush: could not type"), &e),
                        Err(_) => {}
                    }
                });
            }
        }
    }

    fn refresh_tray(self: &Rc<Self>) {
        let (c, this) = (self.client.clone(), self.clone());
        glib::spawn_future_local(async move {
            let r = gio::spawn_blocking(move || (c.status(), c.clips(5))).await;
            let Ok((st, clips)) = r else { return };
            if let Ok(s) = &st {
                if !s.initialized && !this.first_run_shown.replace(true) {
                    this.open_manager();
                }
                let mut seen = this.announced_pending.borrow_mut();
                if s.pending_joins > *seen {
                    notify(&this.gtk, tr("Hush: a device wants to join"), tr("Open Hush and compare the code before approving."));
                }
                *seen = s.pending_joins;
            }
            let Some(h) = this.tray.borrow().clone() else { return };
            let paused = *this.paused.borrow();
            let (status, warning) = match &st {
                Ok(s) if !s.initialized => (tr("No identity yet: open Hush to create or join one").to_string(), None),
                Ok(s) if s.pending_joins > 0 => (plural("%lld devices waiting for approval: open Hush", s.pending_joins as u64), None),
                Ok(s) => (fmt(tr("%@: %lld of %lld devices connected"), &[&s.device_name, &s.connected, &s.devices]), None),
                Err(_) => (tr("hushd is not running").to_string(), Some(fmt(tr("start it with `hushd` (%@)"), &[&this.client.socket().display()]))),
            };
            let now = glib::real_time() as u64 / 1000;
            let recent: Vec<(String, String)> = clips.unwrap_or_default().iter().map(|c| (c.id.clone(), model::clip_tray_label(c, now))).collect();
            this.rt.spawn(async move {
                h.update(move |t| {
                    t.status = status;
                    t.warning = warning;
                    t.paused = paused;
                    t.recent = recent;
                })
                .await;
            });
        });
    }
}

fn start_hushd_if_needed(client: &ipc::Client) {
    if client.status().is_ok() {
        return;
    }
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf()));
    // The hushd installed beside this program. Only debug builds also try PATH: a release never starts some other
    // hushd it happens to find (L13). Test arguments likewise are read in debug builds only (L12).
    let on_path = cfg!(debug_assertions).then(|| std::path::PathBuf::from("hushd"));
    let candidates = exe_dir.into_iter().map(|d| d.join("hushd")).filter(|p| p.is_file()).chain(on_path);
    let extra: Vec<String> = if cfg!(debug_assertions) {
        std::env::var("HUSHGTK_HUSHD_ARGS").map(|s| s.split_whitespace().map(String::from).collect()).unwrap_or_default()
    } else {
        Vec::new()
    };
    for c in candidates {
        if std::process::Command::new(&c).args(&extra).stdin(std::process::Stdio::null()).spawn().is_ok() {
            eprintln!("hush-gtk: started {}", c.display());
            std::thread::sleep(std::time::Duration::from_millis(800));
            return;
        }
    }
    eprintln!("hush-gtk: hushd is not running and was not found next to this program");
}

fn run_app(args: Vec<String>) -> glib::ExitCode {
    let test_mode = args.iter().any(|a| a == "--show" || a == "--selftest" || a == "--uitest");
    let flags = if test_mode { gio::ApplicationFlags::NON_UNIQUE } else { gio::ApplicationFlags::HANDLES_COMMAND_LINE };
    let gapp = gtk::Application::builder().application_id("app.hush.linux").flags(flags).build();
    let state: Rc<RefCell<Option<Rc<App>>>> = Rc::default();

    gapp.connect_startup({
        let state = state.clone();
        let args = args.clone();
        move |gapp| {
            let client = ipc::Client::new();
            let show = flag(&args, "--show").is_some() || flag(&args, "--uitest").is_some();
            if !show {
                start_hushd_if_needed(&client);
            }
            let rt = Arc::new(tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("runtime"));
            let (tx, rx) = async_channel::unbounded::<Cmd>();
            let tracker = caret::Tracker::new();
            let x11 = display_is_x11();
            let injector: Arc<dyn inject::Injector> = Arc::from(inject::for_display(x11, ipc::data_dir().join("linux-portal-token")));
            let app = Rc::new(App { gtk: gapp.clone(), client: client.clone(), rt: rt.clone(), tracker: tracker.clone(), injector, tx: tx.clone(), tray: RefCell::new(None), open_picker: RefCell::new(None), front: RefCell::new(None), paused: RefCell::new(false), manager: RefCell::new(None), announced_pending: RefCell::new(0), first_run_shown: std::cell::Cell::new(false) });
            *state.borrow_mut() = Some(app.clone());
            // Keep the app alive without a window.
            std::mem::forget(gapp.hold());

            if !show {
                let selftest = args.iter().any(|a| a == "--selftest");
                let (a2, tx2) = (app.clone(), tx.clone());
                rt.spawn({
                    let tracker = tracker.clone();
                    async move {
                        if !selftest {
                            let ok = tracker.start().await;
                            eprintln!("hush-gtk: AT-SPI caret tracking {}", if ok { "on" } else { "unavailable (popup will use the pointer or screen centre)" });
                        }
                        let (b, desc) = shortcuts::start(tx2.clone(), x11).await;
                        eprintln!("hush-gtk: shortcuts via {b:?}: {desc}");
                        if selftest { return; }
                        let t = tray::HushTray { tx: tx2, status: tr("Starting…").into(), paused: false, warning: None, recent: vec![] };
                        match t.spawn().await {
                            Ok(h) => {
                                let _ = h;
                            }
                            Err(e) => eprintln!("hush-gtk: no tray ({e})"),
                        }
                    }
                });
                // Keep the tray status, and the "a device wants to join" notice, current.
                let a3 = app.clone();
                glib::timeout_add_local(std::time::Duration::from_secs(3), move || {
                    a3.refresh_tray();
                    glib::ControlFlow::Continue
                });
                a2.refresh_tray();
            }

            let app2 = app.clone();
            #[cfg(feature = "test-hooks")]
            if args.iter().any(|a| a == "--selftest") {
                selftest::run(app.clone(), flag(&args, "--snapshot-dir"));
            }
            glib::spawn_future_local(async move {
                while let Ok(c) = rx.recv().await {
                    app2.handle(c);
                }
            });
        }
    });

    gapp.connect_activate({
        let state = state.clone();
        let args = args.clone();
        move |gapp| {
            let app = state.borrow().clone().expect("started");
            #[cfg(feature = "test-hooks")]
            if let Some(mode) = flag(&args, "--uitest") {
                uitest::run(app.clone(), mode, flag(&args, "--snapshot-dir").unwrap_or_else(|| ".".into()));
                return;
            }
            let plain = flag(&args, "--show").is_none() && !args.iter().any(|a| a == "--selftest" || a == "--background" || a == "--cmd");
            if plain {
                // Launched from the app menu (or a second time): show the window.
                app.handle(Cmd::Manage);
            }
            if let Some(kind) = flag(&args, "--show") {
                let kind = if kind == "passwords" { ui::Kind::Passwords } else { ui::Kind::Clips };
                let anchor = flag(&args, "--anchor").and_then(|s| {
                    let v: Vec<i32> = s.split(',').filter_map(|p| p.parse().ok()).collect();
                    (v.len() == 2).then(|| ui::Anchor { x: v[0], y: v[1], line_h: 18 })
                });
                let backend: Rc<dyn ui::Backend> = Rc::new(IpcBackend(app.client.clone()));
                let p = ui::Picker::open(gapp, kind, backend, anchor, flag(&args, "--context"), |a| eprintln!("action: {a:?}"));
                if let Some(path) = flag(&args, "--snapshot") {
                    let w = p.window.clone();
                    glib::timeout_add_local_once(std::time::Duration::from_millis(700), move || snapshot(&w, &path));
                }
                if let Some(h) = flag(&args, "--hold").and_then(|s| s.parse::<u64>().ok()) {
                    let a = gapp.clone();
                    glib::timeout_add_local_once(std::time::Duration::from_secs(h), move || a.quit());
                }
            }
        }
    });

    gapp.connect_command_line({
        let state = state.clone();
        move |gapp, cl| {
            let argv: Vec<String> = cl.arguments().iter().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
            gapp.activate();
            if let (Some(app), Some(c)) = (state.borrow().clone(), flag(&argv, "--cmd")) {
                match c.as_str() {
                    "paste" => app.handle(Cmd::PasteLatest),
                    "clips" => app.handle(Cmd::Picker(ui::Kind::Clips)),
                    "passwords" => app.handle(Cmd::Picker(ui::Kind::Passwords)),
                    "manage" => app.handle(Cmd::Manage),
                    "quit" => app.handle(Cmd::Quit),
                    other => eprintln!("hush-gtk: unknown --cmd {other}"),
                }
            }
            0.into()
        }
    });

    gapp.run_with_args::<&str>(&[])
}

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The self-test and UI test drivers exist only in builds with the test-hooks feature (CI), never in releases (L12).
    if !cfg!(feature = "test-hooks") && args.iter().any(|a| a == "--selftest" || a == "--uitest") {
        eprintln!("hush-gtk: this build has no test drivers");
        return glib::ExitCode::FAILURE;
    }
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("hush-gtk [--background] [--cmd paste|clips|passwords|manage|quit]\n  Runs in the tray. Without --cmd it starts (or just keeps) the app; with --cmd it asks the running\n  instance to do that, so you can bind it to a key in your desktop's keyboard settings.\n  Debug: --show clips|passwords [--anchor X,Y] [--context TEXT] [--snapshot FILE] [--hold SECONDS]");
        return glib::ExitCode::SUCCESS;
    }
    run_app(args)
}
