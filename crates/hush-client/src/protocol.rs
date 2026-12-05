//! Wire types of the control protocol. The daemon (`hush-daemon::ipc`) handles exactly these.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcReq {
    Status,
    /// Create an identity; `name` is what joining devices see ("Michał", "Family").
    Init {
        #[serde(default)]
        name: Option<String>,
    },
    /// Rename the identity (signed; reaches every device).
    SetIdentityName { name: String },
    /// Rebuild the identity from its 24-word recovery phrase on a fresh device.
    Restore {
        phrase: String,
        #[serde(default)]
        name: Option<String>,
    },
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
    /// The login's current one-time code: `{id, code, period, remaining}`.
    VaultCode { query: String },
    /// A Wi-Fi entry's network and its join QR code: `{id, ssid, security, hidden, password, qr, qr_size,
    /// qr_modules}`. `qr` is the `WIFI:` text; `qr_modules` is `qr_size`² characters, row by row, '1' dark.
    VaultWifi { query: String },
    /// Read a scanned `WIFI:` code: `{ssid, security, hidden, password}`, an error when it is not one.
    WifiParse { text: String },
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
    /// One-time-code setup: an `otpauth://` link or a bare base32 secret; empty for none.
    #[serde(default)]
    pub otp: String,
    /// Set for a Wi-Fi network; `password` is then the network's password and `url`/`username` are unused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wifi: Option<WifiDto>,
}

/// A Wi-Fi network: its name, `security` ("wpa", "wep" or "none"; also accepts "wpa2", "wpa3", "open") and
/// whether it hides its name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiDto {
    pub ssid: String,
    #[serde(default)]
    pub security: String,
    #[serde(default)]
    pub hidden: bool,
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
