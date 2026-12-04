//! The Hush engine as a library, so it can be embedded and tested with several instances in-process.

pub mod clipboard;
pub mod daemon;
pub mod discovery;
pub mod error;
pub mod ipc;
pub mod paths;
pub mod proto;

pub use daemon::{sas, Config, Daemon};
pub use error::{Error, Result};
