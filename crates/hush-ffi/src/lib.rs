//! UniFFI surface over the Hush engine.
//!
//! * [`Hush`]: the full engine (networking, join, sync). Owned by the app process; owns a tokio runtime.
//!   Blocking methods must be called off the UI thread.
//! * [`HushReader`]: read-only view of the same on-disk state, with no networking and no runtime, for
//!   app extensions (keyboard, AutoFill) that have tight memory limits and must not sync.
//!
//! Secrets are only ever returned by explicit calls (`vault_get`); nothing here logs content.

use hush_core::oplog::{EntryId, LwwMap};
use hush_daemon::{Config, Daemon};
use hush_keystore::KeyStore;
use hush_store::Store;
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum HushError {
    #[error("{message}")]
    Failed { message: String },
}

impl From<hush_daemon::Error> for HushError {
    fn from(e: hush_daemon::Error) -> Self {
        HushError::Failed { message: e.to_string() }
    }
}

fn fail<T: ToString>(e: T) -> HushError {
    HushError::Failed { message: e.to_string() }
}

type Res<T> = Result<T, HushError>;

const SERVICE: &str = "app.hush";
const PROFILE: &str = "default";

#[derive(uniffi::Record)]
pub struct StatusInfo {
    pub device_name: String,
    pub device_key: String,
    pub initialized: bool,
    pub net_id: Option<String>,
    /// The identity's human name, if it has one.
    pub identity_name: Option<String>,
    pub listen: String,
    pub devices: u32,
    pub connected: u32,
    pub joining_code: Option<String>,
    /// While joining: approved on the other device; the code must be confirmed here (`join_confirm`).
    pub join_granted: bool,
    pub join_confirmed: bool,
    pub pending_joins: u32,
    pub revoked: bool,
    pub key_epoch: Option<u32>,
    pub paused: bool,
    /// Text clips are announced with a preview of their first characters (off by default).
    pub previews: bool,
    /// How long clips are kept (ms; also how long this device's clips last everywhere) and the most kept
    /// (0: no limit). Pinned clips are kept regardless.
    pub clip_keep_ms: u64,
    pub clip_keep_count: u32,
    /// Two of this identity's devices removed each other; the recovery phrase settles it.
    pub removal_conflict: bool,
    /// When the last backup was written (ms since 1970).
    pub last_backup_ms: Option<u64>,
}

#[derive(uniffi::Record)]
pub struct DeviceInfo {
    pub name: String,
    pub key: String,
    pub is_this: bool,
    pub connected: bool,
}

#[derive(uniffi::Record)]
pub struct DiscoveredInfo {
    pub name: String,
    /// The name of the identity this device belongs to, as it advertises it; empty if none.
    pub identity_name: String,
    pub key: String,
    pub net: String,
    pub addrs: Vec<String>,
    pub ours: bool,
}

#[derive(uniffi::Record)]
pub struct PendingInfo {
    pub code: String,
    pub name: String,
    pub key: String,
}

#[derive(uniffi::Record)]
pub struct ClipInfo {
    pub id: String,
    pub origin: String,
    pub origin_name: String,
    pub created_ms: u64,
    pub mime: String,
    pub size: u64,
    pub name: Option<String>,
    pub snippet: Option<String>,
    pub cached: bool,
    pub pinned: bool,
    pub online: bool,
    /// Sent as a secret: the apps label it "Secret" rather than show its text, keyboards included (L28).
    pub secret: bool,
}

#[derive(uniffi::Record)]
pub struct EntrySummary {
    pub id: String,
    pub title: String,
    pub url: String,
    pub username: String,
    pub has_otp: bool,
    /// A Wi-Fi network rather than a login.
    #[uniffi(default = false)]
    pub wifi: bool,
    /// The labels of the entry's extra fields, in order (their values come with `vault_get`).
    #[uniffi(default = [])]
    pub fields: Vec<String>,
    /// The entry has a password (an API key may have only fields).
    #[uniffi(default = true)]
    pub has_password: bool,
}

/// One extra value of an entry under a label the user chose; `secret` ones are masked like a password.
#[derive(uniffi::Record, Clone, PartialEq)]
pub struct FieldInfo {
    pub label: String,
    pub value: String,
    pub secret: bool,
}

impl std::fmt::Debug for FieldInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FieldInfo").field("label", &self.label).field("secret", &self.secret).finish_non_exhaustive()
    }
}

fn field_infos(fields: &[hush_vault::Field]) -> Vec<FieldInfo> {
    fields.iter().map(|f| FieldInfo { label: f.label.clone(), value: f.value.clone(), secret: f.secret }).collect()
}

fn fields_from_infos(fields: Vec<FieldInfo>) -> Res<Vec<hush_vault::Field>> {
    hush_vault::normalise_fields(fields.into_iter().map(|f| hush_vault::Field { label: f.label, value: f.value, secret: f.secret }).collect())
        .map_err(|e| fail(&e))
}

/// A Wi-Fi network: `security` is "wpa" (WPA/WPA2/WPA3), "wep" or "none".
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct WifiInfo {
    pub ssid: String,
    pub security: String,
    pub hidden: bool,
}

/// A network read from a scanned `WIFI:` QR code.
#[derive(uniffi::Record, Clone, PartialEq)]
pub struct WifiScan {
    pub wifi: WifiInfo,
    pub password: String,
}

/// A QR code: `size` rows of `size` modules, row by row, true = dark; no quiet zone.
#[derive(uniffi::Record, Clone, PartialEq)]
pub struct QrCode {
    pub text: String,
    pub size: u32,
    pub modules: Vec<bool>,
}

/// The text of a Wi-Fi code holds the password, so it is not printed.
impl std::fmt::Debug for QrCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QrCode").field("size", &self.size).finish_non_exhaustive()
    }
}

fn wifi_info(w: &hush_vault::wifi::Wifi) -> WifiInfo {
    WifiInfo { ssid: w.ssid.clone(), security: w.security.as_str().into(), hidden: w.hidden }
}

fn wifi_from_info(w: &WifiInfo) -> Res<hush_vault::wifi::Wifi> {
    let security = hush_vault::wifi::Security::parse(&w.security).ok_or_else(|| fail(&format!("unknown Wi-Fi security '{}'", w.security)))?;
    Ok(hush_vault::wifi::Wifi { ssid: w.ssid.trim().to_owned(), security, hidden: w.hidden })
}

