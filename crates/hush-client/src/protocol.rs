//! Wire types of the control protocol. The daemon (`hush-daemon::ipc`) handles exactly these.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Requests to hushd. `Debug` prints only the command name: several variants carry the recovery phrase, a
/// passphrase or a password.
#[derive(Serialize, Deserialize)]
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
    /// Remove a device by name or key prefix. With `phrase`, the recovery phrase signs the removal: that settles
    /// two devices that removed each other, and works on devices that are no longer members.
    DeviceRemove {
        target: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phrase: Option<String>,
    },
    Peers,
    Discovered,
    PeerAdd { addr: String },
    /// `target` is an address, or the name / key prefix of a discovered device.
    Join { target: String },
    /// On the joining device: whether the approving device shows the same code. The grant is taken only after
    /// `same_code: true`; `false` stops the join.
    JoinConfirm { same_code: bool },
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
    /// Announce text clips with a preview of their first characters (off by default).
    Previews { on: bool },
    /// Keep clips for `keep_ms` (also how long this device's own clips last everywhere) and at most
    /// `keep_count` of them (0: no limit).
    ClipKeep { keep_ms: u64, keep_count: u32 },
    /// For each URL, whether a login saved for it belongs to the site `service` (Public Suffix List rules).
    SameSite { urls: Vec<String>, service: String },
    /// Put a password or one-time code on this computer's clipboard, marked so clipboard managers (hushd's own
    /// watcher included) skip it, and clear it after `clear_after_secs` (default 30) unless something else was
    /// copied meanwhile. The apps use this so a copied secret never becomes a clip.
    ClipboardSecret {
        text: String,
        #[serde(default)]
        clear_after_secs: Option<u64>,
    },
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
    /// Write a backup only the recovery phrase opens. With `path`, there; else into the backup folder, keeping
    /// the newest few. Answers `{path}`.
    BackupNow {
        #[serde(default)]
        path: Option<String>,
    },
    /// A backup as base64 (`{data}`), for apps that save it themselves (share sheet, Files).
    BackupData,
    /// Choose the folder for automatic backups (a full path), or `None` to turn them off.
    BackupDir { path: Option<String> },
    /// Bring back the passwords in a backup (base64), opened with the recovery phrase. On a device not set up
    /// yet this also restores the identity. Answers `{restored}`: entries that were not already here.
    RestoreBackup { phrase: String, data: String },
    /// Unlock the engine. hushd asks the person at the computer to confirm (Touch ID or the login password on
    /// macOS), showing `reason` ("reveal the password for github"). Answers once confirmed; an error if not.
    Unlock {
        #[serde(default)]
        reason: Option<String>,
    },
    /// Lock now.
    Lock,
    Shutdown,
}

impl IpcReq {
    /// Requests refused with a "locked" error while the engine is locked: they reveal a secret, take the vault
    /// out, destroy data or change who belongs. A client unlocks (`Unlock`) and sends them again.
    pub fn needs_unlock(&self) -> bool {
        use IpcReq::*;
        match self {
            // Approving, removing a device and exporting are confirmed by hushd each time instead (it asks itself).
            VaultGet { .. } | VaultCode { .. } | VaultWifi { .. } | VaultRm { .. } => true,
            _ => false,
        }
    }
}

/// The start of the error hushd answers while locked; see [`IpcReq::needs_unlock`].
pub const LOCKED_ERROR: &str = "locked:";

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
    /// Extra labelled values. Absent (an app from before fields existed): an update keeps the entry's fields, so
    /// editing in an older app does not drop them. Present, even empty: the entry's fields become exactly these.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<FieldDto>>,
}

/// One extra value of an entry under a label the user chose; `secret` ones are masked like a password.
/// Holds a secret: `Debug` never prints the value.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldDto {
    pub label: String,
    pub value: String,
    #[serde(default)]
    pub secret: bool,
}

impl std::fmt::Debug for FieldDto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FieldDto").field("label", &self.label).field("secret", &self.secret).finish_non_exhaustive()
    }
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

impl std::fmt::Debug for IpcReq {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let cmd = serde_json::to_value(self).ok().and_then(|v| v.get("cmd").and_then(|c| c.as_str()).map(str::to_owned));
        write!(f, "IpcReq::{}", cmd.as_deref().unwrap_or("?"))
    }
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
