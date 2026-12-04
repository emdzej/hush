//! Wire types of the control protocol. The daemon (`hush-daemon::ipc`) handles exactly these.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcReq {
    Status,
    Init,
    /// Rebuild the identity from its 24-word recovery phrase on a fresh device.
    Restore { phrase: String },
    /// Show the 24-word recovery phrase again. Apps must re-authenticate the user before asking.
    RecoveryPhrase,
    Devices,
    /// Remove a device by name or key prefix.
    DeviceRemove { target: String },
    Peers,
    Discovered,
    PeerAdd { addr: String },
    /// `target` is an address, or the name / key prefix of a discovered device.
    Join { target: String },
    Pending,
    Approve { code: String },
    Deny { code: String },
    ClipSend {
        data: String,
        mime: String,
        #[serde(default)]
        name: Option<String>,
        concealed: bool,
    },
    ClipList { limit: usize },
    /// Fetch a clip's content: by id prefix, or `index` 0 = newest (optionally only other devices' clips).
    ClipGet { id: Option<String>, index: Option<usize>, remote_only: bool, copy: bool },
    ClipPin { id: String, pinned: bool },
    Pause { paused: bool },
    VaultList,
    VaultGet { query: String },
    VaultAdd { entry: EntryDto },
    /// Replace the entry matched by `query` (id prefix or a unique title/url/username match).
    VaultUpdate { query: String, entry: EntryDto },
    VaultRm { query: String },
    VaultImportCsv { data: String },
    VaultExport { passphrase: String },
    VaultImportEncrypted { data: String, passphrase: String },
    Shutdown,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct EntryDto {
    pub title: String,
    pub url: String,
    pub username: String,
    pub password: String,
    pub notes: String,
}

impl std::fmt::Debug for EntryDto {
    // Never print the password.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EntryDto").field("title", &self.title).field("url", &self.url).finish_non_exhaustive()
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct IpcResp {
    pub ok: bool,
    pub data: Value,
    pub error: Option<String>,
}