/// Whether a login saved for `entry_url` belongs to the site `service` asks for: the same registrable domain by
/// the Public Suffix List (so `alice.github.io` never fills on `mallory.github.io`), or the same address.
#[uniffi::export]
pub fn site_matches(entry_url: String, service: String) -> bool {
    hush_vault::site::same_site(&entry_url, &service)
}

/// The host of a URL or domain as a browser reads it (no `www.`, user info or port).
#[uniffi::export]
pub fn site_host(url: String) -> String {
    hush_vault::site::host(&url)
}

/// A file name for a backup written now: `Hush backup 2026-12-05 1430.hushbackup` (UTC).
#[uniffi::export]
pub fn backup_file_name() -> String {
    hush_daemon::backup::file_name(hush_daemon::daemon::now_ms())
}

#[uniffi::export]
pub fn wifi_qr(wifi: WifiInfo, password: String) -> Res<QrCode> {
    let text = hush_vault::wifi::qr_payload(&wifi_from_info(&wifi)?, &password);
    let (size, modules) = hush_vault::wifi::qr_modules(&text).ok_or_else(|| fail("too long for a QR code"))?;
    Ok(QrCode { text, size: size as u32, modules })
}

/// Read a scanned `WIFI:` code; None when the text is not one.
#[uniffi::export]
pub fn wifi_parse_qr(text: String) -> Option<WifiScan> {
    hush_vault::wifi::parse_qr(&text).map(|(w, password)| WifiScan { wifi: wifi_info(&w), password })
}

/// Check a network the way storing it will: an error message, or None when it is fine.
#[uniffi::export]
pub fn wifi_check(wifi: WifiInfo, password: String) -> Option<String> {
    match wifi_from_info(&wifi) {
        Ok(w) => hush_vault::wifi::validate(&w, &password).err(),
        Err(e) => Some(e.to_string()),
    }
}

/// A login's current one-time code. Computed on the device; never stored.
#[derive(uniffi::Record)]
pub struct OtpCode {
    pub code: String,
    pub period: u64,
    /// Seconds until the next code.
    pub remaining: u64,
}

fn otp_code(otp: &str) -> Res<OtpCode> {
    if otp.is_empty() { return Err(fail("this login has no one-time code")); }
    let c = hush_vault::totp::Totp::parse(otp).map_err(|e| fail(&e.to_string()))?.code_now();
    Ok(OtpCode { code: c.code, period: c.period, remaining: c.remaining })
}

/// Check a one-time-code setup as typed (link or bare secret) and return the stored form; empty stays empty.
#[uniffi::export]
pub fn otp_normalise(input: String, issuer: String, account: String) -> Res<String> {
    hush_vault::totp::normalise(&input, &issuer, &account).map_err(|e| fail(&e.to_string()))
}

#[derive(uniffi::Record)]
pub struct EntryDetail {
    pub id: String,
    pub title: String,
    pub url: String,
    pub username: String,
    pub password: String,
    pub notes: String,
    /// `otpauth://totp/...` setup, empty for none.
    pub otp: String,
    /// Set for a Wi-Fi network (`password` is its password).
    #[uniffi(default = None)]
    pub wifi: Option<WifiInfo>,
    /// Extra labelled values, in order.
    #[uniffi(default = [])]
    pub fields: Vec<FieldInfo>,
}

/// This device's mDNS/Bonjour record, for platforms that advertise it themselves.
#[derive(uniffi::Record, Debug, PartialEq)]
pub struct Advertisement {
    /// Service instance name (first 16 hex digits of the device key).
    pub instance: String,
    pub port: u16,
    /// TXT `key`: device key, hex.
    pub key: String,
    /// TXT `net`: network id, empty before this device has an identity.
    pub net: String,
    /// TXT `name`: device name.
    pub name: String,
    /// TXT `idn`: identity name, may be empty.
    pub identity_name: String,
}

fn parse_discovered_addrs(addrs: &[String]) -> Vec<SocketAddr> {
    addrs
        .iter()
        .filter_map(|a| a.parse::<SocketAddr>().ok())
        .filter(|a| match a {
            SocketAddr::V4(v4) => !v4.ip().is_loopback() || cfg!(test),
            // Link-local is only reachable with its interface (scope id).
            SocketAddr::V6(v6) => {
                !v6.ip().is_loopback() && ((v6.ip().segments()[0] & 0xffc0) != 0xfe80 || v6.scope_id() != 0)
            }
        })
        .collect()
}

fn unhex16(s: &str) -> Res<[u8; 16]> {
    hex::decode(s).ok().and_then(|v| v.try_into().ok()).ok_or_else(|| fail("bad id"))
}

fn unhex32(s: &str) -> Res<[u8; 32]> {
    hex::decode(s).ok().and_then(|v| v.try_into().ok()).ok_or_else(|| fail("bad key"))
}

fn keystore(data_dir: &std::path::Path, keychain_group: Option<String>, use_file: bool) -> Res<Arc<dyn KeyStore>> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    if !use_file {
        return Ok(Arc::new(match keychain_group {
            Some(g) => hush_keystore::macos::KeychainStore::with_access_group(SERVICE, g),
            None => hush_keystore::macos::KeychainStore::new(SERVICE),
        }));
    }
    let _ = (&keychain_group, use_file);
    Ok(Arc::new(hush_keystore::FileKeyStore::new(data_dir.join("keys")).map_err(fail)?))
}

/// iOS: copy the database key, and nothing else, from the app's Keychain group into `to_group`, the one the clips
/// keyboard is given (L33). The keyboard then opens a [`HushReader`] on `to_group`: it can read clips, but never
/// sees the identity seed or the vault keys. Call after the engine has started; it does nothing elsewhere.
#[uniffi::export]
pub fn publish_clip_key(from_group: String, to_group: String) -> Res<()> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        use hush_keystore::macos::KeychainStore;
        let name = format!("{PROFILE}/db-key");
        let from = KeychainStore::with_access_group(SERVICE, from_group);
        let key = from.get(&name).map_err(fail)?.ok_or_else(|| fail("Hush has not been set up yet"))?;
        let to = KeychainStore::with_access_group(SERVICE, to_group);
        if to.get(&name).map_err(fail)?.as_deref().map(|v| v[..] != key[..]).unwrap_or(true) {
            to.put(&name, &key).map_err(fail)?;
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    let _ = (from_group, to_group);
    Ok(())
}

