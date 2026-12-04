//! End-to-end self-test, run with `hush-win --selftest --out DIR` against a seeded daemon.
//!
//! It drives the *real* hotkeys, keyboard hook, clipboard and input injection against a real target window
//! (Notepad, or a plain EDIT window if Notepad is unavailable) and records, for every check, whether it
//! passed, failed or could not run on this machine, and why. Nothing here is faked: a check that needs an
//! interactive desktop and does not get one is reported as SKIPPED, not as passed.

use crate::app::{self, Shared};
use crate::input::InputThread;
use crate::{capture, clipboard, typing, util};
use hush_client::Client;
use hush_win_core::display;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, TRUE};
use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

// ---- report -------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Pass,
    Fail,
    Skip,
    Info,
}

struct Report {
    out: PathBuf,
    rows: Vec<(Status, String, String)>,
}

impl Report {
    fn push(&mut self, s: Status, name: &str, detail: String) {
        let tag = match s {
            Status::Pass => "PASS",
            Status::Fail => "FAIL",
            Status::Skip => "SKIP",
            Status::Info => "INFO",
        };
        println!("[selftest] {tag} {name}: {detail}");
        self.rows.push((s, name.to_owned(), detail));
        self.write(); // a hang or crash later must still leave a report of everything so far
    }
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) -> bool {
        self.push(if ok { Status::Pass } else { Status::Fail }, name, detail.into());
        ok
    }
    fn skip(&mut self, name: &str, why: impl Into<String>) {
        self.push(Status::Skip, name, why.into());
    }
    fn info(&mut self, name: &str, detail: impl Into<String>) {
        self.push(Status::Info, name, detail.into());
    }
    fn failed(&self) -> usize {
        self.rows.iter().filter(|r| r.0 == Status::Fail).count()
    }
    fn write(&self) {
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "");
        let mut j = String::from("{\n  \"checks\": [\n");
        for (i, (s, n, d)) in self.rows.iter().enumerate() {
            let tag = match s {
                Status::Pass => "pass",
                Status::Fail => "fail",
                Status::Skip => "skip",
                Status::Info => "info",
            };
            j += &format!("    {{\"status\": \"{tag}\", \"name\": \"{}\", \"detail\": \"{}\"}}{}\n", esc(n), esc(d), if i + 1 < self.rows.len() { "," } else { "" });
        }
        let count = |t: Status| self.rows.iter().filter(|r| r.0 == t).count();
        j += &format!("  ],\n  \"passed\": {},\n  \"failed\": {},\n  \"skipped\": {}\n}}\n", count(Status::Pass), count(Status::Fail), count(Status::Skip));
        let _ = std::fs::write(self.out.join("selftest-report.json"), j);
    }
}

