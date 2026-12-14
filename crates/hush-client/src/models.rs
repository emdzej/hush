//! Typed views of what `hushd` returns. Unknown fields are ignored and later additions default, so an
//! app keeps working against a slightly older or newer daemon.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    pub device_name: String,
    pub device_key: String,
    pub initialized: bool,
    pub net_id: Option<String>,
    #[serde(default)]
    pub identity_name: Option<String>,
    pub listen: String,
    pub devices: usize,
    pub connected: usize,
    pub joining_code: Option<String>,
    /// While joining: approved on the other device; confirm the code here (`Client::join_confirm`) to finish.
    pub join_granted: bool,
    /// While joining: the code was confirmed here.
    pub join_confirmed: bool,
    pub pending_joins: usize,
    pub revoked: bool,
    pub paused: bool,
    /// Text clips are announced with a preview of their first characters.
    #[serde(default)]
    pub previews: bool,
    /// How long clips are kept (ms) and the most kept (0: no limit).
    #[serde(default)]
    pub clip_keep_ms: u64,
    #[serde(default)]
    pub clip_keep_count: u32,
    pub key_epoch: Option<u32>,
    /// Two of this identity's devices removed each other; the recovery phrase settles it.
    pub removal_conflict: bool,
    /// When the last backup was written (ms since 1970).
    pub last_backup_ms: Option<u64>,
    /// Where automatic backups go; None when they are off.
    pub backup_dir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipSummary {
    pub id: String,
    pub origin: String,
    pub origin_name: String,
    pub created_ms: u64,
    pub mime: String,
    pub size: u64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub secret: bool,
    #[serde(default)]
    pub snippet: Option<String>,
    pub cached: bool,
    pub pinned: bool,
    pub online: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntrySummary {
    pub id: String,
    pub title: String,
    pub url: String,
    pub username: String,
    #[serde(default)]
    pub has_otp: bool,
    /// A Wi-Fi network rather than a login.
    #[serde(default)]
    pub wifi: bool,
    /// The labels of the entry's extra fields, in order (their values only come with the full entry).
    #[serde(default)]
    pub fields: Vec<String>,
    /// The entry has a password (an API key may have only fields). True from a hushd that does not say.
    #[serde(default = "crate::models::yes")]
    pub has_password: bool,
}

pub(crate) fn yes() -> bool {
    true
}

/// A full login. Holds a secret: `Debug` never prints it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Credential {
    pub id: String,
    pub title: String,
    pub url: String,
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub otp: String,
    /// Set for a Wi-Fi network (`password` is its password).
    #[serde(default)]
    pub wifi: Option<crate::protocol::WifiDto>,
    /// Extra labelled values.
    #[serde(default)]
    pub fields: Vec<crate::protocol::FieldDto>,
}

/// A Wi-Fi entry ready to share or join: `qr` is the `WIFI:` text for a QR code, `qr_modules` the code itself
/// (`qr_size` rows of `qr_size` modules, true = dark).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct WifiShare {
    pub id: String,
    pub ssid: String,
    pub security: String,
    pub hidden: bool,
    pub password: String,
    pub qr: String,
    pub qr_size: usize,
    pub qr_modules: Vec<bool>,
}

impl std::fmt::Debug for WifiShare {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WifiShare").field("ssid", &self.ssid).field("security", &self.security).finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credential").field("title", &self.title).field("username", &self.username).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingJoin {
    pub code: String,
    pub name: String,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peer {
    pub name: String,
    pub key: String,
    pub connected: bool,
    #[serde(default)]
    pub addrs: Vec<String>,
}

#[derive(Clone, PartialEq)]
pub struct ClipContent {
    pub id: String,
    pub mime: String,
    pub name: Option<String>,
    pub data: Vec<u8>,
}

impl std::fmt::Debug for ClipContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipContent").field("mime", &self.mime).field("bytes", &self.data.len()).finish_non_exhaustive()
    }
}

/// One device of this identity (`devices`): `this` is the device the daemon runs on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub name: String,
    pub key: String,
    #[serde(default)]
    pub issued_ms: u64,
    #[serde(default)]
    pub this: bool,
}

/// A Hush device seen on the local network (`discovered`). `net` is empty when it has no identity yet;
/// `ours` is true when it belongs to the same identity as the daemon asking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Discovered {
    pub name: String,
    /// The name of the identity that device belongs to ("Alex"), empty if it has none or is not set up.
    #[serde(default)]
    pub identity_name: String,
    pub key: String,
    #[serde(default)]
    pub net: String,
    #[serde(default)]
    pub addrs: Vec<String>,
    #[serde(default)]
    pub ours: bool,
}

/// A login's current one-time code (`remaining` seconds left). Computed by hushd; never stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtpCode {
    pub code: String,
    pub period: u64,
    pub remaining: u64,
}