/// Implemented by the Android app over the Android Keystore: encrypts a small secret under a
/// non-exportable key that never leaves the Keystore. `name` must be bound as associated data.
#[uniffi::export(with_foreign)]
pub trait KeyWrapper: Send + Sync {
    fn wrap(&self, name: String, plain: Vec<u8>) -> Result<Vec<u8>, HushError>;
    fn unwrap(&self, name: String, wrapped: Vec<u8>) -> Result<Vec<u8>, HushError>;
}

/// The phone's Bluetooth LE driver, given the frames to send (layout: `hush_net::link::ble`). Called from an
/// engine thread; queue the frame and return.
#[uniffi::export(with_foreign)]
pub trait LinkSink: Send + Sync {
    fn send(&self, link: u32, frame: Vec<u8>);
}

/// The Bluetooth LE layout, for the platform drivers: service and characteristic UUIDs, the frame limit.
#[derive(uniffi::Record, Debug, Clone, PartialEq)]
pub struct BleLayout {
    pub service: String,
    pub presence: String,
    pub rx: String,
    pub tx: String,
    pub max_frame: u32,
}

#[uniffi::export]
pub fn ble_layout() -> BleLayout {
    use hush_net::link::ble;
    BleLayout { service: ble::SERVICE.into(), presence: ble::PRESENCE.into(), rx: ble::RX.into(), tx: ble::TX.into(), max_frame: ble::MAX_FRAME as u32 }
}

struct WrapperAdapter(Arc<dyn KeyWrapper>);

impl hush_keystore::SecretWrapper for WrapperAdapter {
    fn wrap(&self, name: &str, plain: &[u8]) -> Result<Vec<u8>, String> {
        self.0.wrap(name.to_owned(), plain.to_vec()).map_err(|e| e.to_string())
    }
    fn unwrap(&self, name: &str, wrapped: &[u8]) -> Result<Vec<u8>, String> {
        self.0.unwrap(name.to_owned(), wrapped.to_vec()).map_err(|e| e.to_string())
    }
}

fn wrapped_keystore(data_dir: &std::path::Path, w: Arc<dyn KeyWrapper>) -> Res<Arc<dyn KeyStore>> {
    Ok(Arc::new(hush_keystore::WrappedKeyStore::new(data_dir.join("keys"), Arc::new(WrapperAdapter(w))).map_err(fail)?))
}

fn clip_info(c: hush_daemon::daemon::ClipSummary) -> ClipInfo {
    ClipInfo {
        id: c.id,
        origin: c.origin,
        origin_name: c.origin_name,
        created_ms: c.created_ms,
        mime: c.mime,
        size: c.size,
        name: c.name,
        snippet: c.snippet,
        cached: c.cached,
        pinned: c.pinned,
        online: c.online,
        secret: c.secret,
    }
}

// ---------------------------------------------------------------------------------------------
// Full engine
// ---------------------------------------------------------------------------------------------

#[derive(uniffi::Object)]
pub struct Hush {
    rt: tokio::runtime::Runtime,
    d: Daemon,
}

#[uniffi::export]
impl Hush {
    /// Start the engine. `keychain_group` is the shared Keychain access group (apps and extensions);
    /// `use_file_keystore` forces an owner-only file store (tests only). `listen_port` 0 picks any port.
    #[uniffi::constructor]
    pub fn start(
        data_dir: String,
        device_name: String,
        keychain_group: Option<String>,
        use_file_keystore: bool,
        listen_port: u16,
        discovery: bool,
    ) -> Res<Arc<Self>> {
        let ks = keystore(&PathBuf::from(&data_dir), keychain_group, use_file_keystore)?;
        Self::start_with(data_dir, device_name, ks, listen_port, discovery)
    }

    /// Android: secrets are kept in app-private files, each wrapped by `wrapper` (Android Keystore).
    #[uniffi::constructor]
    pub fn start_wrapped(
        data_dir: String,
        device_name: String,
        wrapper: Arc<dyn KeyWrapper>,
        listen_port: u16,
        discovery: bool,
    ) -> Res<Arc<Self>> {
        let ks = wrapped_keystore(&PathBuf::from(&data_dir), wrapper)?;
        Self::start_with(data_dir, device_name, ks, listen_port, discovery)
    }
}

impl Hush {
    fn start_with(data_dir: String, device_name: String, ks: Arc<dyn KeyStore>, listen_port: u16, discovery: bool) -> Res<Arc<Self>> {
        let dir = PathBuf::from(data_dir);
        let mut cfg = Config::new(&dir, ks);
        cfg.profile = PROFILE.into();
        cfg.device_name = device_name;
        cfg.listen = SocketAddr::from(([0, 0, 0, 0], listen_port));
        cfg.mdns = discovery;
        cfg.clipboard = false; // the app reads and writes the pasteboard itself, on user action
        // Daily backups that only the recovery phrase opens, kept in the app's own data folder (which the phone's
        // own backup covers), as on the desktops (H3). The app can also save one elsewhere (`backup_data`).
        cfg.backup_dir = Some(dir.join("backups"));
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().map_err(fail)?;
        let d = rt.block_on(Daemon::start(cfg))?;
        Ok(Arc::new(Self { rt, d }))
    }
}

#[uniffi::export]
impl Hush {
    pub fn shutdown(&self) {
        self.d.shutdown();
    }

    pub fn status(&self) -> StatusInfo {
        let s = self.d.status();
        StatusInfo {
            device_name: s.device_name,
            device_key: s.device_key,
            initialized: s.initialized,
            net_id: s.net_id,
            identity_name: s.identity_name,
            listen: s.listen,
            devices: s.devices as u32,
            connected: s.connected as u32,
            joining_code: s.joining_code,
            join_granted: s.join_granted,
            join_confirmed: s.join_confirmed,
            pending_joins: s.pending_joins as u32,
            revoked: s.revoked,
            key_epoch: s.key_epoch,
            paused: self.d.paused(),
            previews: self.d.previews(),
            clip_keep_ms: s.clip_keep_ms,
            clip_keep_count: s.clip_keep_count,
            removal_conflict: s.removal_conflict,
            last_backup_ms: s.last_backup_ms,
        }
    }