fn wait_until(ms: u64, mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        if f() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

// ---- the target window -----------------------------------------------------------------------------

struct Target {
    top: HWND,
    edit: HWND,
    kind: String,
    child: Option<std::process::Child>,
}

fn class_of(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, b.as_mut_ptr(), b.len() as i32) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

fn find_edit(top: HWND) -> Option<HWND> {
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> i32 {
        let found = &mut *(lp as *mut Option<HWND>);
        let c = class_of(h);
        if c == "Edit" || c.starts_with("RichEdit") {
            *found = Some(h);
            return 0;
        }
        TRUE
    }
    let mut found: Option<HWND> = None;
    unsafe { EnumChildWindows(top, Some(each), &mut found as *mut _ as LPARAM) };
    found
}

fn window_text(h: HWND) -> String {
    unsafe {
        let n = SendMessageW(h, WM_GETTEXTLENGTH, 0, 0) as usize;
        let mut b = vec![0u16; n + 2];
        let got = SendMessageW(h, WM_GETTEXT, b.len(), b.as_mut_ptr() as LPARAM) as usize;
        String::from_utf16_lossy(&b[..got.min(b.len())])
    }
}

/// A top-level EDIT window on its own thread with its own message loop: the fallback target.
fn own_target() -> Option<Target> {
    let (tx, rx) = std::sync::mpsc::channel::<usize>();
    std::thread::spawn(move || unsafe {
        let class = util::wide("EDIT");
        let title = util::wide("Hush selftest target");
        let h = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE | ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32,
            60,
            60,
            700,
            320,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        let _ = tx.send(h as usize);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
    let h = rx.recv_timeout(Duration::from_secs(5)).ok()? as HWND;
    (!h.is_null()).then(|| Target { top: h, edit: h, kind: "plain EDIT window (own process)".into(), child: None })
}

fn launch_target(r: &mut Report) -> Option<Target> {
    match std::process::Command::new("notepad.exe").spawn() {
        Ok(child) => {
            let class = util::wide("Notepad");
            let mut top: HWND = null_mut();
            let mut edit: Option<HWND> = None;
            wait_until(15_000, || {
                top = unsafe { FindWindowW(class.as_ptr(), null()) };
                if !top.is_null() {
                    edit = find_edit(top);
                }
                !top.is_null() && edit.is_some()
            });
            if let (false, Some(e)) = (top.is_null(), edit) {
                return Some(Target { top, edit: e, kind: format!("Notepad (edit control class {})", class_of(e)), child: Some(child) });
            }
            r.info("target", "Notepad started but exposed no edit control in 15 s; using a plain EDIT window instead");
            own_target()
        }
        Err(e) => {
            r.info("target", format!("cannot start Notepad ({e}); using a plain EDIT window instead"));
            own_target()
        }
    }
}

impl Target {
    fn text(&self) -> String {
        window_text(self.edit)
    }
    fn clear(&self) {
        unsafe { SendMessageW(self.edit, WM_SETTEXT, 0, util::wide("").as_ptr() as LPARAM) };
    }
    /// Make this window the foreground window, working around the foreground lock.
    fn focus(&self) -> bool {
        for _ in 0..12 {
            unsafe {
                ShowWindow(self.top, SW_RESTORE);
                let fg = GetForegroundWindow();
                let fg_tid = if fg.is_null() { 0 } else { GetWindowThreadProcessId(fg, null_mut()) };
                let me = GetCurrentThreadId();
                if fg_tid != 0 && fg_tid != me {
                    AttachThreadInput(me, fg_tid, 1);
                }
                BringWindowToTop(self.top);
                SetForegroundWindow(self.top);
                if fg_tid != 0 && fg_tid != me {
                    AttachThreadInput(me, fg_tid, 0);
                }
            }
            pause(250);
            if util::foreground() == self.top || util::foreground_root_is(self.top) {
                return true;
            }
        }
        false
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        unsafe { PostMessageW(self.top, WM_CLOSE, 0, 0) };
        if let Some(c) = self.child.as_mut() {
            let _ = c.kill();
        }
        let _ = std::process::Command::new("taskkill").args(["/F", "/IM", "notepad.exe"]).output();
    }
}

// ---- helpers over the popup ----------------------------------------------------------------------------

const MODS_CAS: [u16; 3] = [VK_CONTROL, VK_MENU, VK_SHIFT];
const VK_V: u16 = 0x56;
const VK_P: u16 = 0x50;

fn hwnd_of(shared: &Arc<Shared>) -> HWND {
    shared.hwnd.load(Ordering::SeqCst) as HWND
}

fn popup_rect(shared: &Arc<Shared>) -> Option<util::RectPx> {
    let mut r: windows_sys::Win32::Foundation::RECT = unsafe { std::mem::zeroed() };
    (unsafe { GetWindowRect(hwnd_of(shared), &mut r) } != 0).then(|| util::rect(r))
}

fn affinity(shared: &Arc<Shared>) -> u32 {
    let mut a = 0u32;
    unsafe { GetWindowDisplayAffinity(hwnd_of(shared), &mut a) };
    a
}

fn screenshot(shared: &Arc<Shared>, out: &std::path::Path, name: &str, r: &mut Report) {
    // Capture exclusion is on by default, which would make the picture blank: lift it for the shot only.
    app::on_ui(|c| c.set_capturable(true));
    pause(400);
    let path = out.join(name);
    match capture::window_rgba(hwnd_of(shared)) {
        Ok((w, h, px)) => {
            let content = capture::has_content(&px);
            let saved = capture::save_png(hwnd_of(shared), &path).is_ok();
            r.check(&format!("screenshot {name}"), content && saved, format!("{w}x{h}, non-blank: {content}"));
        }
        Err(e) => {
            r.check(&format!("screenshot {name}"), false, e);
        }
    }
    app::on_ui(|c| c.set_capturable(false));
    pause(200);
    let a = affinity(shared);
    r.check("capture exclusion is back on after the shot", a == 0x11, format!("display affinity 0x{a:x}"));
}

fn vk_for(c: char) -> u16 {
    c.to_ascii_uppercase() as u16
}

// ---- the test ---------------------------------------------------------------------------------------------

pub fn run(shared: Arc<Shared>, client: Client, input: Arc<InputThread>, out: PathBuf) -> i32 {
    let _ = std::fs::create_dir_all(&out);
    let mut r = Report { out: out.clone(), rows: vec![] };
    // Watchdog: if something hangs, say where, and exit with a distinct code instead of waiting for CI to time out.
    {
        let out = out.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(200));
            let _ = std::fs::write(out.join("WATCHDOG.txt"), "the self-test did not finish within 200 s; see selftest-report.json for how far it got\n");
            println!("[selftest] WATCHDOG: did not finish within 200 s");
            std::process::exit(4);
        });
    }
    crate::run::wait_ready(&shared);
    pause(500);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();

    r.info("windows", String::from_utf8_lossy(&std::process::Command::new("cmd").args(["/c", "ver"]).output().map(|o| o.stdout).unwrap_or_default()).trim().to_owned());
    r.check("popup window exists", !hwnd_of(&shared).is_null(), "");
    r.check("tray icon created", crate::tray::TRAY_OK.load(Ordering::SeqCst), "");
    std::env::set_var("HUSH_COPY_CLEAR_SECS", "3"); // so the auto-clear of a copied password can be observed
    r.check("global hotkeys registered", input.failed.is_empty(), format!("failed: {:?}", input.failed));

    // The daemon and its seed data.
    let status = rt.block_on(client.status());
    let seeded = match &status {
        Ok(s) => s.initialized && s.connected >= 1,
        Err(_) => false,
    };
    r.check("hushd reachable over the named pipe, joined and connected", seeded, format!("{:?}", status.as_ref().map(|s| (s.device_name.clone(), s.devices, s.connected)).map_err(|e| e.to_string())));
    let clips = rt.block_on(client.clips(50)).unwrap_or_default();
    let entries = rt.block_on(client.entries()).unwrap_or_default();
    r.check("seed data present", clips.len() >= 3 && entries.len() >= 3, format!("{} clips, {} logins", clips.len(), entries.len()));
    if clips.is_empty() || entries.is_empty() {
        r.write();
        return 1;
    }

    // Expectations come from the daemon itself, never from hard-coded strings.
    let newest_text = rt.block_on(client.clip_content(&clips[0].id)).map(|c| String::from_utf8_lossy(&c.data).into_owned()).unwrap_or_default();
    let newest_remote = rt.block_on(client.newest_clip(true)).map(|c| String::from_utf8_lossy(&c.data).into_owned()).unwrap_or_default();
    let first = &entries[0];
    let cred = rt.block_on(client.credential(&first.id)).expect("first login");
    r.info("expected", format!("newest clip {:?}, newest remote clip {:?}, first login {:?} ({:?})", newest_text, newest_remote, first.title, cred.username));

    // The clipboard formats we write (no desktop needed).
    clipboard_format_checks(&mut r);

    // Can we inject input at all?
    let injected = typing::probe();
    let can_inject = injected == 2;
    r.check("SendInput accepted by the desktop", can_inject, format!("{injected} of 2 events injected"));

    let target = launch_target(&mut r);
    let Some(target) = target else {
        r.check("a target window to type into", false, "could not create one");
        r.write();
        return 1;
    };
    r.info("target", target.kind.clone());
    let focused = target.focus();
    r.check("target window is the foreground window", focused, format!("foreground is {:?}", util::window_title(util::foreground())));

    let interactive = can_inject && focused;
    if !interactive {
        r.skip("hotkey, keyboard-hook, paste and typing checks", "need an interactive desktop with a focusable window; see the two checks above");
        // What we can still verify without input: the popup's window properties and rendering.
        open_without_input(&shared, &out, &mut r, &entries.len());
        r.write();
        return if r.failed() == 0 { 0 } else { 1 };
    }

    // ---- A. clips picker through the real hotkey ---------------------------------------------------------
    let original = "ORIGINAL-CLIPBOARD";
    let _ = clipboard::set_text(original);
    target.clear();
    typing::type_text("Hi ");
    pause(300);
    let fg0 = util::foreground();
    let caret_before = util::inspect_front();
    r.info("caret", format!("target reports caret {:?}, element {:?}", caret_before.caret, caret_before.element));

    typing::chord_as_user(&MODS_CAS, VK_V);
    let opened = wait_until(6_000, || shared.visible.load(Ordering::SeqCst));
    r.check("Ctrl+Alt+Shift+V opens the clips picker", opened, "");
    if !opened {
        r.write();
        return 1;
    }
    r.check("picker did not take focus", util::foreground() == fg0, format!("foreground before {:?}, after {:?}", fg0, util::foreground()));
    let ex = unsafe { GetWindowLongPtrW(hwnd_of(&shared), GWL_EXSTYLE) } as u32;
    let want = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
    r.check("popup is WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST", ex & want == want, format!("extended style 0x{ex:08x}"));
    let aff = affinity(&shared);
    r.check("popup is excluded from screen capture (WDA_EXCLUDEFROMCAPTURE)", aff == 0x11, format!("display affinity 0x{aff:x}"));
    r.check("keyboard hook is installed while the popup is visible", crate::input::hook_installed(), "");
    let loaded = wait_until(6_000, || !shared.rows.lock().unwrap().is_empty());
    r.check("clips listed", loaded, format!("{:?}", shared.rows.lock().unwrap()));
    placement_checks(&shared, &mut r, &caret_before);
    screenshot(&shared, &out, "clips-picker.png", &mut r);

    // Keys go to the picker, not to the app behind it.
    typing::tap_as_user(VK_DOWN);
    r.check("Down moves the selection", wait_until(3_000, || shared.selected.load(Ordering::SeqCst) == 1), format!("selected {}", shared.selected.load(Ordering::SeqCst)));
    for c in "pri".chars() {
        typing::tap_as_user(vk_for(c));
    }
    let typed = wait_until(3_000, || *shared.query.lock().unwrap() == "pri");
    r.check("typing goes into the picker's search", typed, format!("query {:?}", shared.query.lock().unwrap()));
    r.check("...and not into the app behind it", target.text() == "Hi ", format!("target text {:?}", target.text()));
    let narrowed = shared.rows.lock().unwrap().clone();
    r.check("the list is filtered by the search", narrowed.len() < clips.len() && narrowed.iter().all(|t| t.to_lowercase().contains("pri")), format!("{narrowed:?}"));
    for _ in 0..3 {
        typing::tap_as_user(VK_BACK);
    }
    wait_until(3_000, || shared.query.lock().unwrap().is_empty());

    // Pick the first row: paste it, and put the user's clipboard back.
    let seq_before = unsafe { GetClipboardSequenceNumber() };
    typing::tap_as_user(0x31); // '1'
    let pasted = wait_until(8_000, || target.text() == format!("Hi {newest_text}"));
    r.check("choosing a clip pastes it into the focused app", pasted, format!("target text {:?}, expected {:?}", target.text(), format!("Hi {newest_text}")));
    r.check("picker closed after choosing and the hook is gone", wait_until(3_000, || !shared.visible.load(Ordering::SeqCst) && !crate::input::hook_installed()), "");
    r.check("focus is still where it was", util::foreground() == fg0, "");
    let restored = wait_until(4_000, || clipboard::read_text().as_deref() == Some(original));
    r.check("the user's clipboard is restored after the paste", restored, format!("clipboard now {:?}", clipboard::read_text()));
    r.info("clipboard sequence", format!("{} -> {}", seq_before, unsafe { GetClipboardSequenceNumber() }));

    // Escape closes without side effects; the same hotkey toggles.
    target.clear();
    typing::chord_as_user(&MODS_CAS, VK_V);
    wait_until(5_000, || shared.visible.load(Ordering::SeqCst));
    typing::tap_as_user(VK_ESCAPE);
    r.check("Esc closes the picker", wait_until(3_000, || !shared.visible.load(Ordering::SeqCst)), "");
    r.check("...and Esc did not reach the app behind it", target.text().is_empty(), format!("{:?}", target.text()));
    typing::chord_as_user(&MODS_CAS, VK_V);
    wait_until(5_000, || shared.visible.load(Ordering::SeqCst));
    typing::chord_as_user(&MODS_CAS, VK_V);
    r.check("the hotkey toggles the picker closed again", wait_until(3_000, || !shared.visible.load(Ordering::SeqCst)), "");

    // ---- B. credentials picker: typing a password, never via the clipboard ------------------------------------
    target.clear();
    let _ = clipboard::set_text(original);
    typing::chord_as_user(&[VK_CONTROL, VK_MENU], VK_P);
    let opened = wait_until(6_000, || shared.visible.load(Ordering::SeqCst) && shared.mode_is_passwords.load(Ordering::SeqCst));
    r.check("Ctrl+Alt+P opens the credentials picker", opened, "");
    let listed = wait_until(6_000, || shared.rows.lock().unwrap().len() >= 3);
    r.check("logins listed", listed, format!("{:?}", shared.rows.lock().unwrap()));
    // Take the value first: locking the same mutex twice in one expression would deadlock.
    let chip = shared.chip.lock().unwrap().clone();
    r.check("no context chip for an unrelated app", chip.is_none(), format!("{chip:?}"));
    screenshot(&shared, &out, "credentials-picker.png", &mut r);
    let seq_before = unsafe { GetClipboardSequenceNumber() };
    typing::tap_as_user(VK_RETURN);
    let typed = wait_until(10_000, || target.text() == cred.password);
    r.check("Enter types the password into the focused app", typed, format!("typed {} characters, expected {}", target.text().chars().count(), cred.password.chars().count()));
    r.check("the password never touched the clipboard", unsafe { GetClipboardSequenceNumber() } == seq_before && clipboard::read_text().as_deref() == Some(original), format!("sequence {} -> {}", seq_before, unsafe { GetClipboardSequenceNumber() }));
    r.check("the password was not left in the app's text via the picker's search", shared.query.lock().unwrap().is_empty(), "");

    // Context chip: when the app in front names a service, the list narrows to it, and Backspace widens it.
    target.clear();
    unsafe { SetWindowTextW(target.top, util::wide("GitHub - Sign in to GitHub").as_ptr()) };
    pause(300);
    typing::chord_as_user(&[VK_CONTROL, VK_MENU], VK_P);
    wait_until(6_000, || shared.visible.load(Ordering::SeqCst) && shared.rows.lock().unwrap().len() >= 2);
    let chip = shared.chip.lock().unwrap().clone();
    let narrowed = shared.rows.lock().unwrap().clone();
    r.check("a window titled for a service narrows the list and shows a chip", chip.as_deref() == Some("github") && narrowed.len() == 2 && narrowed.iter().all(|t| t.starts_with("GitHub")), format!("chip {chip:?}, rows {narrowed:?}"));
    typing::tap_as_user(VK_BACK);
    let widened = wait_until(3_000, || shared.chip.lock().unwrap().is_none() && shared.rows.lock().unwrap().len() == entries.len().min(6));
    r.check("Backspace on an empty search drops the chip and shows every login", widened, format!("rows {:?}", shared.rows.lock().unwrap()));

    // Reveal (Ctrl+R) shows the highlighted password; again hides it.
    typing::chord_as_user(&[VK_CONTROL], 0x52);
    let shown = wait_until(5_000, || shared.trailing.lock().unwrap().first().map(|t| t == &cred.password).unwrap_or(false));
    r.check("Ctrl+R reveals the highlighted password (the others stay masked)", shown && shared.trailing.lock().unwrap().iter().skip(1).all(|t| t.chars().all(|c| c == '\u{2022}')), "");
    typing::chord_as_user(&[VK_CONTROL], 0x52);
    r.check("Ctrl+R again hides it", wait_until(3_000, || shared.trailing.lock().unwrap().first().map(|t| t.chars().all(|c| c == '\u{2022}')).unwrap_or(false)), "");
    typing::tap_as_user(VK_ESCAPE);
    wait_until(3_000, || !shared.visible.load(Ordering::SeqCst));

    // Ctrl+U types only the username.
    unsafe { SetWindowTextW(target.top, util::wide("Untitled - Notepad").as_ptr()) };
    target.clear();
    typing::chord_as_user(&[VK_CONTROL, VK_MENU], VK_P);
    wait_until(6_000, || shared.visible.load(Ordering::SeqCst) && shared.rows.lock().unwrap().len() >= 3);
    typing::chord_as_user(&[VK_CONTROL], 0x55);
    r.check("Ctrl+U types only the username", wait_until(10_000, || target.text() == cred.username), format!("typed {} characters", target.text().chars().count()));

    // Ctrl+C copies the password (marked transient) and clears it again.
    target.clear();
    let _ = clipboard::set_text(original);
    typing::chord_as_user(&[VK_CONTROL, VK_MENU], VK_P);
    wait_until(6_000, || shared.visible.load(Ordering::SeqCst) && shared.rows.lock().unwrap().len() >= 3);
    typing::chord_as_user(&[VK_CONTROL], 0x43);
    let copied = wait_until(5_000, || clipboard::read_text().as_deref() == Some(cred.password.as_str()));
    r.check("Ctrl+C puts the password on the clipboard", copied, "");
    let marked = clipboard::formats().map(|f| f.iter().any(|n| n == "CanIncludeInClipboardHistory")).unwrap_or(false);
    r.check("...marked so clipboard history skips it", marked, "");
    r.check("...and it is cleared again after the timeout", wait_until(8_000, || clipboard::read_text().as_deref() != Some(cred.password.as_str())), format!("clipboard now {:?}", clipboard::read_text().map(|t| t.len())));
    let _ = clipboard::set_text(original);

    // Tab: username, Tab, password.
    target.clear();
    typing::chord_as_user(&[VK_CONTROL, VK_MENU], VK_P);
    wait_until(6_000, || shared.visible.load(Ordering::SeqCst) && shared.rows.lock().unwrap().len() >= 3);
    typing::tap_as_user(VK_TAB);
    let expect = format!("{}\t{}", cred.username, cred.password);
    r.check("Tab types the username, a Tab, then the password", wait_until(10_000, || target.text() == expect), format!("typed {} characters", target.text().chars().count()));

    // ---- C. Ctrl+Alt+V: paste the newest clip from another device ----------------------------------------------
    target.clear();
    let _ = clipboard::set_text(original);
    typing::chord_as_user(&[VK_CONTROL, VK_MENU], VK_V);
    let ok = wait_until(8_000, || target.text() == newest_remote);
    r.check("Ctrl+Alt+V pastes the newest clip from another device", ok, format!("target {:?}, expected {:?}", target.text(), newest_remote));
    r.check("...and restores the clipboard", wait_until(4_000, || clipboard::read_text().as_deref() == Some(original)), format!("{:?}", clipboard::read_text()));

    drop(target);
    r.write();
    println!("[selftest] {} failed, report at {}", r.failed(), out.join("selftest-report.json").display());
    if r.failed() == 0 {
        0
    } else {
        1
    }
}

