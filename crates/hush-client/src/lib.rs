//! Client side of the `hushd` local control protocol: one JSON request and one JSON reply per line over
//! a Unix socket (Unix) or a named pipe (Windows). Shared by the `hush` CLI and the desktop apps, so they
//! do not need to build the engine (SQLCipher, QUIC) just to talk to it.

pub mod client;
pub mod models;
pub mod paths;
mod protocol;
mod transport;
pub mod wifi;
#[cfg(windows)]
pub mod winsec;
#[cfg(windows)]
mod wlan_win;

pub use client::Client;
pub use protocol::{EntryDto, FieldDto, IpcReq, IpcResp, WifiDto, LOCKED_ERROR};
pub use transport::{call, call_stream, Error};
