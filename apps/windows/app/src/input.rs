//! Global hotkeys and the keyboard hook that feeds the popup.
//!
//! One dedicated thread owns both, because `RegisterHotKey` posts `WM_HOTKEY` to the registering thread's
//! queue and a low-level hook only runs while its installing thread pumps messages. The hook exists *only*
//! while a popup is visible: it is installed when the popup opens and removed when it closes.

use hush_win_core::keys::{self, Key, Mods};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// `dwExtraInfo` on every event this app injects, so its own hook never swallows its own paste or typing.
pub const MAGIC: usize = 0x4855_5348; // "HUSH"

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hotkey {
    PasteNewest,
    ClipsPicker,
    Passwords,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputEvent {
    Hotkey(Hotkey),
    Key(Key, Mods),
}

const M_HOOK_ON: u32 = WM_APP + 1;
const M_HOOK_OFF: u32 = WM_APP + 2;

/// (id, name, modifiers, virtual key). Ctrl+Alt+V, Ctrl+Alt+Shift+V, Ctrl+Alt+P.
const HOTKEYS: [(i32, Hotkey, &str, u32, u32); 3] = [
    (1, Hotkey::PasteNewest, "Ctrl+Alt+V", MOD_CONTROL | MOD_ALT, 0x56),
    (2, Hotkey::ClipsPicker, "Ctrl+Alt+Shift+V", MOD_CONTROL | MOD_ALT | MOD_SHIFT, 0x56),
    (3, Hotkey::Passwords, "Ctrl+Alt+P", MOD_CONTROL | MOD_ALT, 0x50),
];

static TX: Mutex<Option<Sender<InputEvent>>> = Mutex::new(None);
static HOOK: AtomicUsize = AtomicUsize::new(0);
/// Keys whose key-down we swallowed: their key-up is swallowed too, so the app behind never sees half a press.
static SWALLOWED: Mutex<[bool; 256]> = Mutex::new([false; 256]);

pub struct InputThread {
    tid: u32,
    /// Hotkeys another program already owns.
    pub failed: Vec<&'static str>,
}

impl InputThread {
    pub fn start(tx: Sender<InputEvent>) -> Result<Self, String> {
        *TX.lock().unwrap() = Some(tx);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<(u32, Vec<&'static str>)>();
        std::thread::Builder::new()
            .name("hush-input".into())
            .spawn(move || unsafe { run(ready_tx) })
            .map_err(|e| e.to_string())?;
        let (tid, failed) = ready_rx.recv_timeout(std::time::Duration::from_secs(5)).map_err(|_| "input thread did not start".to_string())?;
        Ok(Self { tid, failed })
    }

    /// Install or remove the keyboard hook (asynchronously, on the input thread).
    pub fn set_hook(&self, on: bool) {
        unsafe { PostThreadMessageW(self.tid, if on { M_HOOK_ON } else { M_HOOK_OFF }, 0, 0) };
    }
}

unsafe fn run(ready: Sender<(u32, Vec<&'static str>)>) {
    let mut msg: MSG = std::mem::zeroed();
    PeekMessageW(&mut msg, null_mut(), WM_USER, WM_USER, PM_NOREMOVE); // make sure this thread has a queue
    let mut failed = Vec::new();
    for (id, _, name, mods, vk) in HOTKEYS {
        if RegisterHotKey(null_mut(), id, mods | MOD_NOREPEAT, vk) == 0 {
            failed.push(name);
        }
    }
    let _ = ready.send((GetCurrentThreadId(), failed));
    loop {
        let r = GetMessageW(&mut msg, null_mut(), 0, 0);
        if r <= 0 {
            break;
        }
        match msg.message {
            WM_HOTKEY => {
                if let Some((_, hk, ..)) = HOTKEYS.iter().find(|h| h.0 == msg.wParam as i32) {
                    emit(InputEvent::Hotkey(*hk));
                }
            }
            M_HOOK_ON => install(),
            M_HOOK_OFF => uninstall(),
            _ => {}
        }
    }
    uninstall();
}

fn emit(e: InputEvent) {
    if let Some(tx) = TX.lock().unwrap().as_ref() {
        let _ = tx.send(e);
    }
}

unsafe fn install() {
    if HOOK.load(Ordering::SeqCst) != 0 {
        return;
    }
    let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), GetModuleHandleW(std::ptr::null()), 0);
    if !h.is_null() {
        INSTALLS.fetch_add(1, Ordering::Relaxed);
    }
    HOOK.store(h as usize, Ordering::SeqCst);
    *SWALLOWED.lock().unwrap() = [false; 256];
}

unsafe fn uninstall() {
    let h = HOOK.swap(0, Ordering::SeqCst);
    if h != 0 {
        UnhookWindowsHookEx(h as _);
    }
}

pub fn hook_installed() -> bool {
    HOOK.load(Ordering::SeqCst) != 0
}

fn down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) < 0 }
}