/// Where did the popup go relative to the caret (or whichever fallback applied)?
fn placement_checks(shared: &Arc<Shared>, r: &mut Report, before: &util::Front) {
    let Some(p) = shared.placement.lock().unwrap().clone() else {
        r.check("popup placement recorded", false, "none");
        return;
    };
    r.info("anchor", format!("kind {:?}, rect {:?}, popup at ({}, {}) size {}x{}", p.anchor.map(|a| a.kind), p.anchor.map(|a| a.rect), p.origin.x, p.origin.y, p.size.w, p.size.h));
    let actual = popup_rect(shared);
    r.check("popup window is where the placement said", actual.map(|a| (a.left, a.top) == (p.origin.x, p.origin.y)).unwrap_or(false), format!("{actual:?}"));
    if let (Some(a), Some(caret)) = (p.anchor, before.caret) {
        if a.kind == hush_win_core::geometry::AnchorKind::Caret {
            let below = (p.origin.y - caret.bottom).abs() <= 12;
            let above = (caret.top - (p.origin.y + p.size.h)).abs() <= 12;
            r.check("popup opens at the text caret (just below it, or just above if there is no room)", below || above, format!("caret {caret:?}, popup top {}", p.origin.y));
            r.check("popup's left edge lines up with the caret", (p.origin.x - caret.left).abs() <= 12 || p.origin.x == 8, format!("caret x {}, popup x {}", caret.left, p.origin.x));
        } else {
            r.info("anchor fallback", format!("the target reported no usable caret; the picker fell back to {:?}", a.kind));
        }
    } else {
        r.info("anchor fallback", format!("the target reported no caret; the picker used {:?}", p.anchor.map(|a| a.kind)));
    }
}