    /// On the joining device: whether the approving device shows the same code. The join finishes only after
    /// true; false stops it.
    pub fn join_confirm(&self, same_code: bool) -> Res<()> {
        Ok(self.d.join_confirm(same_code)?)
    }

    /// Create a new identity. Returns the 24-word recovery phrase; show it once.
    pub fn init(&self) -> Res<String> {
        Ok(self.d.init()?)
    }

    /// Create a new identity named `name` (shown to devices that join). Returns the recovery phrase.
    pub fn init_named(&self, name: String) -> Res<String> {
        Ok(self.d.init_named(&name)?)
    }

    pub fn restore(&self, phrase: String) -> Res<()> {
        Ok(self.d.restore(&phrase)?)
    }

    pub fn restore_named(&self, phrase: String, name: String) -> Res<()> {
        Ok(self.d.restore_named(&phrase, &name)?)
    }

    /// Rename the identity; every device picks it up.
    pub fn set_identity_name(&self, name: String) -> Res<()> {
        Ok(self.d.set_identity_name(&name)?)
    }

    pub fn discovered(&self) -> Vec<DiscoveredInfo> {
        self.d
            .discovered()
            .into_iter()
            .map(|x| DiscoveredInfo {
                ours: x.ours,
                name: x.name,
                identity_name: x.identity_name,
                key: x.key,
                net: x.net,
                addrs: x.addrs.iter().map(|a| a.to_string()).collect(),
            })
            .collect()
    }

    /// Report a device found by the platform's own browser (Bonjour on iOS, where the engine's mDNS
    /// needs a multicast entitlement). Lands where the engine's mDNS results go, so `discovered()`,
    /// joining and dialling work the same. `addrs` are "ip:port" or "[ipv6%scope]:port"; unparsable,
    /// loopback and unscoped link-local addresses are dropped.
    pub fn note_discovered(&self, name: String, key: String, net: String, identity_name: String, addrs: Vec<String>) {
        if unhex32(&key).is_err() {
            return;
        }
        let addrs = parse_discovered_addrs(&addrs);
        let _rt = self.rt.enter(); // one of ours is dialled at once, from a task
        self.d.note_discovered(hush_daemon::daemon::Discovered { name, identity_name, key, net, addrs, ours: false });
    }

    /// A device reported by `note_discovered` stopped advertising.
    pub fn forget_discovered(&self, key: String) {
        self.d.forget_discovered(&key);
    }

    /// What to advertise for this device when the platform does the advertising (iOS Bonjour).
    /// Matches the engine's own mDNS record: instance name, port and TXT `key` (a random id), `net` (a rotating
    /// token), `name`, `idn` (both empty unless a device that may join is nearby). Changes every 15 minutes.
    pub fn advertisement(&self) -> Option<Advertisement> {
        let port = self.d.local_addr().ok()?.port();
        let ad = self.d.advertisement();
        Some(Advertisement { instance: ad.id[..16].to_owned(), port, key: ad.id, net: ad.net, name: ad.name, identity_name: ad.identity_name })
    }

    /// Ask the device at any of `addrs` ("ip:port") to let this one join. Returns the code to compare.
    pub fn join_start(&self, addrs: Vec<String>) -> Res<String> {
        let parsed: Vec<SocketAddr> = addrs.iter().filter_map(|a| a.parse().ok()).collect();
        if parsed.is_empty() {
            return Err(fail("expected an address like 192.168.1.10:4433"));
        }
        Ok(self.rt.block_on(self.d.join_start(parsed))?)
    }

    pub fn add_peer(&self, addr: String) -> Res<()> {
        self.d.add_peer(addr.parse().map_err(|_| fail("expected an address like 192.168.1.10:4433"))?);
        Ok(())
    }

    pub fn pending(&self) -> Vec<PendingInfo> {
        self.d.pending().into_iter().map(|(code, name, key)| PendingInfo { code, name, key }).collect()
    }

    pub fn approve(&self, code: String) -> Res<()> {
        let _rt = self.rt.enter(); // broadcasting spawns tasks; callers are arbitrary threads
        Ok(self.d.resolve_join(&code, true)?)
    }

    pub fn deny(&self, code: String) -> Res<()> {
        Ok(self.d.resolve_join(&code, false)?)
    }

    pub fn devices(&self) -> Res<Vec<DeviceInfo>> {
        let me = self.d.device_key();
        let peers = self.d.peers();
        Ok(self
            .d
            .devices()?
            .into_iter()
            .map(|c| DeviceInfo {
                connected: peers.iter().any(|(_, k, up, _)| *k == hex::encode(c.device) && *up),
                is_this: c.device == me,
                key: hex::encode(c.device),
                name: c.name,
            })
            .collect())
    }

    pub fn remove_device(&self, key: String) -> Res<()> {
        Ok(self.rt.block_on(self.d.remove_device(&unhex32(&key)?))?)
    }

    /// Remove a device with a removal the recovery phrase signs: settles two devices that removed each other (H1).
    pub fn remove_device_with_phrase(&self, key: String, phrase: String) -> Res<()> {
        Ok(self.rt.block_on(self.d.remove_device_with_phrase(&phrase, &unhex32(&key)?))?)
    }

    pub fn clip_list(&self, limit: u32) -> Res<Vec<ClipInfo>> {
        Ok(self.d.clip_list(limit as usize)?.into_iter().map(clip_info).collect())
    }

    pub fn clip_send(&self, data: Vec<u8>, mime: String, name: Option<String>, concealed: bool) -> Res<String> {
        let _rt = self.rt.enter(); // broadcasting spawns tasks; callers are arbitrary threads
        Ok(hex::encode(self.d.clip_capture_named(&data, &mime, name, concealed)?))
    }

    /// The clip's bytes; fetched from the device that has it if not cached. Blocks: call off the UI thread.
    pub fn clip_content(&self, id: String) -> Res<Vec<u8>> {
        Ok(self.rt.block_on(self.d.clip_content(&unhex16(&id)?))?)
    }

    pub fn clip_pin(&self, id: String, pinned: bool) -> Res<()> {
        Ok(self.d.clip_pin(&unhex16(&id)?, pinned)?)
    }

    pub fn set_paused(&self, paused: bool) {
        self.d.set_paused(paused);
    }

