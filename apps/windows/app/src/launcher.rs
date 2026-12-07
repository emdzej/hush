//! Make sure a `hushd` is running for this user: start the one next to this exe if not. Only debug builds fall
//! back to PATH; a release never starts some other `hushd` (or one in the current folder) it happens to find (L13).

use hush_client::Client;
use std::os::windows::process::CommandExt;
use std::time::Duration;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;

pub fn find_hushd() -> std::path::PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("hushd.exe");
            if p.exists() {
                return p;
            }
        }
    }
    if cfg!(debug_assertions) {
        return "hushd".into(); // resolved through PATH, for development
    }
    // Nothing next to the exe: name the expected place, so the error says where it was looked for.
    std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("hushd.exe"))).unwrap_or_else(|| "hushd.exe".into())
}

pub async fn ensure_daemon(client: &Client) -> Result<(), String> {
    if client.is_up().await {
        return Ok(());
    }
    let path = find_hushd();
    std::process::Command::new(&path)
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start hushd ({}): {e}", path.display()))?;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if client.is_up().await {
            return Ok(());
        }
    }
    Err("hushd was started but is not answering".into())
}
