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
use std::collections::{BTreeMap, HashSet};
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
    pub listen: String,
    pub devices: u32,
    pub connected: u32,
    pub joining_code: Option<String>,
    pub pending_joins: u32,
    pub revoked: bool,
    pub key_epoch: Option<u32>,
    pub paused: bool,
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
}

#[derive(uniffi::Record)]
pub struct EntrySummary {
    pub id: String,
    pub title: String,
    pub url: String,
    pub username: String,
}

#[derive(uniffi::Record)]
pub struct EntryDetail {
    pub id: String,
    pub title: String,
    pub url: String,
    pub username: String,
    pub password: String,
    pub notes: String,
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

/// Implemented by the Android app over the Android Keystore: encrypts a small secret under a
/// non-exportable key that never leaves the Keystore. `name` must be bound as associated data.
#[uniffi::export(with_foreign)]
pub trait KeyWrapper: Send + Sync {
    fn wrap(&self, name: String, plain: Vec<u8>) -> Result<Vec<u8>, HushError>;
    fn unwrap(&self, name: String, wrapped: Vec<u8>) -> Result<Vec<u8>, HushError>;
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
            listen: s.listen,
            devices: s.devices as u32,
            connected: s.connected as u32,
            joining_code: s.joining_code,
            pending_joins: s.pending_joins as u32,
            revoked: s.revoked,
            key_epoch: s.key_epoch,
            paused: self.d.paused(),
        }
    }

    /// Create a new identity. Returns the 24-word recovery phrase; show it once.
    pub fn init(&self) -> Res<String> {
        Ok(self.d.init()?)
    }

    pub fn restore(&self, phrase: String) -> Res<()> {
        Ok(self.d.restore(&phrase)?)
    }

    pub fn discovered(&self) -> Vec<DiscoveredInfo> {
        let ours = self.d.status().net_id;
        self.d
            .discovered()
            .into_iter()
            .map(|x| DiscoveredInfo {
                ours: ours.as_deref() == Some(x.net.as_str()),
                name: x.name,
                key: x.key,
                net: x.net,
                addrs: x.addrs.iter().map(|a| a.to_string()).collect(),
            })
            .collect()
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

    pub fn vault_list(&self) -> Res<Vec<EntrySummary>> {
        Ok(self
            .d
            .vault_list()?
            .into_iter()
            .map(|e| EntrySummary { id: e.id, title: e.title, url: e.url, username: e.username })
            .collect())
    }

    pub fn vault_get(&self, id: String) -> Res<EntryDetail> {
        let raw = unhex16(&id)?;
        let e = self.d.vault_get(&raw)?.ok_or_else(|| fail("no such entry"))?;
        Ok(EntryDetail { id, title: e.title.clone(), url: e.url.clone(), username: e.username.clone(), password: e.password.clone(), notes: e.notes.clone() })
    }

    /// Create (`id` None) or replace an entry. Returns its id.
    pub fn vault_put(&self, id: Option<String>, title: String, url: String, username: String, password: String, notes: String) -> Res<String> {
        let _rt = self.rt.enter(); // broadcasting spawns tasks; callers are arbitrary threads
        let raw: Option<EntryId> = id.as_deref().map(unhex16).transpose()?;
        let entry = hush_vault::Entry { title, url, username, password, notes };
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
        let revoked: HashSet<[u8; 32]> = store.revocations().map_err(fail)?.into_iter().map(|r| r.device).collect();
        let mut trusted = HashSet::new();
        let mut names = Vec::new();
        for c in store.certs().map_err(fail)? {
            if c.verify(&idp).is_ok() && !revoked.contains(&c.device) {
                trusted.insert(c.device);
                names.push((hex::encode(c.device), c.name));
            }
        }
        let mut lww = LwwMap::new();
        for op in store.load_ops().map_err(fail)? {
            let _ = lww.apply(&op, &trusted);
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
                Some(EntrySummary { id: hex::encode(id), title: e.title.clone(), url: e.url.clone(), username: e.username.clone() })
            })
            .collect();
        out.sort_by_key(|e| e.title.to_lowercase());
        Ok(out)
    }

    pub fn vault_get(&self, id: String) -> Res<EntryDetail> {
        let raw = unhex16(&id)?;
        let g = self.snap.lock().unwrap();
        let s = g.as_ref().ok_or_else(|| fail("not loaded"))?;
        let blob = s.lww.get(&raw).ok_or_else(|| fail("no such entry"))?;
        let e = open_entry(&s.keys, &raw, blob).ok_or_else(|| fail("cannot decrypt this entry yet"))?;
        Ok(EntryDetail { id, title: e.title.clone(), url: e.url.clone(), username: e.username.clone(), password: e.password.clone(), notes: e.notes.clone() })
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
    fn join_approve_and_vault_clip_sync_through_the_ffi_types() {
        let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let a = start(da.path(), "laptop");
        let b = start(db.path(), "phone");
        assert_eq!(a.init().unwrap().split_whitespace().count(), 24);
        let id = a.vault_put(None, "GitHub".into(), "https://github.com".into(), "me".into(), "hunter2".into(), "".into()).unwrap();

        let a_port: u16 = a.status().listen.rsplit(':').next().unwrap().parse().unwrap();
        let code = b.join_start(vec![format!("127.0.0.1:{a_port}")]).unwrap();
        let pending = wait("pending", || a.pending().into_iter().next());
        assert_eq!(pending.code, code, "both sides must show the same code");
        a.approve(code).unwrap();
        wait("joined", || b.status().initialized.then_some(()));
        let b_port: u16 = b.status().listen.rsplit(':').next().unwrap().parse().unwrap();
        a.add_peer(format!("127.0.0.1:{b_port}")).unwrap();

        let got = wait("vault sync", || b.vault_get(id.clone()).ok());
        assert_eq!(got.password, "hunter2");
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
        assert_eq!(r.vault_get(id).unwrap().username, "me");
        let clips = r.clip_list(10).unwrap();
        assert_eq!(clips.len(), 1);
        assert_eq!(r.clip_text(clips[0].id.clone()).unwrap().as_deref(), Some("hello from the laptop"));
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