    /// A backup of every password that only the recovery phrase opens, for the app to save (share sheet,
    /// Files, a folder the user picks). Name it with `backup_file_name`.
    pub fn backup_data(&self) -> Res<Vec<u8>> {
        Ok(self.d.backup_bytes()?)
    }

    /// Bring back the passwords in a backup with the recovery phrase. On a device not set up yet this also
    /// restores the identity. Returns how many entries came back (those not already here).
    pub fn restore_backup(&self, phrase: String, data: Vec<u8>) -> Res<u32> {
        Ok(self.d.restore_backup(&phrase, &data)? as u32)
    }

    /// Keep clips for `keep_ms` and at most `keep_count` of them (0: no limit).
    pub fn set_clip_keep(&self, keep_ms: u64, keep_count: u32) -> Res<()> {
        Ok(self.d.set_clip_keep(keep_ms, keep_count)?)
    }

    /// Announce text clips with a preview of their first characters (off by default).
    pub fn set_previews(&self, on: bool) -> Res<()> {
        Ok(self.d.set_previews(on)?)
    }

    pub fn vault_list(&self) -> Res<Vec<EntrySummary>> {
        Ok(self
            .d
            .vault_list()?
            .into_iter()
            .map(|e| EntrySummary { id: e.id, title: e.title, url: e.url, username: e.username, has_otp: e.has_otp, wifi: e.wifi, fields: e.fields, has_password: e.has_password })
            .collect())
    }

    /// The login's current one-time code (`remaining` seconds left).
    pub fn vault_code(&self, id: String) -> Res<OtpCode> {
        otp_code(&self.vault_get(id)?.otp)
    }

    pub fn vault_get(&self, id: String) -> Res<EntryDetail> {
        let raw = unhex16(&id)?;
        let e = self.d.vault_get(&raw)?.ok_or_else(|| fail("no such entry"))?;
        Ok(EntryDetail { id, title: e.title.clone(), url: e.url.clone(), username: e.username.clone(), password: e.password.clone(), notes: e.notes.clone(), otp: e.otp.clone(), wifi: e.wifi.as_ref().map(wifi_info), fields: field_infos(&e.fields) })
    }

    /// Create (`id` None) or replace an entry. Returns its id.
    /// `otp` is the one-time-code setup as typed (link or bare secret), or empty. `fields` replace the entry's
    /// extra fields (labels are trimmed; empty rows are dropped).
    #[allow(clippy::too_many_arguments)]
    pub fn vault_put(&self, id: Option<String>, title: String, url: String, username: String, password: String, notes: String, otp: String, fields: Vec<FieldInfo>) -> Res<String> {
        let _rt = self.rt.enter(); // broadcasting spawns tasks; callers are arbitrary threads
        let raw: Option<EntryId> = id.as_deref().map(unhex16).transpose()?;
        let otp = hush_vault::totp::normalise(&otp, &title, &username).map_err(|e| fail(&e.to_string()))?;
        let fields = fields_from_infos(fields)?;
        let entry = hush_vault::Entry { title, url, username, password, notes, otp, wifi: None, fields };
        Ok(hex::encode(self.d.vault_put(raw, &entry)?))
    }

    // ---- Bluetooth LE links (the app drives the radio; layout in `ble_layout`) -------------------------

    /// Attach the radio driver: every frame to send goes to `sink`. Call once, before the first `link_up`.
    pub fn set_link_sink(&self, sink: Arc<dyn LinkSink>) -> Res<()> {
        let mut frames = self.d.take_link_frames().ok_or_else(|| fail("a link driver is already attached"))?;
        self.rt.spawn(async move {
            while let Some(o) = frames.recv().await {
                sink.send(o.link, o.frame);
            }
        });
        Ok(())
    }

    /// A link opened. `max_frame`: the largest frame it carries (ATT MTU − 3, at most `ble_layout().max_frame`).
    /// `dial`: true on the central side, which starts the connection; the peripheral waits for it.
    pub fn link_up(&self, link: u32, max_frame: u32, dial: bool) {
        let _rt = self.rt.enter();
        self.d.link_up(link, max_frame as usize, dial);
    }

    pub fn link_down(&self, link: u32) {
        let _rt = self.rt.enter();
        self.d.link_down(link);
    }

    pub fn link_frame(&self, link: u32, frame: Vec<u8>) {
        self.d.link_frame(link, &frame);
    }

    /// What to serve on the presence characteristic (before the u16 length): changes every 15 minutes, so read it
    /// for each request. None before this device has an identity.
    pub fn presence_token(&self) -> Option<Vec<u8>> {
        self.d.presence_token().map(|t| t.to_vec())
    }

    /// Whether a peripheral's presence token is this identity's: connect only then.
    pub fn presence_matches(&self, token: Vec<u8>) -> bool {
        self.d.presence_matches(&token)
    }

    /// Create (`id` None) or replace a Wi-Fi network entry; `title` empty means the network name. Returns its id.
    pub fn vault_put_wifi(&self, id: Option<String>, title: String, wifi: WifiInfo, password: String, notes: String) -> Res<String> {
        let _rt = self.rt.enter();
        let raw: Option<EntryId> = id.as_deref().map(unhex16).transpose()?;
        let w = wifi_from_info(&wifi)?;
        hush_vault::wifi::validate(&w, &password).map_err(|e| fail(&e))?;
        let title = if title.trim().is_empty() { w.ssid.clone() } else { title.trim().to_owned() };
        // A network has no field editor; keep any fields another app gave it.
        let fields = match raw { Some(r) => self.d.vault_get(&r)?.map(|e| e.fields.clone()).unwrap_or_default(), None => Vec::new() };
        let entry = hush_vault::Entry { title, url: String::new(), username: String::new(), password, notes, otp: String::new(), wifi: Some(w), fields };
        Ok(hex::encode(self.d.vault_put(raw, &entry)?))
    }

    pub fn vault_delete(&self, id: String) -> Res<()> {
        let _rt = self.rt.enter(); // broadcasting spawns tasks; callers are arbitrary threads
        Ok(self.d.vault_delete(&unhex16(&id)?)?)
    }

