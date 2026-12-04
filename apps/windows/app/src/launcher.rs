//! Make sure a `hushd` is running for this user: start the one next to this exe (or on PATH) if not.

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
    "hushd".into() // resolved through PATH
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
