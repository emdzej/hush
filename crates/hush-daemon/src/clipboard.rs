//! System clipboard watcher and writer.
//!
//! Polls the clipboard (every 400 ms) and records new text as a clip. What is on the clipboard at
//! startup is *not* recorded, and clips from other devices are never written to the clipboard
//! except by an explicit paste.
//!
//! TODO: honour "concealed" pasteboard flags (macOS `org.nspasteboard.ConcealedType`, Windows
//! `ExcludeClipboardContentFromMonitorProcessing`, Android sensitive flag) and a per-app deny list.
//! Until then, use `hush pause` while copying anything sensitive.

use crate::daemon::Daemon;
use sha2::{Digest, Sha256};
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::Duration;

/// Hash of the text we last saw or wrote, so our own writes are not recaptured.
static LAST: Mutex<Option<[u8; 32]>> = Mutex::new(None);

fn hash(t: &str) -> [u8; 32] {
    Sha256::digest(t.as_bytes()).into()
}

pub fn spawn(d: Daemon) {
    let handle = tokio::runtime::Handle::current();
    std::thread::spawn(move || {
        let _guard = handle.enter();
        let Ok(mut cb) = arboard::Clipboard::new() else {
            eprintln!("clipboard unavailable; clip capture is off");
            return;
        };
        if let Ok(t) = cb.get_text() {
            *LAST.lock().unwrap() = Some(hash(&t)); // ignore whatever was already there
        }
        loop {
            std::thread::sleep(Duration::from_millis(400));
            let Ok(t) = cb.get_text() else { continue };
            if t.is_empty() {
                continue;
            }
            let h = hash(&t);
            {
                let mut last = LAST.lock().unwrap();
                if *last == Some(h) {
                    continue;
                }
                *last = Some(h);
            }
            if d.initialized() && !d.inner.paused.load(Ordering::Relaxed) {
                let _ = d.clip_capture(t.as_bytes(), "text/plain", false);
            }
        }
    });
}

/// Put text on the local clipboard (explicit paste of a clip from any device).
pub fn set_text(text: &str) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    *LAST.lock().unwrap() = Some(hash(text));
    cb.set_text(text.to_owned()).map_err(|e| e.to_string())
}