    /// Import an Apple Passwords (or compatible) CSV. Returns how many entries were added.
    pub fn import_csv(&self, data: Vec<u8>) -> Res<u32> {
        let _rt = self.rt.enter(); // broadcasting spawns tasks; callers are arbitrary threads
        let entries = hush_vault::import_csv(&data).map_err(fail)?;
        for e in &entries {
            self.d.vault_put(None, e)?;
        }
        Ok(entries.len() as u32)
    }

    pub fn export_encrypted(&self, passphrase: String) -> Res<Vec<u8>> {
        hush_vault::export_encrypted(&self.d.vault_all()?, &passphrase).map_err(fail)
    }

    pub fn import_encrypted(&self, data: Vec<u8>, passphrase: String) -> Res<u32> {
        let _rt = self.rt.enter(); // broadcasting spawns tasks; callers are arbitrary threads
        let entries = hush_vault::import_encrypted(&data, &passphrase).map_err(fail)?;
        for e in &entries {
            self.d.vault_put(None, e)?;
        }
        Ok(entries.len() as u32)
    }
}

// ---------------------------------------------------------------------------------------------
// Read-only view for extensions
// ---------------------------------------------------------------------------------------------

struct Snapshot {
    lww: LwwMap,
    keys: BTreeMap<u32, hush_core::crypto::SecretKey>,
    names: Vec<(String, String)>, // (device key hex, name)
}

/// Reads the app's on-disk state without networking. The on-disk formats are those of
/// `hush-daemon` (key store names, `epoch || sealed` entries); keep them in step.
#[derive(uniffi::Object)]
pub struct HushReader {
    store: Mutex<Store>,
    ks: Arc<dyn KeyStore>,
    snap: Mutex<Option<Snapshot>>,
}

const KEYROT_PREFIX: &[u8; 12] = b"hush.keyrot.";

#[uniffi::export]
impl HushReader {
    #[uniffi::constructor]
    pub fn open(data_dir: String, keychain_group: Option<String>, use_file_keystore: bool) -> Res<Arc<Self>> {
        let ks = keystore(&PathBuf::from(&data_dir), keychain_group, use_file_keystore)?;
        Self::open_with(data_dir, ks)
    }

    /// Android: like `open`, with secrets wrapped by the Android Keystore.
    #[uniffi::constructor]
    pub fn open_wrapped(data_dir: String, wrapper: Arc<dyn KeyWrapper>) -> Res<Arc<Self>> {
        let ks = wrapped_keystore(&PathBuf::from(&data_dir), wrapper)?;
        Self::open_with(data_dir, ks)
    }
}

impl HushReader {
    fn open_with(data_dir: String, ks: Arc<dyn KeyStore>) -> Res<Arc<Self>> {
        let dir = PathBuf::from(data_dir);
        let db_key = ks
            .get(&format!("{PROFILE}/db-key"))
            .map_err(fail)?
            .ok_or_else(|| fail("Hush has not been set up yet"))?;
        let key = hush_core::crypto::SecretKey::from_bytes(db_key.as_slice().try_into().map_err(|_| fail("bad database key"))?);
        let store = Store::open(dir.join("hush.db"), &key).map_err(fail)?;
        let me = Arc::new(Self { store: Mutex::new(store), ks, snap: Mutex::new(None) });
        me.refresh()?;
        Ok(me)
    }
}

#[uniffi::export]
impl HushReader {
    /// Re-read the latest committed state (call when the extension is shown).
    pub fn refresh(&self) -> Res<()> {
        let store = self.store.lock().unwrap();
        let idp = store.meta_get("identity-pub").map_err(fail)?.ok_or_else(|| fail("no identity yet"))?;
        let idp: [u8; 32] = idp.try_into().map_err(|_| fail("bad identity"))?;
        // Same rules as the engine (hush_core::membership): who is a member, and which of a removed device's
        // entries stay valid.
        let m = hush_core::membership::Membership::evaluate(&idp, &store.certs().map_err(fail)?, &store.revocations().map_err(fail)?);
        let names: Vec<(String, String)> =
            m.members().iter().filter_map(|d| m.current(d).map(|c| (hex::encode(d), c.name.clone()))).collect();
        let mut lww = LwwMap::new();
        for op in store.load_ops().map_err(fail)? {
            let _ = lww.apply_if(&op, |o, h| m.accepts_op(&o.device, h, o.hlc.wall_ms));
        }
        let mut keys = BTreeMap::new();
        if let Some(v) = self.ks.get(&format!("{PROFILE}/vault-keys")).map_err(fail)? {
            let list: Vec<(u32, [u8; 32])> = ciborium::from_reader(v.as_slice()).map_err(|_| fail("corrupt vault keys"))?;
            for (e, k) in list {
                keys.insert(e, hush_core::crypto::SecretKey::from_bytes(k));
            }
        }
        *self.snap.lock().unwrap() = Some(Snapshot { lww, keys, names });
        Ok(())
    }

    pub fn vault_list(&self) -> Res<Vec<EntrySummary>> {
        let g = self.snap.lock().unwrap();
        let s = g.as_ref().ok_or_else(|| fail("not loaded"))?;
        let mut out: Vec<EntrySummary> = s
            .lww
            .live()
            .filter(|(id, _)| &id[..12] != KEYROT_PREFIX)
            .filter_map(|(id, blob)| {
                let e = open_entry(&s.keys, id, blob)?;
                Some(EntrySummary { id: hex::encode(id), title: e.title.clone(), url: e.url.clone(), username: e.username.clone(), has_otp: !e.otp.is_empty(), wifi: e.wifi.is_some(), fields: e.fields.iter().map(|f| f.label.clone()).collect(), has_password: !e.password.is_empty() })
            })
            .collect();
        out.sort_by_key(|e| e.title.to_lowercase());
        Ok(out)
    }

    /// The login's current one-time code (`remaining` seconds left).
    pub fn vault_code(&self, id: String) -> Res<OtpCode> {
        otp_code(&self.vault_get(id)?.otp)
    }

    pub fn vault_get(&self, id: String) -> Res<EntryDetail> {
        let raw = unhex16(&id)?;
        let g = self.snap.lock().unwrap();
        let s = g.as_ref().ok_or_else(|| fail("not loaded"))?;
        let blob = s.lww.get(&raw).ok_or_else(|| fail("no such entry"))?;
        let e = open_entry(&s.keys, &raw, blob).ok_or_else(|| fail("cannot decrypt this entry yet"))?;
        Ok(EntryDetail { id, title: e.title.clone(), url: e.url.clone(), username: e.username.clone(), password: e.password.clone(), notes: e.notes.clone(), otp: e.otp.clone(), wifi: e.wifi.as_ref().map(wifi_info), fields: field_infos(&e.fields) })
    }

