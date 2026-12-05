//! Startup and wiring.

use crate::app::{self, Controller};
use crate::input::InputThread;
use crate::tray::{self, Snapshot, Tray, TrayAction};
use crate::{launcher, manage, util, MainWindow, Picker};
#[cfg(feature = "test-hooks")]
use crate::{selftest, uitest};
use hush_client::Client;
use slint::{ComponentHandle, PhysicalPosition, Timer, TimerMode};
use std::cell::RefCell;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;
use windows_sys::Win32::Foundation::HWND;

#[derive(Default, Debug)]
pub struct Args {
    pub selftest: bool,
    pub capturable: bool,
    pub no_tray: bool,
    pub out: Option<std::path::PathBuf>,
    pub show: Option<String>,
    pub hold_secs: u64,
    /// Only check that a missing hushd is started, then exit.
    pub launch_test: bool,
    /// Open the management window at start even if the device already has an identity.
    pub window: bool,
    /// Start in the tray without opening the window (what "start with Windows" uses).
    pub background: bool,
    /// Drive the management window end to end against fresh daemons (CI).
    pub uitest: bool,
}

fn parse_args() -> Args {
    let mut a = Args { hold_secs: 3, ..Default::default() };
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            // Test switches exist only in builds with the test-hooks feature (CI), never in releases.
            "--selftest" if cfg!(feature = "test-hooks") => a.selftest = true,
            "--capturable" if cfg!(feature = "test-hooks") => a.capturable = true,
            "--launch-test" if cfg!(feature = "test-hooks") => a.launch_test = true,
            "--uitest" if cfg!(feature = "test-hooks") => a.uitest = true,
            "--no-tray" => a.no_tray = true,
            "--window" => a.window = true,
            "--background" => a.background = true,
            "--out" => a.out = it.next().map(Into::into),
            "--show" => a.show = it.next(),
            "--hold" => a.hold_secs = it.next().and_then(|v| v.parse().ok()).unwrap_or(3),
            "-h" | "--help" => {
                println!(
                    "hush-win [--window] [--background] [--no-tray] [--show clips|passwords --hold SECS]\n\n\
                     The window opens by itself on first run; --window opens it always, --background never.\n\
                     Hotkeys: Ctrl+Alt+V paste the newest clip from another device, Ctrl+Alt+Shift+V clips picker,\n\
                     Ctrl+Alt+P credentials picker. HUSH_HOME selects the data directory."
                );
                std::process::exit(0);
            }
            other => eprintln!("hush-win: ignoring unknown argument {other}"),
        }
    }
    a
}

thread_local! {
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
}

fn native_hwnd(p: &Picker) -> Option<HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let wh = p.window().window_handle();
    match wh.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    }
}

