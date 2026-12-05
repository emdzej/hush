//! Asking the person at the computer to confirm it is them before hushd unlocks.
//!
//! hushd asks itself, rather than trusting an app to say it asked: any program running as the user can reach the
//! control socket, and could claim the same. A program can still make the prompt appear, but cannot answer it.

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
