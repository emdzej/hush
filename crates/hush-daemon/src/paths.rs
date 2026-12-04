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

pub fn socket_path(data_dir: &std::path::Path) -> PathBuf {
    data_dir.join("hushd.sock")
}