pub fn main() {
    let args = parse_args();
    util::init_dpi();
    // The UI language follows Windows (HUSH_LANG=pl or =en overrides it, for testing).
    let lang = std::env::var("HUSH_LANG").ok().filter(|l| !l.is_empty()).unwrap_or_else(util::ui_language);
    hush_win_core::i18n::set_language(&lang);
    // GitHub runners and many VMs have no GPU: draw in software, which works everywhere.
    std::env::set_var("SLINT_BACKEND", "winit-software");

    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio runtime");
    let client = Client::default_for_user();
    let launched = rt.block_on(launcher::ensure_daemon(&client));
    if let Err(e) = &launched {
        eprintln!("hush-win: {e}");
    }
    if args.launch_test {
        let up = rt.block_on(client.is_up());
        println!("launch-test: hushd {} (pipe {})", if up { "is running" } else { "is NOT running" }, client.path().display());
        std::process::exit(if launched.is_ok() && up { 0 } else { 1 });
    }

    let (tx, rx) = mpsc::channel();
    let input = match InputThread::start(tx) {
        Ok(i) => Arc::new(i),
        Err(e) => {
            eprintln!("hush-win: {e}");
            std::process::exit(1);
        }
    };
    for k in &input.failed {
        eprintln!("hush-win: the hotkey {k} is already used by another program");
    }

    let picker = Picker::new().expect("create the picker window");
    // Slint's own translations (the window's text) can only be selected once a component exists.
    let _ = slint::select_bundled_translation(hush_win_core::i18n::language());
    picker.window().set_position(PhysicalPosition::new(-32000, -32000));
    picker.on_row_clicked(|i| app::on_ui(move |c| c.on_row_clicked(i.max(0) as usize)));

    let controller = Controller::new(picker.clone_strong(), input.clone(), client.clone(), rt.handle().clone(), args.capturable);
    let shared = controller.shared.clone();
    *shared.notice.lock().unwrap() = None;
    app::install(controller);

    // The management window (first run, clips, passwords, devices, settings). It is created now but only shown
    // when needed: on first run, from the tray, or with --window.
    let initial = rt.block_on(client.status()).ok();
    let main_window = MainWindow::new().expect("create the main window");
    let failed_hotkeys: Vec<String> = input.failed.iter().map(|k| k.to_string()).collect();
    manage::install(manage::Manage::new(main_window, client.clone(), rt.handle().clone(), initial.clone(), args.capturable, failed_hotkeys));
    let needs_setup = initial.as_ref().map(|s| !s.initialized).unwrap_or(true);
    if args.window || (needs_setup && !args.background && !args.uitest && !args.selftest && args.show.is_none()) {
        let _ = slint::invoke_from_event_loop(|| {
            manage::with(|m| m.open());
        });
    }

    // Creating the native window activates it once; remember who had focus so it can be given back.
    let previous = util::foreground() as usize;
    picker.show().expect("show the picker window");

    // Wait (inside the event loop) for the native window, then make it a never-activating tool window.
    let ready = Timer::default();
    {
        let picker = picker.clone_strong();
        let ready_timer = std::rc::Rc::new(RefCell::new(None::<Timer>));
        let _ = ready_timer;
        ready.start(TimerMode::Repeated, Duration::from_millis(40), move || {
            if let Some(h) = native_hwnd(&picker) {
                if app::with(|c| {
                    if c.shared.hwnd.load(std::sync::atomic::Ordering::SeqCst) == 0 {
                        c.prepare_window(h, previous as HWND);
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(false)
                {
                    // done; the timer keeps firing but now does nothing
                }
            }
        });
    }

    // Keys and hotkeys from the input thread are handed to the UI thread.
    std::thread::spawn(move || {
        while let Ok(ev) = rx.recv() {
            app::on_ui(move |c| c.on_input(ev));
        }
    });

    // Tray icon and its menu.
    let tray_timers = (Timer::default(), Timer::default());
    if !args.no_tray {
        match Tray::new() {
            Ok(t) => {
                TRAY.with(|s| *s.borrow_mut() = Some(t));
                let c2 = client.clone();
                let handle = rt.handle().clone();
                tray_timers.0.start(TimerMode::Repeated, Duration::from_millis(150), move || {
                    for a in tray::poll_actions() {
                        handle_tray_action(a, &c2, &handle);
                    }
                });
                let c3 = client.clone();
                let handle = rt.handle().clone();
                let shared2 = shared.clone();
                tray_timers.1.start(TimerMode::Repeated, Duration::from_secs(2), move || {
                    let c = c3.clone();
                    let sh = shared2.clone();
                    handle.spawn(async move {
                        let snap = snapshot(&c, &sh).await;
                        let _ = slint::invoke_from_event_loop(move || {
                            TRAY.with(|s| {
                                if let Some(t) = s.borrow_mut().as_mut() {
                                    t.refresh(&snap)
                                }
                            })
                        });
                    });
                });
            }
            Err(e) => eprintln!("hush-win: no tray icon: {e}"),
        }
    }

    // Debug aid: open a picker without a hotkey, hold it, quit.
    if let Some(which) = args.show.clone() {
        let hold = args.hold_secs;
        let sh = shared.clone();
        std::thread::spawn(move || {
            wait_ready(&sh);
            std::thread::sleep(Duration::from_millis(400));
            app::on_ui(move |c| c.present(if which == "passwords" { hush_win_core::keys::Mode::Passwords } else { hush_win_core::keys::Mode::Clips }));
            std::thread::sleep(Duration::from_secs(hold));
            let _ = slint::invoke_from_event_loop(|| {
                let _ = slint::quit_event_loop();
            });
        });
    }

    #[cfg(feature = "test-hooks")]
    if args.uitest {
        let out = args.out.clone().unwrap_or_else(|| std::path::PathBuf::from("uitest-out"));
        // The controller lives in a UI-thread thread_local; hand this thread its own Arc.
        let sh = shared.clone();
        std::thread::spawn(move || {
            wait_ready(&sh);
            let code = uitest::run(out);
            std::process::exit(code);
        });
    }

    #[cfg(feature = "test-hooks")]
    if args.selftest {
        let out = args.out.clone().unwrap_or_else(|| std::path::PathBuf::from("selftest-out"));
        let (sh, cl, inp) = (shared.clone(), client.clone(), input.clone());
        std::thread::spawn(move || {
            let code = selftest::run(sh, cl, inp, out);
            std::process::exit(code);
        });
    }

    slint::run_event_loop_until_quit().expect("event loop");
    drop(rt);
}

pub fn wait_ready(shared: &Arc<app::Shared>) {
    for _ in 0..200 {
        if shared.hwnd.load(std::sync::atomic::Ordering::SeqCst) != 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

async fn snapshot(client: &Client, shared: &Arc<app::Shared>) -> Snapshot {
    let status = client.status().await.ok();
    let up = status.is_some();
    Snapshot {
        clips: if up { client.clips(5).await.unwrap_or_default() } else { vec![] },
        peers: if up { client.peers().await.unwrap_or_default() } else { vec![] },
        pending: if up { client.pending().await.unwrap_or_default() } else { vec![] },
        notice: shared.notice.lock().unwrap().clone(),
        now_ms: 0,
        status,
    }
}

fn handle_tray_action(a: TrayAction, client: &Client, rt: &tokio::runtime::Handle) {
    let client = client.clone();
    match a {
        TrayAction::Quit => {
            let _ = slint::quit_event_loop();
        }
        TrayAction::OpenWindow => manage::on_ui(|m| m.open()),
        TrayAction::OpenDevices => manage::on_ui(|m| m.open_page(2)),
        TrayAction::CopyClip(id) => {
            rt.spawn(async move {
                if let Ok(content) = client.clip_content(&id).await {
                    let _ = tokio::task::spawn_blocking(move || crate::clipboard::write_clip(&content, false)).await;
                }
            });
        }
        TrayAction::Approve(code) => {
            rt.spawn(async move {
                let _ = client.approve(&code).await;
            });
        }
        TrayAction::Deny(code) => {
            rt.spawn(async move {
                let _ = client.deny(&code).await;
            });
        }
        TrayAction::TogglePause => {
            rt.spawn(async move {
                if let Ok(st) = client.status().await {
                    let _ = client.set_paused(!st.paused).await;
                }
            });
        }
    }
}
