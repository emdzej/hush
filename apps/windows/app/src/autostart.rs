//! "Start Hush when I sign in": a value under the per-user `Run` registry key. No administrator rights are
//! needed and nothing outside the current user's hive is touched.

use crate::util::wide;
use std::ptr::null_mut;
use windows_sys::Win32::System::Registry::*;

const KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const NAME: &str = "Hush";

/// The command written to the registry: this exe, started in the background (tray only, no window).
pub fn command_line() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(format!("\"{}\" --background", exe.display()))
}

pub fn is_enabled() -> bool {
    unsafe {
        let key = wide(KEY);
        let name = wide(NAME);
        let mut size = 0u32;
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), &mut size) == 0
    }
}

/// What is registered right now, if anything (for the self-test).
pub fn registered_command() -> Option<String> {
    unsafe {
        let key = wide(KEY);
        let name = wide(NAME);
        let mut size = 0u32;
        if RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), &mut size) != 0 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize / 2) + 1];
        if RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr() as _, &mut size) != 0 {
            return None;
        }
        Some(crate::util::from_wide(&buf))
    }
}

pub fn set(enabled: bool) -> Result<(), String> {
    unsafe {
        let key_name = wide(KEY);
        let name = wide(NAME);
        let mut hkey: HKEY = null_mut();
        let rc = RegOpenKeyExW(HKEY_CURRENT_USER, key_name.as_ptr(), 0, KEY_SET_VALUE, &mut hkey);
        if rc != 0 {
            return Err(format!("cannot open the Run key (error {rc})"));
        }
        let result = if enabled {
            let value = wide(&command_line()?);
            let rc = RegSetValueExW(hkey, name.as_ptr(), 0, REG_SZ, value.as_ptr() as *const u8, (value.len() * 2) as u32);
            if rc == 0 { Ok(()) } else { Err(format!("cannot write the Run value (error {rc})")) }
        } else {
            let rc = RegDeleteValueW(hkey, name.as_ptr());
            // 2 = ERROR_FILE_NOT_FOUND: already off.
            if rc == 0 || rc == 2 { Ok(()) } else { Err(format!("cannot remove the Run value (error {rc})")) }
        };
        RegCloseKey(hkey);
        result
    }
}
