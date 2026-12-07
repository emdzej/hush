//! The Windows clipboard: put a clip on it for pasting, then put back whatever was there.
//!
//! What we write is marked so clipboard history (Win+V), cloud clipboard and well-behaved clipboard
//! managers skip it; it is a transient hand-off, not something the user copied.

use hush_client::models::ClipContent;
use hush_win_core::display::{kind, Kind};
use hush_win_core::formats::{extension, hdrop, png_to_dibv5};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{GlobalFree, HANDLE};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;

const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const CF_DIBV5: u32 = 17;

fn wide(s: &str) -> Vec<u16> {
    crate::util::wide(s)
}

/// Clipboard formats we never copy back: handles to GDI objects, not memory.
fn is_handle_format(f: u32) -> bool {
    matches!(f, 2 | 3 | 9 | 14 | 0x0082 | 0x0083 | 0x008E | 0x008F) || (0x0200..=0x03FF).contains(&f)
}

struct Open;

impl Open {
    fn new() -> Result<Open, String> {
        for _ in 0..40 {
            if unsafe { OpenClipboard(null_mut()) } != 0 {
                return Ok(Open);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Err("the clipboard is busy".into())
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

unsafe fn set_bytes(format: u32, bytes: &[u8]) -> Result<(), String> {
    let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1));
    if h.is_null() {
        return Err("out of memory".into());
    }
    let p = GlobalLock(h) as *mut u8;
    if p.is_null() {
        GlobalFree(h);
        return Err("cannot lock memory".into());
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
    GlobalUnlock(h);
    if SetClipboardData(format, h as HANDLE).is_null() {
        GlobalFree(h);
        return Err(format!("SetClipboardData({format}) failed"));
    }
    Ok(())
}

pub fn register(name: &str) -> u32 {
    unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) }
}

pub fn format_name(f: u32) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClipboardFormatNameW(f, buf.as_mut_ptr(), buf.len() as i32) };
    if n > 0 {
        String::from_utf16_lossy(&buf[..n as usize])
    } else {
        format!("#{f}")
    }
}

/// Every format currently on the clipboard, by name.
pub fn formats() -> Result<Vec<String>, String> {
    let _c = Open::new()?;
    let mut out = Vec::new();
    let mut f = 0u32;
    loop {
        f = unsafe { EnumClipboardFormats(f) };
        if f == 0 {
            break;
        }
        out.push(format_name(f));
    }
    Ok(out)
}

#[derive(Clone, Default)]
pub struct Saved(Vec<(u32, Vec<u8>)>);

/// Copy everything on the clipboard (memory formats only) so it can be put back.
pub fn snapshot() -> Result<Saved, String> {
    let _c = Open::new()?;
    let mut items = Vec::new();
    let mut f = 0u32;
    unsafe {
        loop {
            f = EnumClipboardFormats(f);
            if f == 0 {
                break;
            }
            if is_handle_format(f) {
                continue;
            }
            let h = GetClipboardData(f);
            if h.is_null() {
                continue;
            }
            let size = GlobalSize(h as _);
            let p = GlobalLock(h as _) as *const u8;
            if p.is_null() || size == 0 {
                continue;
            }
            items.push((f, std::slice::from_raw_parts(p, size).to_vec()));
            GlobalUnlock(h as _);
        }
    }
    Ok(Saved(items))
}

pub fn restore(saved: &Saved) -> Result<(), String> {
    let _c = Open::new()?;
    unsafe {
        EmptyClipboard();
        for (f, bytes) in &saved.0 {
            set_bytes(*f, bytes)?;
        }
    }
    Ok(())
}

pub fn read_text() -> Option<String> {
    let _c = Open::new().ok()?;
    unsafe {
        let h = GetClipboardData(CF_UNICODETEXT);
        if h.is_null() {
            return None;
        }
        let p = GlobalLock(h as _) as *const u16;
        if p.is_null() {
            return None;
        }
        let mut len = 0;
        while *p.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
        GlobalUnlock(h as _);
        Some(s)
    }
}

/// Replace the clipboard with plain text (the self-test uses this to set a known "user" clipboard).
pub fn set_text(text: &str) -> Result<(), String> {
    let _c = Open::new()?;
    unsafe {
        EmptyClipboard();
        let w = wide(text);
        set_bytes(CF_UNICODETEXT, std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2))
    }
}

