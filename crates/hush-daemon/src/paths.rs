use std::path::PathBuf;

/// Default per-user data directory.
pub fn default_data_dir() -> PathBuf {
    if let Ok(p) = std::env::var("HUSH_HOME") {
        return PathBuf::from(p);
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Hush")
    } else if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or(home).join("Hush")
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share")).join("hush")
    }
}

/// Where `hushd` listens for local control: a socket file in the data directory on Unix, a per-data-dir
/// named pipe on Windows.
pub fn socket_path(data_dir: &std::path::Path) -> PathBuf {
    if cfg!(windows) {
        use sha2::{Digest, Sha256};
        let h = hex::encode(&Sha256::digest(data_dir.to_string_lossy().as_bytes())[..6]);
        PathBuf::from(format!(r"\\.\pipe\hush-{h}"))
    } else {
        data_dir.join("hushd.sock")
    }
}