fn current_mods() -> Mods {
    Mods { ctrl: down(VK_CONTROL), alt: down(VK_MENU), shift: down(VK_SHIFT), win: down(VK_LWIN) || down(VK_RWIN) }
}

fn is_modifier(vk: u32) -> bool {
    matches!(
        vk as u16,
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_MENU | VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN
            | VK_CAPITAL | VK_NUMLOCK | VK_SCROLL
    )
}

/// What a key means to the popup. Letters and digits under Ctrl are taken straight from the virtual key so
/// Ctrl+R is always 'r'; anything else is asked of the keyboard layout (without disturbing dead-key state).
fn translate(vk: u32, scan: u32, m: Mods) -> Key {
    match vk as u16 {
        VK_UP => return Key::Up,
        VK_DOWN => return Key::Down,
        VK_LEFT => return Key::Left,
        VK_RIGHT => return Key::Right,
        VK_ESCAPE => return Key::Escape,
        VK_RETURN => return Key::Enter,
        VK_TAB => return Key::Tab,
        VK_BACK => return Key::Backspace,
        _ => {}
    }
    if vk as u16 == VK_PACKET {
        // On-screen keyboards, remote-desktop and input-method tools deliver a character as a "packet":
        // the UTF-16 unit rides in the scan-code field.
        return char::from_u32(scan).map(Key::Char).unwrap_or(Key::Other);
    }
    if m.ctrl && !m.alt {
        if let 0x30..=0x39 | 0x41..=0x5A = vk {
            return Key::Char((vk as u8 as char).to_ascii_lowercase());
        }
    }
    unsafe {
        let mut state = [0u8; 256];
        if m.shift {
            state[VK_SHIFT as usize] = 0x80;
        }
        if m.ctrl && m.alt {
            // AltGr
            state[VK_CONTROL as usize] = 0x80;
            state[VK_MENU as usize] = 0x80;
        }
        if GetKeyState(VK_CAPITAL as i32) & 1 != 0 {
            state[VK_CAPITAL as usize] = 1;
        }
        let tid = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
        let layout = GetKeyboardLayout(tid);
        let mut buf = [0u16; 8];
        // Flag 0x4: do not change the keyboard state (so a typed dead key is not consumed by asking).
        let n = ToUnicodeEx(vk, scan, state.as_ptr(), buf.as_mut_ptr(), buf.len() as i32, 0x4, layout);
        if n >= 1 {
            if let Some(Ok(c)) = char::decode_utf16(buf[..n as usize].iter().copied()).next() {
                return Key::Char(c);
            }
        }
    }
    Key::Other
}

/// Diagnostics for the tests: key-downs the hook saw, how many it swallowed, and the last one (vk << 8 | mods).
pub static SEEN: AtomicUsize = AtomicUsize::new(0);
pub static SWALLOWED_N: AtomicUsize = AtomicUsize::new(0);
pub static LAST: AtomicUsize = AtomicUsize::new(0);
/// Key events the controller received on the UI thread.
pub static HANDLED: AtomicUsize = AtomicUsize::new(0);
/// Every call of the hook procedure (key-ups too), and every install.
pub static CALLS: AtomicUsize = AtomicUsize::new(0);
pub static INSTALLS: AtomicUsize = AtomicUsize::new(0);