/// Mark the clipboard content as transient: no history, no cloud sync, no monitoring by clipboard managers.
unsafe fn mark_transient() -> Result<(), String> {
    let one = 1u32.to_le_bytes();
    let zero = 0u32.to_le_bytes();
    set_bytes(register("ExcludeClipboardContentFromMonitorProcessing"), &one)?;
    set_bytes(register("CanIncludeInClipboardHistory"), &zero)?;
    set_bytes(register("CanUploadToCloudClipboard"), &zero)
}

/// File clips are pasted from here, and kept only long enough for the app they went into to read them (L20).
pub fn paste_dir() -> std::path::PathBuf {
    std::env::temp_dir().join("hush-paste")
}

/// Removes pasted files older than `age` (zero: all of them). Run before each file paste and at start.
pub fn prune_paste_dir(age: std::time::Duration) {
    let Ok(rd) = std::fs::read_dir(paste_dir()) else { return };
    let now = std::time::SystemTime::now();
    for e in rd.flatten() {
        let old = e.metadata().and_then(|m| m.modified()).map(|m| now.duration_since(m).unwrap_or_default() >= age).unwrap_or(true);
        if old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Put a clip on the clipboard for a paste: text as text, PNG as PNG + DIBV5, anything else as a file.
/// `transient` marks it as a hand-off (a paste) that history and cloud sync should skip; a deliberate
/// "copy this" from the tray passes false.
pub fn write_clip(c: &ClipContent, transient: bool) -> Result<(), String> {
    let drop_file = |c: &ClipContent| -> Result<std::path::PathBuf, String> {
        let dir = paste_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        prune_paste_dir(std::time::Duration::from_secs(600));
        // Keep the real name when there is one (without any path), else an id-based one.
        let name = c
            .name
            .as_deref()
            .and_then(|n| std::path::Path::new(n).file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("hush-{}.{}", &c.id[..c.id.len().min(8)], extension(&c.mime)));
        let path = dir.join(name);
        std::fs::write(&path, &c.data).map_err(|e| e.to_string())?;
        Ok(path)
    };

    let _c = Open::new()?;
    unsafe {
        EmptyClipboard();
        match kind(&c.mime) {
            Kind::Text => {
                let text = String::from_utf8_lossy(&c.data).into_owned();
                let w = wide(&text);
                set_bytes(CF_UNICODETEXT, std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2))?;
            }
            Kind::Image if c.mime == "image/png" => {
                set_bytes(register("PNG"), &c.data)?;
                if let Some(dib) = png_to_dibv5(&c.data) {
                    set_bytes(CF_DIBV5, &dib)?;
                }
            }
            _ => {
                let path = drop_file(c)?;
                set_bytes(CF_HDROP, &hdrop(&path.to_string_lossy()))?;
            }
        }
        if transient {
            mark_transient()?;
        }
    }
    Ok(())
}

/// Copy a password or code: hushd places it, so its clipboard watcher never records it as a clip (marked for
/// clipboard history, cloud sync and monitors, and cleared after `clear_after`). Without a reachable hushd the
/// app copies it itself, which is just as safe: then nothing is watching the clipboard to record it.
pub async fn copy_secret_via(client: &hush_client::Client, secret: &str, clear_after: std::time::Duration) -> Result<(), String> {
    if client.copy_secret(secret, clear_after).await.is_ok() {
        return Ok(());
    }
    let s = secret.to_owned();
    tokio::task::spawn_blocking(move || copy_secret(&s, clear_after)).await.map_err(|e| e.to_string())?
}

/// Copy a secret for a short time and clear it afterwards, unless something else was copied meanwhile.
pub fn copy_secret(secret: &str, clear_after: std::time::Duration) -> Result<(), String> {
    {
        let _c = Open::new()?;
        unsafe {
            EmptyClipboard();
            let w = wide(secret);
            set_bytes(CF_UNICODETEXT, std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2))?;
            mark_transient()?;
        }
        // `_c` closes the clipboard here, and closing can advance the sequence number.
    }
    // Take the number only now that our own write is completely finished: it must change only if something
    // *else* is copied afterwards (found on a real Windows runner: reading it before the close never matched).
    let seq = unsafe { GetClipboardSequenceNumber() };
    std::thread::spawn(move || {
        std::thread::sleep(clear_after);
        if unsafe { GetClipboardSequenceNumber() } == seq {
            if let Ok(_c) = Open::new() {
                unsafe { EmptyClipboard() };
            }
        }
    });
    Ok(())
}
