//! The Hush engine as a library, so it can be embedded and tested with several instances in-process.

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
pub mod ble;
pub mod backup;
pub mod clipboard;
pub mod daemon;
pub mod discovery;
pub mod error;
pub mod ipc;
pub mod paths;
pub mod presence;
pub mod proto;

pub use daemon::{join_commit, sas, Config, Daemon};
pub use error::{Error, Result};