    /// Recent clips, newest first.
    pub fn clip_list(&self, limit: u32) -> Res<Vec<ClipInfo>> {
        let store = self.store.lock().unwrap();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        let g = self.snap.lock().unwrap();
        let names = g.as_ref().map(|s| s.names.clone()).unwrap_or_default();
        Ok(store
            .list_clips(now, limit as usize)
            .map_err(fail)?
            .into_iter()
            .map(|r| {
                let origin = hex::encode(r.meta.origin);
                ClipInfo {
                    origin_name: names.iter().find(|(k, _)| *k == origin).map(|(_, n)| n.clone()).unwrap_or_default(),
                    id: hex::encode(r.meta.id),
                    origin,
                    created_ms: r.meta.created_ms,
                    mime: r.meta.mime,
                    size: r.meta.size,
                    name: r.meta.name,
                    snippet: r.meta.snippet,
                    cached: r.cached,
                    pinned: r.pinned,
                    online: false,
                    secret: r.meta.secret,
                }
            })
            .collect())
    }

    /// The clip's text if its content is already on this device (extensions never fetch).
    pub fn clip_text(&self, id: String) -> Res<Option<String>> {
        let bytes = self.store.lock().unwrap().content(&unhex16(&id)?).map_err(fail)?;
        Ok(bytes.and_then(|b| String::from_utf8(b).ok()))
    }
}