pub fn diag() -> String {
    let last = LAST.load(Ordering::Relaxed);
    format!(
        "hook installed {}x, called {}x, thread hook called {}x, saw {} key-downs, swallowed {}",
        INSTALLS.load(Ordering::Relaxed),
        CALLS.load(Ordering::Relaxed),
        THREAD_CALLS.load(Ordering::Relaxed),
        SEEN.load(Ordering::Relaxed),
        SWALLOWED_N.load(Ordering::Relaxed),
    ) + &format!(
        ", controller handled {}, last vk 0x{:02x} mods c{}a{}s{}w{}",
        HANDLED.load(Ordering::Relaxed),
        last >> 8,
        last & 1,
        last >> 1 & 1,
        last >> 2 & 1,
        last >> 3 & 1
    )
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = &*(lparam as *const KBDLLHOOKSTRUCT);
        CALLS.fetch_add(1, Ordering::Relaxed);
        if wparam as u32 == WM_KEYDOWN || wparam as u32 == WM_SYSKEYDOWN {
            SEEN.fetch_add(1, Ordering::Relaxed);
        }
        // Our own injected input (Ctrl+V, typed passwords) must pass straight through.
        if k.dwExtraInfo != MAGIC {
            let w = wparam as u32;
            let is_down = w == WM_KEYDOWN || w == WM_SYSKEYDOWN;
            let is_up = w == WM_KEYUP || w == WM_SYSKEYUP;
            if (is_down && key_down(k.vkCode, k.scanCode)) || (is_up && key_up(k.vkCode)) {
                return 1;
            }
        }
    }
    CallNextHookEx(HOOK.load(Ordering::SeqCst) as _, code, wparam, lparam)
}

/// A key went down while a popup is open: true when the popup takes it (and the app behind must not see it).
fn key_down(vk: u32, scan: u32) -> bool {
    if vk as usize >= 256 || is_modifier(vk) {
        return false;
    }
    let mods = current_mods();
    // Our own hotkeys keep working while a popup is open (to switch pickers or close it).
    if mods.ctrl && mods.alt && HOTKEYS.iter().any(|h| h.4 == vk) {
        return false;
    }
    let key = translate(vk, scan, mods);
    let m = (mods.ctrl as usize) | (mods.alt as usize) << 1 | (mods.shift as usize) << 2 | (mods.win as usize) << 3;
    LAST.store((vk as usize) << 8 | m, Ordering::Relaxed);
    if keys::swallow(key, mods, false) {
        SWALLOWED_N.fetch_add(1, Ordering::Relaxed);
        SWALLOWED.lock().unwrap()[vk as usize] = true;
        emit(InputEvent::Key(key, mods));
        return true;
    }
    false
}

/// The key-up of a key whose key-down the popup took is taken too.
fn key_up(vk: u32) -> bool {
    if vk as usize >= 256 {
        return false;
    }
    let mut s = SWALLOWED.lock().unwrap();
    std::mem::replace(&mut s[vk as usize], false)
}

// ---- the same, for keys going to our own windows ----------------------------------------------------
//
// On the CI runner the low-level hook above was never called while one of this app's own windows (the Hush
// window) was in front: SendInput accepted the keys, the hook was installed (and reinstalled), and it saw
// nothing, so Esc could not close a picker opened over the Hush window. The cause is not known. A thread
// keyboard hook on the UI thread sees exactly the keys that reach our own windows, so the popup gets them
// either way; a key the low-level hook takes never reaches our queue, so nothing is handled twice.

static THREAD_HOOK: AtomicUsize = AtomicUsize::new(0);
pub static THREAD_CALLS: AtomicUsize = AtomicUsize::new(0);

/// Install (on the UI thread) while a popup is visible.
pub fn install_thread_hook() {
    if THREAD_HOOK.load(Ordering::SeqCst) != 0 {
        return;
    }
    let h = unsafe { SetWindowsHookExW(WH_KEYBOARD, Some(thread_hook_proc), null_mut(), GetCurrentThreadId()) };
    THREAD_HOOK.store(h as usize, Ordering::SeqCst);
}

pub fn uninstall_thread_hook() {
    let h = THREAD_HOOK.swap(0, Ordering::SeqCst);
    if h != 0 {
        unsafe { UnhookWindowsHookEx(h as _) };
    }
}

unsafe extern "system" fn thread_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // HC_ACTION only: HC_NOREMOVE is a peek, and the same key comes again when it is really taken.
    if code == HC_ACTION as i32 && GetMessageExtraInfo() as usize != MAGIC {
        THREAD_CALLS.fetch_add(1, Ordering::Relaxed);
        let vk = wparam as u32;
        let scan = ((lparam as usize >> 16) & 0xff) as u32;
        let up = (lparam as usize >> 31) & 1 == 1;
        if (!up && key_down(vk, scan)) || (up && key_up(vk)) {
            return 1;
        }
    }
    CallNextHookEx(THREAD_HOOK.load(Ordering::SeqCst) as _, code, wparam, lparam)
}