/// No injected input available: still open both pickers and verify the window and its rendering.
fn open_without_input(shared: &Arc<Shared>, out: &std::path::Path, r: &mut Report, _logins: &usize) {
    for (mode, name) in [(hush_win_core::keys::Mode::Clips, "clips-picker.png"), (hush_win_core::keys::Mode::Passwords, "credentials-picker.png")] {
        let fg0 = util::foreground();
        app::on_ui(move |c| c.present(mode));
        let opened = wait_until(6_000, || shared.visible.load(Ordering::SeqCst));
        r.check("picker opens (called directly, not by hotkey)", opened, "");
        wait_until(6_000, || !shared.rows.lock().unwrap().is_empty());
        r.check("picker did not change the foreground window", util::foreground() == fg0, "");
        let ex = unsafe { GetWindowLongPtrW(hwnd_of(shared), GWL_EXSTYLE) } as u32;
        let want = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        r.check("popup extended styles", ex & want == want, format!("0x{ex:08x}"));
        let aff = affinity(shared);
        r.check("capture exclusion on", aff == 0x11, format!("0x{aff:x}"));
        screenshot(shared, out, name, r);
        app::on_ui(|c| c.hide());
        wait_until(3_000, || !shared.visible.load(Ordering::SeqCst));
    }
}