fn open_entry(keys: &BTreeMap<u32, hush_core::crypto::SecretKey>, id: &EntryId, blob: &[u8]) -> Option<hush_vault::Entry> {
    let epoch = u32::from_be_bytes(blob.get(..4)?.try_into().ok()?);
    hush_vault::open_entry(keys.get(&epoch)?, id, &blob[4..]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn start(dir: &std::path::Path, name: &str) -> Arc<Hush> {
        Hush::start(dir.to_string_lossy().into(), name.into(), None, true, 0, false).unwrap()
    }

    fn wait<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
        for _ in 0..100 {
            if let Some(v) = f() {
                return v;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("timed out: {what}");
    }

    #[test]
    fn a_link_driver_gets_the_frames_of_a_dial() {
        struct Sink(std::sync::Mutex<Vec<(u32, usize)>>);
        impl LinkSink for Sink {
            fn send(&self, link: u32, frame: Vec<u8>) { self.0.lock().unwrap().push((link, frame.len())); }
        }
        let d = tempfile::tempdir().unwrap();
        let h = start(d.path(), "phone");
        h.init().unwrap();
        assert_eq!(h.presence_token().map(|t| t.len()), Some(8));
        assert!(h.presence_matches(h.presence_token().unwrap()));
        let sink = Arc::new(Sink(Default::default()));
        h.set_link_sink(sink.clone()).unwrap();
        assert!(h.set_link_sink(sink.clone()).is_err(), "one driver at a time");
        h.link_up(5, 185, true); // the central dials: QUIC's first flight comes out as frames for link 5
        let frames = wait("frames", || { let g = sink.0.lock().unwrap(); (g.len() >= 7).then(|| g.clone()) });
        assert!(frames.iter().all(|&(l, n)| l == 5 && n <= 185), "{frames:?}");
        assert_eq!(ble_layout().max_frame, 244);
    }

    #[test]
    fn wifi_networks_store_share_and_scan() {
        let d = tempfile::tempdir().unwrap();
        let h = start(d.path(), "phone");
        h.init().unwrap();
        let w = WifiInfo { ssid: "Home".into(), security: "wpa2".into(), hidden: false };
        assert!(wifi_check(w.clone(), "short".into()).is_some());
        assert!(h.vault_put_wifi(None, "".into(), w.clone(), "short".into(), "".into()).is_err());
        let id = h.vault_put_wifi(None, "".into(), w.clone(), "hunter222".into(), "".into()).unwrap();
        let e = h.vault_get(id).unwrap();
        assert_eq!((e.title.as_str(), e.wifi.as_ref().map(|w| w.security.as_str())), ("Home", Some("wpa")));
        assert!(h.vault_list().unwrap()[0].wifi);
        let qr = wifi_qr(e.wifi.clone().unwrap(), e.password.clone()).unwrap();
        assert_eq!(qr.text, "WIFI:T:WPA;S:Home;P:hunter222;;");
        assert_eq!(qr.modules.len(), (qr.size * qr.size) as usize);
        let scan = wifi_parse_qr(qr.text).unwrap();
        assert_eq!((scan.wifi.ssid.as_str(), scan.password.as_str()), ("Home", "hunter222"));
        assert!(wifi_parse_qr("hello".into()).is_none());
    }

    #[test]
    fn join_approve_and_vault_clip_sync_through_the_ffi_types() {
        let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let a = start(da.path(), "laptop");
        let b = start(db.path(), "phone");
        assert_eq!(a.init().unwrap().split_whitespace().count(), 24);
        let id = a.vault_put(None, "GitHub".into(), "https://github.com".into(), "me".into(), "hunter2".into(), "".into(), "JBSW Y3DP EHPK 3PXP".into(),
            vec![FieldInfo { label: " Recovery code ".into(), value: "1234-5678".into(), secret: true }]).unwrap();
        assert_eq!(a.vault_list().unwrap()[0].fields, vec!["Recovery code".to_string()]);

        let a_port: u16 = a.status().listen.rsplit(':').next().unwrap().parse().unwrap();
        let code = b.join_start(vec![format!("127.0.0.1:{a_port}")]).unwrap();
        let pending = wait("pending", || a.pending().into_iter().next());
        assert_eq!(pending.code, code, "both sides must show the same code");
        a.approve(code).unwrap();
        wait("approved", || b.status().join_granted.then_some(()));
        assert!(!b.status().initialized, "not before the code is confirmed here");
        b.join_confirm(true).unwrap();
        wait("joined", || b.status().initialized.then_some(()));
        let b_port: u16 = b.status().listen.rsplit(':').next().unwrap().parse().unwrap();
        a.add_peer(format!("127.0.0.1:{b_port}")).unwrap();

        let got = wait("vault sync", || b.vault_get(id.clone()).ok());
        assert_eq!(got.password, "hunter2");
        assert_eq!(got.fields, vec![FieldInfo { label: "Recovery code".into(), value: "1234-5678".into(), secret: true }]);
        // The one-time-code setup syncs with the login, in canonical form, and both devices compute the same code.
        assert!(got.otp.starts_with("otpauth://totp/GitHub:me?secret=JBSWY3DPEHPK3PXP"), "{}", got.otp);
        let (ca, cb) = (a.vault_code(id.clone()).unwrap(), b.vault_code(id.clone()).unwrap());
        assert_eq!(ca.code.len(), 6);
        assert!(ca.code == cb.code || cb.remaining == ca.period, "same code unless the period just turned");
        assert!(otp_normalise("not a secret!".into(), "".into(), "".into()).is_err());
        assert_eq!(b.devices().unwrap().len(), 2);

        // A clip announced on A is fetched lazily on B.
        wait("link", || (a.status().connected > 0 && b.status().connected > 0).then_some(()));
        let cid = a.clip_send(b"hello from the laptop".to_vec(), "text/plain".into(), None, false).unwrap();
        let row = wait("announce", || b.clip_list(10).unwrap().into_iter().find(|c| c.id == cid));
        assert!(!row.cached);
        assert_eq!(b.clip_content(cid).unwrap(), b"hello from the laptop");

        // The read-only reader sees B's state without networking.
        let r = HushReader::open(db.path().to_string_lossy().into(), None, true).unwrap();
        assert_eq!(r.vault_list().unwrap().len(), 1);
        assert!(r.vault_list().unwrap()[0].has_otp);
        assert_eq!(r.vault_code(id.clone()).unwrap().code.len(), 6, "the AutoFill reader computes codes too");
        assert_eq!(r.vault_get(id).unwrap().username, "me");
        let clips = r.clip_list(10).unwrap();
        assert_eq!(clips.len(), 1);
        assert_eq!(r.clip_text(clips[0].id.clone()).unwrap().as_deref(), Some("hello from the laptop"));
        a.shutdown();
        b.shutdown();
    }

    #[test]
    fn discovered_addresses_keep_scoped_link_local_and_drop_the_rest() {
        let got = parse_discovered_addrs(&[
            "192.168.1.10:4433".into(),
            "[fe80::1%4]:4433".into(),
            "[fe80::1]:4433".into(),
            "[2001:db8::1]:4433".into(),
            "[::1]:4433".into(),
            "nonsense".into(),
        ]);
        let got: Vec<String> = got.iter().map(|a| a.to_string()).collect();
        assert_eq!(got, ["192.168.1.10:4433", "[fe80::1%4]:4433", "[2001:db8::1]:4433"]);
    }

    /// The path iOS takes: the engine's mDNS is off and the app reports Bonjour results.
    #[test]
    fn platform_discovery_lists_devices_and_dials_ours() {
        let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let a = start(da.path(), "laptop");
        let b = start(db.path(), "phone");
        a.init().unwrap();

        // Nothing fixed is advertised: a random id, a token instead of the network id, and no names while nobody
        // nearby could join.
        let quiet = a.advertisement().unwrap();
        assert_eq!(quiet.key.len(), 64);
        assert_ne!(quiet.key, a.status().device_key);
        assert_eq!(quiet.instance, quiet.key[..16]);
        assert!(!quiet.net.is_empty() && Some(quiet.net.clone()) != a.status().net_id);
        assert_eq!((quiet.name.as_str(), quiet.identity_name.as_str()), ("", ""));
        let bad = b.advertisement().unwrap();
        assert_eq!(bad.net, "", "no identity yet, no net");
        assert_eq!(bad.name, "phone", "a device with no identity shows its name");

        // A sees a device with no identity nearby, so it shows its names for a while.
        a.note_discovered(bad.name.clone(), bad.key.clone(), bad.net.clone(), String::new(), vec![]);
        let ad = a.advertisement().unwrap();
        assert_eq!(ad.name, "laptop");

        // B (not yet joined) lists A, and can join it with the addresses it was given.
        let addr = format!("127.0.0.1:{}", ad.port);
        b.note_discovered(ad.name.clone(), ad.key.clone(), ad.net.clone(), String::new(), vec![addr.clone()]);
        let seen = b.discovered();
        assert_eq!(seen.len(), 1);
        assert_eq!((seen[0].name.as_str(), seen[0].addrs.clone(), seen[0].ours), ("laptop", vec![addr.clone()], false));
        // A record without a name is not offered for joining.
        b.note_discovered(String::new(), "11".repeat(32), quiet.net.clone(), String::new(), vec![addr.clone()]);
        assert_eq!(b.discovered().len(), 1);

        // Our own advertisement and malformed keys are ignored.
        let me = b.advertisement().unwrap();
        b.note_discovered(me.name, me.key, me.net, String::new(), vec![addr.clone()]);
        b.note_discovered("x".into(), "zz".into(), "".into(), String::new(), vec![]);
        assert_eq!(b.discovered().len(), 1);

        let code = b.join_start(seen[0].addrs.clone()).unwrap();
        wait("pending", || a.pending().into_iter().next());
        a.approve(code).unwrap();
        wait("approved", || b.status().join_granted.then_some(()));
        assert!(!b.status().initialized, "not before the code is confirmed here");
        b.join_confirm(true).unwrap();
        wait("joined", || b.status().initialized.then_some(()));

        // A learns of B only through a reported discovery (no add_peer): it recognises the token and dials it.
        let bd = b.advertisement().unwrap();
        assert_eq!(bd.net, a.advertisement().unwrap().net, "after joining, B shows the same token as A");
        a.note_discovered(bd.name, bd.key.clone(), bd.net, String::new(), vec![format!("127.0.0.1:{}", bd.port)]);
        wait("link", || (a.status().connected > 0 && b.status().connected > 0).then_some(()));

        b.forget_discovered(ad.key);
        assert!(b.discovered().is_empty());
        a.shutdown();
        b.shutdown();
    }

    #[test]
    fn reader_refuses_an_uninitialised_device() {
        let d = tempfile::tempdir().unwrap();
        let _h = start(d.path(), "fresh");
        assert!(HushReader::open(d.path().to_string_lossy().into(), None, true).is_err());
    }
}
