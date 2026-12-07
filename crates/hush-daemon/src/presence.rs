//! Asking the person at the computer to confirm it is them before hushd unlocks.
//!
//! hushd asks itself, rather than trusting an app to say it asked: any program running as the user can reach the
//! control socket, and could claim the same. A program can still make the prompt appear, but cannot answer it.
//!
//! macOS: Touch ID, an Apple Watch or the login password (LocalAuthentication). Windows: Windows Hello (a face,
//! a fingerprint or the PIN). Linux: polkit, through the desktop's authentication agent, with the user's own
//! password (the `pl.emdzej.hush.unlock` action, which the installer adds). [`available`] says whether this machine
//! has the means; hushd locks only then (H2, H6).

use std::sync::Mutex;

/// The process that sent the request being confirmed (Linux: polkit shows the prompt in that process's session).
static REQUESTER: Mutex<Option<u32>> = Mutex::new(None);

/// Record which process asked, just before a request that may need confirming.
pub fn set_requester(pid: Option<u32>) {
    *REQUESTER.lock().unwrap() = pid;
}

#[cfg(target_os = "macos")]
pub fn available() -> bool {
    true
}

/// Ask for Touch ID, an Apple Watch or the login password, with `reason` in the prompt ("hushd is trying to
/// <reason>"). Blocks until answered; false if cancelled, failed or not answered within two minutes.
#[cfg(target_os = "macos")]
pub fn verify(reason: &str) -> bool {
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_foundation::{NSError, NSString};
    use objc2_local_authentication::{LAContext, LAPolicy};

    let reason = if reason.trim().is_empty() { "unlock your passwords" } else { reason };
    let (tx, rx) = std::sync::mpsc::channel::<bool>();
    let reply = RcBlock::new(move |ok: Bool, _err: *mut NSError| {
        let _ = tx.send(ok.as_bool());
    });
    // SAFETY: LAContext is created and used here only. The reply block owns a Sender, which is Send; the system
    // calls it once, on a queue of its own.
    unsafe {
        let ctx = LAContext::new();
        ctx.evaluatePolicy_localizedReason_reply(LAPolicy::DeviceOwnerAuthentication, &NSString::from_str(reason), &reply);
        let ok = rx.recv_timeout(std::time::Duration::from_secs(120)).unwrap_or(false);
        if !ok {
            ctx.invalidate();
        }
        ok
    }
}

/// Windows Hello is set up for this user (a PIN at least).
#[cfg(target_os = "windows")]
pub fn available() -> bool {
    use windows::Security::Credentials::UI::{UserConsentVerifier, UserConsentVerifierAvailability};
    let _ = unsafe { windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED) };
    UserConsentVerifier::CheckAvailabilityAsync()
        .and_then(|op| op.join())
        .map(|a| a == UserConsentVerifierAvailability::Available)
        .unwrap_or(false)
}

/// Ask for Windows Hello with `reason` in the prompt. Blocks until answered; false if cancelled or failed.
#[cfg(target_os = "windows")]
pub fn verify(reason: &str) -> bool {
    use windows::core::{factory, HSTRING};
    use windows::Security::Credentials::UI::{UserConsentVerificationResult, UserConsentVerifier};
    use windows::Win32::System::WinRT::IUserConsentVerifierInterop;
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP};

    let _ = unsafe { windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED) };
    let reason = if reason.trim().is_empty() { "unlock your passwords" } else { reason };
    let text = HSTRING::from(format!("Hush: {reason}"));
    // hushd has no window; the prompt needs an owner to come up in front of, so a hidden one is made for it.
    // SAFETY: plain Win32 calls with valid arguments; the window is destroyed below on every path.
    let Ok(owner) = (unsafe {
        CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, windows::core::w!("STATIC"), windows::core::w!("Hush"), WS_POPUP, 0, 0, 0, 0, None, None, None, None)
    }) else {
        return false;
    };
    let result = (|| -> windows::core::Result<bool> {
        let interop = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
        // SAFETY: `owner` is a live window of this process; `text` outlives the call.
        let op: windows_future::IAsyncOperation<UserConsentVerificationResult> =
            unsafe { interop.RequestVerificationForWindowAsync(owner, &text)? };
        Ok(op.join()? == UserConsentVerificationResult::Verified)
    })();
    unsafe {
        let _ = DestroyWindow(owner);
    }
    result.unwrap_or(false)
}

/// The polkit action hushd asks for, installed by `scripts/install/linux.sh` (or a package) from
/// `apps/linux/data/pl.emdzej.hush.policy`.
#[cfg(all(unix, not(any(target_os = "macos", target_os = "ios", target_os = "android"))))]
const POLKIT_ACTION: &str = "pl.emdzej.hush.unlock";

#[cfg(all(unix, not(any(target_os = "macos", target_os = "ios", target_os = "android"))))]
pub fn available() -> bool {
    let installed = ["/usr/share/polkit-1/actions", "/usr/local/share/polkit-1/actions", "/etc/polkit-1/actions"]
        .iter()
        .any(|d| std::path::Path::new(d).join(format!("{POLKIT_ACTION}.policy")).exists());
    installed && std::process::Command::new("pkcheck").arg("--version").output().map(|o| o.status.success()).unwrap_or(false)
}

/// Ask polkit, which has the session's authentication agent ask for the user's own password, with `reason` shown.
/// The subject is the process that sent the request, so the prompt appears in its session.
#[cfg(all(unix, not(any(target_os = "macos", target_os = "ios", target_os = "android"))))]
pub fn verify(reason: &str) -> bool {
    let pid = REQUESTER.lock().unwrap().unwrap_or_else(std::process::id);
    let reason = if reason.trim().is_empty() { "unlock your passwords" } else { reason };
    let out = std::process::Command::new("pkcheck")
        .args(["--action-id", POLKIT_ACTION, "--process", &pid.to_string(), "--allow-user-interaction"])
        .args(["--detail", "polkit.message", &format!("Hush: {reason}")])
        .stdin(std::process::Stdio::null())
        .output();
    matches!(out, Ok(o) if o.status.success())
}