/// What we write to the clipboard must be marked transient, and an image must go out in the formats other
/// apps look for. Needs only the clipboard, not an interactive desktop.
fn clipboard_format_checks(r: &mut Report) {
    let saved = clipboard::snapshot().ok();
    let text = hush_client::models::ClipContent { id: "t1".into(), mime: "text/plain".into(), name: None, data: b"hello".to_vec() };
    match clipboard::write_clip(&text, true).and_then(|_| clipboard::formats()) {
        Ok(f) => {
            r.check("a pasted clip is marked ExcludeClipboardContentFromMonitorProcessing", f.iter().any(|n| n == "ExcludeClipboardContentFromMonitorProcessing"), format!("{f:?}"));
            r.check("...and CanIncludeInClipboardHistory (0, so Win+V history skips it)", f.iter().any(|n| n == "CanIncludeInClipboardHistory"), "");
            r.check("...and CanUploadToCloudClipboard", f.iter().any(|n| n == "CanUploadToCloudClipboard"), "");
            r.check("text goes out as CF_UNICODETEXT", clipboard::read_text().as_deref() == Some("hello"), "");
        }
        Err(e) => {
            r.check("clipboard is writable", false, e);
        }
    }
    // A tiny PNG.
    let mut png_bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png_bytes, 2, 2);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&[255u8; 16]).unwrap();
    }
    let img = hush_client::models::ClipContent { id: "i1".into(), mime: "image/png".into(), name: None, data: png_bytes };
    match clipboard::write_clip(&img, true).and_then(|_| clipboard::formats()) {
        Ok(f) => {
            r.check("an image goes out as PNG and CF_DIBV5", f.iter().any(|n| n == "PNG") && f.iter().any(|n| n == "#17"), format!("{f:?}"));
        }
        Err(e) => {
            r.check("an image can be written", false, e);
        }
    }
    // A non-text clipboard must survive a paste: snapshot it, put text there, restore it.
    if clipboard::write_clip(&img, false).is_ok() {
        let before = clipboard::formats().unwrap_or_default();
        match clipboard::snapshot() {
            Ok(snap) => {
                let _ = clipboard::write_clip(&text, true);
                let _ = clipboard::restore(&snap);
                let after = clipboard::formats().unwrap_or_default();
                let keeps = ["PNG", "#17"].iter().all(|f| after.iter().any(|n| n == f));
                r.check("an image on the clipboard is put back after a paste", keeps, format!("before {before:?}, after {after:?}"));
            }
            Err(e) => {
                r.check("the clipboard can be snapshotted", false, e);
            }
        }
    }
    let file = hush_client::models::ClipContent { id: "f1".into(), mime: "application/pdf".into(), name: Some("invoice-2026-11.pdf".into()), data: b"%PDF-1.4 demo".to_vec() };
    match clipboard::write_clip(&file, true).and_then(|_| clipboard::formats()) {
        Ok(f) => {
            r.check("a file goes out as CF_HDROP", f.iter().any(|n| n == "#15"), format!("{f:?}"));
            r.check("...with its real name on disk", std::env::temp_dir().join("hush-paste").join("invoice-2026-11.pdf").exists(), "");
        }
        Err(e) => {
            r.check("a file can be written", false, e);
        }
    }
    let _ = display::size(1);
    match saved {
        Some(s) => {
            let _ = clipboard::restore(&s);
        }
        None => {
            let _ = clipboard::set_text("");
        }
    }
}
