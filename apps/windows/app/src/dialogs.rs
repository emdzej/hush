//! The standard Windows "open" and "save" file dialogs (comdlg32). They are modal and run on the calling
//! thread, so call them from the UI thread; the window stays frozen while one is open, as usual on Windows.

use crate::util::wide;
use std::path::PathBuf;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Controls::Dialogs::*;

/// `filters` are pairs like `("Hush backups", "*.hush")`; the first is the default.
fn filter_string(filters: &[(&str, &str)]) -> Vec<u16> {
    let mut out: Vec<u16> = Vec::new();
    for (name, pattern) in filters {
        out.extend(name.encode_utf16());
        out.push(0);
        out.extend(pattern.encode_utf16());
        out.push(0);
    }
    out.extend(wide("All files"));
    out.extend(wide("*.*"));
    out.push(0); // the list ends with an empty string
    out
}

fn run(owner: HWND, title: &str, filters: &[(&str, &str)], default_name: &str, ext: &str, save: bool) -> Option<PathBuf> {
    let mut buf = vec![0u16; 4096];
    for (i, c) in default_name.encode_utf16().take(buf.len() - 1).enumerate() {
        buf[i] = c;
    }
    let filter = filter_string(filters);
    let title_w = wide(title);
    let ext_w = wide(ext);
    unsafe {
        let mut ofn: OPENFILENAMEW = std::mem::zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = owner;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.nFilterIndex = 1;
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        ofn.lpstrTitle = title_w.as_ptr();
        if !ext.is_empty() {
            ofn.lpstrDefExt = ext_w.as_ptr();
        }
        ofn.Flags = OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST };
        let ok = if save { GetSaveFileNameW(&mut ofn) } else { GetOpenFileNameW(&mut ofn) };
        if ok == 0 {
            return None; // cancelled (or an error; the caller treats both as "nothing chosen")
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..end])))
    }
}

pub fn open_file(owner: Option<HWND>, title: &str, filters: &[(&str, &str)]) -> Option<PathBuf> {
    run(owner.unwrap_or(null_mut()), title, filters, "", "", false)
}

pub fn save_file(owner: Option<HWND>, title: &str, filters: &[(&str, &str)], default_name: &str, ext: &str) -> Option<PathBuf> {
    run(owner.unwrap_or(null_mut()), title, filters, default_name, ext, true)
}
