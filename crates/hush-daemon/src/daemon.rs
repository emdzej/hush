//! The Hush engine: owns identity, vault, clips and the connections to other devices.

use crate::error::{Error, Result};
use crate::proto::{Grant, Req, Resp};
use hush_core::crypto::SecretKey;
use hush_core::hlc::Clock;
use hush_core::identity::{issue_cert, revoke, sign_name, BackupKey, Charter, DeviceCert, DeviceKey, Identity, IdentityName, PublicKey, Revocation, StmtHash};
use hush_core::membership::Membership;
use hush_core::oplog::{EntryId, LwwMap, Op, OpKind, SignedOp};
use hush_keystore::KeyStore;
use hush_net::frame::{read_msg, write_msg};
use hush_net::{policy_any, Node};
use hush_store::{ClipId, ClipMeta, ClipRow, Store};
use hush_vault::Entry;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tokio::sync::oneshot;

pub struct Config {
    pub data_dir: PathBuf,
    pub keystore: Arc<dyn KeyStore>,
    /// Namespaces key store entries so several profiles can share one OS store.
    pub profile: String,
    pub listen: SocketAddr,
    pub device_name: String,
    pub mdns: bool,
    pub clipboard: bool,
    /// Look for this identity's devices over Bluetooth LE (desktops; phones drive their radio themselves).
    pub ble: bool,
    /// How long clips are kept. Default 24 h.
    pub clip_ttl_ms: u64,
    /// Largest clip accepted (default 100 MB).
    pub max_clip_bytes: u64,
    /// How often to (re)dial known peers and prune expired clips.
    pub maintain_every: Duration,
    /// Where to write a daily backup of the passwords, sealed so only the recovery phrase opens it. None: no
    /// automatic backups.
    pub backup_dir: Option<PathBuf>,
    /// How many automatic backups to keep. Default 7.
    pub backup_keep: usize,
    /// Time between automatic backups. Default 24 h.
    pub backup_every: Duration,
    /// Lock after this long without a sensitive request: revealing a password or code, exporting, deleting,
    /// approving or removing a device then needs an unlock. None (the default): never locks, for engines
    /// embedded in an app that guards them itself.
    pub lock_after: Option<Duration>,
    /// Confirms the person at the device before an unlock, given the reason to show. None: unlocking needs no
    /// confirmation (platforms without a check yet).
    pub presence: Option<Presence>,
}

/// See [`Config::presence`]. Blocking; called off the async runtime.
pub type Presence = Arc<dyn Fn(&str) -> bool + Send + Sync>;

impl Config {
    pub fn new(data_dir: impl Into<PathBuf>, keystore: Arc<dyn KeyStore>) -> Self {
        Self {
            data_dir: data_dir.into(),
            keystore,
            profile: "default".into(),
            listen: "0.0.0.0:0".parse().unwrap(),
            device_name: "device".into(),
            mdns: true,
            ble: false,
            clipboard: true,
            clip_ttl_ms: 24 * 3600 * 1000,
            max_clip_bytes: 100 * 1024 * 1024,
            maintain_every: Duration::from_secs(3),
            backup_dir: None,
            backup_keep: 7,
            backup_every: Duration::from_secs(24 * 3600),
            lock_after: None,
            presence: None,
        }
    }
}

/// How long an mDNS advertisement id and network token last.
const ADVERT_WINDOW_SECS: u64 = 900;
/// How long after seeing a device without an identity this one shows its names.
const JOINER_NEAR_MS: u64 = 10 * 60 * 1000;

/// Most devices kept in the list of devices seen on the network.
const MAX_DISCOVERED: usize = 256;

/// Lifetime of a clip sent with `hush secret`.
pub const SECRET_TTL_MS: u64 = 60_000;

const META_PREVIEWS: &str = "clip_previews";
/// How long clips are kept (ms, little-endian u64) and how many at most (u32, 0 = no limit). Per device.
const META_KEEP_MS: &str = "clip_keep_ms";
const META_KEEP_COUNT: &str = "clip_keep_count";
/// The shortest "keep clips for" accepted.
pub const MIN_KEEP_MS: u64 = 60_000;
/// Largest text clip this device reads to show its own preview.
const LOCAL_SNIPPET_MAX: u64 = 64 * 1024;

fn snippet_of(content: &[u8]) -> String {
    String::from_utf8_lossy(&content[..content.len().min(1024)]).chars().take(80).collect()
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Short code both users compare when approving a device. Derived from both device keys and a fresh
/// nonce from each side. The joiner commits to its nonce (`join_commit`) before it sees the approver's and
/// the approver answers before it sees the joiner's, so neither can try values until a wanted code comes
/// out: an impostor, or a man in the middle (who must use different keys on each leg), gets one guess in a
/// million per attempt.
pub fn sas(joiner: &PublicKey, approver: &PublicKey, joiner_nonce: &[u8; 32], approver_nonce: &[u8; 32]) -> String {
    let mut h = Sha256::new();
    h.update(b"hush/sas/v2");
    h.update(joiner);
    h.update(approver);
    h.update(joiner_nonce);
    h.update(approver_nonce);
    let d = h.finalize();
    // 2^64 mod 10^6 leaves a bias far below anything a guess could use.
    let n = u64::from_be_bytes([d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]) % 1_000_000;
    format!("{:03} {:03}", n / 1000, n % 1000)
}

/// What the joiner sends first: a commitment to its nonce, bound to both device keys.
pub fn join_commit(joiner: &PublicKey, approver: &PublicKey, joiner_nonce: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"hush/join-commit/v1");
    h.update(joiner);
    h.update(approver);
    h.update(joiner_nonce);
    h.finalize().into()
}

fn nonce() -> [u8; 32] {
    *SecretKey::generate().as_bytes()
}

/// A device name as sent by a device nobody has approved yet: shown in the approval prompt, so no control
/// characters and a bounded length.
fn clean_name(name: &str) -> String {
    let n: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
    let n = n.trim();
    if n.is_empty() { "Unnamed device".into() } else { n.to_owned() }
}

/// A join that has been opened but whose code is not fixed yet (the joiner has not shown its nonce).
struct JoinOffer {
    name: String,
    /// The joiner's encryption key, for its certificate.
    enc: Option<PublicKey>,
    commit: [u8; 32],
    nonce: [u8; 32],
    at_ms: u64,
}

const MAX_PENDING_JOINS: usize = 8;
/// Join requests waiting at once from one address.
const MAX_PENDING_PER_ADDR: usize = 2;
/// Connections from devices we do not trust, served at once: overall and from one address.
const MAX_UNTRUSTED_CONNS: usize = 32;
const MAX_UNTRUSTED_PER_ADDR: usize = 4;
/// Requests one untrusted connection may make, and how large each may be. A join needs two; a certificate a few KB.
const MAX_UNTRUSTED_REQUESTS: usize = 16;
const MAX_UNTRUSTED_MSG: usize = 256 * 1024;
const JOIN_OFFER_TTL_MS: u64 = 30_000;

pub(crate) fn net_id(identity: &PublicKey) -> String {
    hex::encode(&Sha256::digest(identity)[..8])
}

#[derive(Clone, Debug)]
pub struct PeerInfo {
    pub name: String,
    pub addrs: Vec<SocketAddr>,
}

pub struct PendingJoin {
    pub code: String,
    pub name: String,
    pub key: PublicKey,
    enc: Option<PublicKey>,
    ip: Option<std::net::IpAddr>,
    reply: oneshot::Sender<Option<Grant>>,
}

pub struct Inner {
    pub cfg: Config,
    pub(crate) store: Mutex<Store>,
    pub(crate) device: DeviceKey,
    pub(crate) node: Node,
    /// QUIC over non-IP links (Bluetooth LE): the platform moves frames through `link_hub`.
    link_hub: hush_net::link::LinkHub,
    link_node: Node,
    link_out: Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<hush_net::link::Outbound>>>,
    identity_pub: RwLock<Option<PublicKey>>,
    /// This device's X25519 key: the other devices seal vault keys to it.
    enc: BackupKey,
    /// Every vault key epoch this device holds. New entries use the newest; old ones stay readable.
    vault_keys: RwLock<BTreeMap<u32, SecretKey>>,
    /// Who belongs to the identity, worked out from every certificate and removal held (hush_core::membership).
    membership: RwLock<Membership>,
    /// When a device on our network that we do not trust yet was last tried (it may have been restored from the
    /// recovery phrase, and then shows its certificate).
    tried: Mutex<HashMap<PublicKey, u64>>,
    lww: Mutex<LwwMap>,
    /// Unlocked until this time (ms); see `Config::lock_after`.
    unlocked_until: Mutex<u64>,
    /// One unlock prompt at a time: a second request waits for the first answer.
    unlocking: tokio::sync::Mutex<()>,
    clock: Mutex<Clock>,
    conns: Mutex<HashMap<PublicKey, quinn::Connection>>,
    pub(crate) known: Mutex<HashMap<PublicKey, PeerInfo>>,
    /// Addresses added by hand, to dial before their key is known.
    manual: Mutex<Vec<SocketAddr>>,
    pending: Mutex<Vec<PendingJoin>>,
    join_offers: Mutex<HashMap<PublicKey, JoinOffer>>,
    joining: Mutex<Option<String>>,
    /// The person's answer on this (joining) device: does the approving device show the same code? A grant is
    /// taken only after a yes, so a device that answers our join request pretending to be one of ours cannot pull
    /// this device into its own network. None until answered.
    join_answer: tokio::sync::watch::Sender<Option<bool>>,
    /// The approving device has approved; the grant waits for `join_answer`.
    join_granted: std::sync::atomic::AtomicBool,
    /// Devices seen on the network (mDNS), whether or not they are ours.
    pub(crate) discovered: Mutex<HashMap<String, Discovered>>,
    /// Open connections from untrusted devices, by address.
    untrusted: Mutex<HashMap<std::net::IpAddr, usize>>,
    /// The random advertisement id and the window it was made for.
    advert_id: Mutex<(u64, String)>,
    /// When a device without an identity (one that may want to join) was last seen advertising.
    joiner_seen_ms: std::sync::atomic::AtomicU64,
    /// Addresses of our own devices found by their token, and when each was last dialled.
    tried_addrs: Mutex<HashMap<SocketAddr, u64>>,
    /// While set, local copies are not recorded or announced.
    pub paused: std::sync::atomic::AtomicBool,
    closed: std::sync::atomic::AtomicBool,
}

#[derive(Clone, Debug)]
pub struct Discovered {
    /// Empty while the device does not show its name (see [`Daemon::advertisement`]).
    pub name: String,
    /// The identity's name as the device advertises it (unverified until joined); empty if none.
    pub identity_name: String,
    /// A random id for this advertisement, not the device key; it changes every 15 minutes.
    pub key: String,
    /// The rotating network token (hex), empty before the device has an identity.
    pub net: String,
    pub addrs: Vec<SocketAddr>,
    /// Set by the engine: the token is this identity's, so the device is one of ours.
    pub ours: bool,
}

/// What this device puts in its mDNS (or Bonjour) record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Advert {
    /// Random per 15-minute window: the record's instance name and its `key` value.
    pub id: String,
    /// The network token, empty before an identity.
    pub net: String,
    /// Empty unless a device that wants to join is nearby (or this one has no identity yet).
    pub name: String,
    pub identity_name: String,
}

#[derive(Clone)]
pub struct Daemon {
    pub(crate) inner: Arc<Inner>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Status {
    pub device_name: String,
    pub device_key: String,
    pub initialized: bool,
    pub net_id: Option<String>,
    /// The identity's human name, if one was given.
    pub identity_name: Option<String>,
    pub listen: String,
    pub devices: usize,
    pub connected: usize,
    pub joining_code: Option<String>,
    /// While joining: the other device approved, and the grant waits for this device to confirm the code.
    #[serde(default)]
    pub join_granted: bool,
    /// While joining: the code was confirmed here.
    #[serde(default)]
    pub join_confirmed: bool,
    pub pending_joins: usize,
    /// This device has been removed from its network by another device.
    pub revoked: bool,
    /// Two of this identity's devices removed each other; the recovery phrase settles it.
    #[serde(default)]
    pub removal_conflict: bool,
    /// Local copies are not being recorded.
    pub paused: bool,
    /// Text clips are announced with their first 80 characters. Off by default.
    #[serde(default)]
    pub previews: bool,
    /// How long this device keeps clips, and the clips it copies last everywhere (ms).
    #[serde(default)]
    pub clip_keep_ms: u64,
    /// The most clips this device keeps; 0 means no limit. Pinned clips do not count.
    #[serde(default)]
    pub clip_keep_count: u32,
    pub key_epoch: Option<u32>,
    /// When the last backup (automatic or not) was written.
    #[serde(default)]
    pub last_backup_ms: Option<u64>,
    /// Where automatic backups go, if anywhere.
    #[serde(default)]
    pub backup_dir: Option<String>,
    /// Passwords cannot be revealed, exported or deleted, nor devices approved or removed, until unlocked.
    #[serde(default)]
    pub locked: bool,
    /// Whether this engine locks at all.
    #[serde(default)]
    pub lock_enabled: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EntrySummary {
    pub id: String,
    pub title: String,
    pub url: String,
    pub username: String,
    /// The login has a one-time-code setup.
    #[serde(default)]
    pub has_otp: bool,
    /// A Wi-Fi network rather than a login.
    #[serde(default)]
    pub wifi: bool,
    /// The labels of the entry's extra fields, in order (not their values).
    #[serde(default)]
    pub fields: Vec<String>,
    /// The entry has a password (an API key may have only fields).
    #[serde(default = "yes")]
    pub has_password: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ClipSummary {
    pub id: String,
    pub origin: String,
    pub origin_name: String,
    pub created_ms: u64,
    pub mime: String,
    pub size: u64,
    pub name: Option<String>,
    pub secret: bool,
    pub snippet: Option<String>,
    pub cached: bool,
    pub pinned: bool,
    pub online: bool,
}

fn ks_name(profile: &str, name: &str) -> String {
    format!("{profile}/{name}")
}

fn arr32(v: &[u8]) -> Result<[u8; 32]> {
    v.try_into().map_err(|_| Error::msg("stored key has the wrong length"))
}

impl Daemon {
    /// Open (or create) the device state and start networking.
    pub async fn start(cfg: Config) -> Result<Self> {
        std::fs::create_dir_all(&cfg.data_dir)?;
        // Owner-only from the start: the database, keys and backups are created inside it before any socket exists.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&cfg.data_dir, std::fs::Permissions::from_mode(0o700))?;
        }
        let ks = cfg.keystore.clone();
        let get_or_create = |name: &str| -> Result<[u8; 32]> {
            let n = ks_name(&cfg.profile, name);
            if let Some(v) = ks.get(&n)? {
                return arr32(&v);
            }
            let k = *SecretKey::generate().as_bytes();
            ks.put(&n, &k)?;
            Ok(k)
        };
        let device = DeviceKey::from_bytes(&get_or_create("device-key")?);
        let enc = BackupKey::from_secret(get_or_create("enc-key")?);
        let db_key = SecretKey::from_bytes(get_or_create("db-key")?);
        let store = Store::open(cfg.data_dir.join("hush.db"), &db_key)?;

        let identity_pub = match store.meta_get("identity-pub")? {
            Some(v) => Some(arr32(&v)?),
            None => None,
        };
        // Installs from before devices vouched for each other kept the identity key here. Use it once to publish
        // the key backups are sealed to, then delete it: no device may act as the identity.
        if let Some(v) = ks.get(&ks_name(&cfg.profile, "identity-seed"))? {
            let id = Identity::from_seed(&arr32(&v)?);
            if identity_pub == Some(id.public()) && store.meta_get("charter")?.is_none() {
                store.meta_set("charter", &serde_json::to_vec(&id.charter(now_ms())).expect("a charter serialises"))?;
            }
            ks.delete(&ks_name(&cfg.profile, "identity-seed"))?;
        }
        let vault_keys = load_vault_keys(&*ks, &cfg.profile)?;
        let membership = match identity_pub {
            Some(idp) => Membership::evaluate(&idp, &store.certs()?, &store.revocations()?),
            None => Membership::default(),
        };

        let manual: Vec<SocketAddr> = store
            .meta_get("manual-peers")?
            .and_then(|v| serde_json::from_slice::<Vec<String>>(&v).ok())
            .map(|l| l.iter().filter_map(|a| a.parse().ok()).collect())
            .unwrap_or_default();

        let node = Node::bind(cfg.listen, &device, policy_any())?;
        let (link_hub, link_out) = hush_net::link::LinkHub::new();
        let link_node = Node::bind_link(link_hub.clone(), &device, policy_any())?;
        let mut lww = LwwMap::new();
        let mut clock = Clock::default();
        for op in store.load_ops()? {
            clock.observe(op.op.hlc, now_ms());
            let _ = lww.apply_if(&op, |o, h| membership.accepts_op(&o.device, h, o.hlc.wall_ms));
        }

        let inner = Arc::new(Inner {
            cfg,
            store: Mutex::new(store),
            device,
            node,
            link_hub,
            link_node,
            link_out: Mutex::new(Some(link_out)),
            identity_pub: RwLock::new(identity_pub),
            enc,
            vault_keys: RwLock::new(vault_keys),
            membership: RwLock::new(membership),
            tried: Mutex::new(HashMap::new()),
            lww: Mutex::new(lww),
            unlocked_until: Mutex::new(0),
            unlocking: tokio::sync::Mutex::new(()),
            clock: Mutex::new(clock),
            conns: Mutex::new(HashMap::new()),
            known: Mutex::new(HashMap::new()),
            manual: Mutex::new(manual),
            pending: Mutex::new(Vec::new()),
            join_offers: Mutex::new(HashMap::new()),
            joining: Mutex::new(None),
            join_answer: tokio::sync::watch::channel(None).0,
            join_granted: std::sync::atomic::AtomicBool::new(false),
            discovered: Mutex::new(HashMap::new()),
            untrusted: Mutex::new(HashMap::new()),
            advert_id: Mutex::new((u64::MAX, String::new())),
            joiner_seen_ms: std::sync::atomic::AtomicU64::new(0),
            tried_addrs: Mutex::new(HashMap::new()),
            paused: std::sync::atomic::AtomicBool::new(false),
            closed: std::sync::atomic::AtomicBool::new(false),
        });
        let d = Daemon { inner };
        d.refresh_own_cert();
        d.on_membership();
        d.spawn_accept();
        d.spawn_maintain();
        if d.inner.cfg.mdns {
            crate::discovery::spawn(d.clone());
        }
        if d.inner.cfg.clipboard {
            crate::clipboard::spawn(d.clone());
        }
        #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
        if d.inner.cfg.ble {
            crate::ble::spawn(d.clone());
        }
        Ok(d)
    }

    // ---- lock --------------------------------------------------------------

    pub fn locked(&self) -> bool {
        self.inner.cfg.lock_after.is_some() && now_ms() >= *self.inner.unlocked_until.lock().unwrap()
    }

    /// For sensitive requests: fail with `Error::Locked` when locked, else keep it unlocked for another
    /// `lock_after` (the lock is an idle timeout).
    pub fn require_unlocked(&self) -> Result<()> {
        let Some(after) = self.inner.cfg.lock_after else { return Ok(()) };
        let mut until = self.inner.unlocked_until.lock().unwrap();
        let now = now_ms();
        if now >= *until {
            return Err(Error::Locked);
        }
        *until = now + after.as_millis() as u64;
        Ok(())
    }

    /// Unlock, after the person at the device confirms (`Config::presence`, with `reason` in the prompt).
    /// Already unlocked: just extends the time.
    pub async fn unlock(&self, reason: &str) -> Result<()> {
        let Some(after) = self.inner.cfg.lock_after else { return Ok(()) };
        let _one = self.inner.unlocking.lock().await;
        if self.require_unlocked().is_ok() {
            return Ok(());
        }
        if let Some(p) = self.inner.cfg.presence.clone() {
            let reason = reason.to_owned();
            let ok = tokio::task::spawn_blocking(move || p(&reason)).await.unwrap_or(false);
            if !ok {
                return Err(Error::msg("not unlocked: the confirmation was cancelled or failed"));
            }
        }
        *self.inner.unlocked_until.lock().unwrap() = now_ms() + after.as_millis() as u64;
        Ok(())
    }

    /// Ask the person to confirm one action (Touch ID or the login password), every time, unlocked or not: approving
    /// a device, removing one and exporting every password (M14, H2). Without a lock (or a way to ask) there is
    /// nothing to ask, and the action goes ahead as before.
    pub async fn confirm(&self, reason: &str) -> Result<()> {
        if self.inner.cfg.lock_after.is_none() {
            return Ok(());
        }
        let Some(p) = self.inner.cfg.presence.clone() else { return Ok(()) };
        let _one = self.inner.unlocking.lock().await;
        let reason = reason.to_owned();
        if tokio::task::spawn_blocking(move || p(&reason)).await.unwrap_or(false) {
            Ok(())
        } else {
            Err(Error::msg("not confirmed: the confirmation was cancelled or failed"))
        }
    }

    /// Lock now.
    pub fn lock(&self) {
        *self.inner.unlocked_until.lock().unwrap() = 0;
    }

    /// Stop networking: close every connection and the listening socket. State on disk is untouched,
    /// so a new `Daemon::start` on the same data directory resumes where this one left off.
    pub fn shutdown(&self) {
        self.inner.closed.store(true, std::sync::atomic::Ordering::Relaxed);
        for (_, c) in self.inner.conns.lock().unwrap().drain() {
            c.close(0u32.into(), b"shutdown");
        }
        self.inner.node.close();
        self.inner.link_node.close();
        // Release the database file and its locks now rather than when the last reference goes.
        if let Ok(mut s) = self.inner.store.lock() {
            s.close();
        }
    }

    fn is_closed(&self) -> bool {
        self.inner.closed.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// While paused, local copies are not recorded or announced.
    pub fn set_paused(&self, paused: bool) {
        self.inner.paused.store(paused, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn paused(&self) -> bool {
        self.inner.paused.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Whether this device announces text clips with a preview of their first characters. Off by default: the
    /// preview reaches every device at once, before anyone pastes, and a password copied from another app would
    /// travel in it whole. Other devices then see only the kind and size until they fetch the content.
    pub fn previews(&self) -> bool {
        matches!(self.inner.store.lock().unwrap().meta_get(META_PREVIEWS), Ok(Some(v)) if v == [1])
    }

    pub fn set_previews(&self, on: bool) -> Result<()> {
        Ok(self.inner.store.lock().unwrap().meta_set(META_PREVIEWS, &[on as u8])?)
    }

    /// How long clips are kept here (ms) and how many at most (0: no limit). The time also sets when the clips
    /// this device copies expire on every device; it is never longer than the configured `clip_ttl_ms`.
    pub fn clip_keep(&self) -> (u64, u32) {
        let s = self.inner.store.lock().unwrap();
        let max = self.inner.cfg.clip_ttl_ms;
        let ms = match s.meta_get(META_KEEP_MS) {
            Ok(Some(v)) if v.len() == 8 => u64::from_le_bytes(v[..8].try_into().unwrap()).clamp(MIN_KEEP_MS.min(max), max),
            _ => max,
        };
        let count = match s.meta_get(META_KEEP_COUNT) {
            Ok(Some(v)) if v.len() == 4 => u32::from_le_bytes(v[..4].try_into().unwrap()),
            _ => 0,
        };
        (ms, count)
    }

    pub fn set_clip_keep(&self, keep_ms: u64, keep_count: u32) -> Result<()> {
        let max = self.inner.cfg.clip_ttl_ms;
        if keep_ms < MIN_KEEP_MS.min(max) || keep_ms > max {
            return Err(Error::msg(format!("keep clips for between {} s and {} s", MIN_KEEP_MS.min(max) / 1000, max / 1000)));
        }
        {
            let s = self.inner.store.lock().unwrap();
            s.meta_set(META_KEEP_MS, &keep_ms.to_le_bytes())?;
            s.meta_set(META_KEEP_COUNT, &keep_count.to_le_bytes())?;
        }
        self.prune()?;
        Ok(())
    }

    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.inner.node.local_addr()?)
    }

    pub fn device_key(&self) -> PublicKey {
        self.inner.device.public()
    }

    pub fn initialized(&self) -> bool {
        self.inner.identity_pub.read().unwrap().is_some() && !self.inner.vault_keys.read().unwrap().is_empty()
    }

    pub fn status(&self) -> Status {
        let idp = *self.inner.identity_pub.read().unwrap();
        Status {
            device_name: self.inner.cfg.device_name.clone(),
            device_key: hex::encode(self.device_key()),
            initialized: self.initialized(),
            net_id: idp.map(|p| net_id(&p)),
            identity_name: self.identity_name().map(|n| n.name).filter(|n| !n.is_empty()),
            listen: self.local_addr().map(|a| a.to_string()).unwrap_or_default(),
            devices: self.inner.membership.read().unwrap().members().len(),
            connected: self.inner.conns.lock().unwrap().len(),
            joining_code: self.inner.joining.lock().unwrap().clone(),
            join_granted: self.inner.join_granted.load(std::sync::atomic::Ordering::SeqCst),
            join_confirmed: *self.inner.join_answer.borrow() == Some(true),
            pending_joins: self.inner.pending.lock().unwrap().len(),
            revoked: self.inner.membership.read().unwrap().is_removed(&self.device_key()),
            removal_conflict: self.inner.membership.read().unwrap().conflicts().next().is_some(),
            paused: self.inner.paused.load(std::sync::atomic::Ordering::Relaxed),
            previews: self.previews(),
            clip_keep_ms: self.clip_keep().0,
            clip_keep_count: self.clip_keep().1,
            key_epoch: self.inner.vault_keys.read().unwrap().keys().next_back().copied(),
            last_backup_ms: self.last_backup_ms(),
            backup_dir: self.backup_dir().map(|p| p.display().to_string()),
            locked: self.locked(),
            lock_enabled: self.inner.cfg.lock_after.is_some(),
        }
    }

    fn ks_put(&self, name: &str, v: &[u8]) -> Result<()> {
        Ok(self.inner.cfg.keystore.put(&ks_name(&self.inner.cfg.profile, name), v)?)
    }

    // ---- identity ------------------------------------------------------

    /// Create a new identity on this device. Returns the 24-word recovery phrase, to be shown once.
    pub fn init(&self) -> Result<String> {
        self.init_with(None, "")
    }

    /// Create a new identity with a human name, shown to devices that join it.
    pub fn init_named(&self, name: &str) -> Result<String> {
        self.init_with(None, name)
    }

    /// Join an identity again from its recovery phrase, on a fresh device: the phrase certifies it, so the
    /// identity's other devices accept it when it reaches them and seal it the vault keys. If no other device is
    /// left, bring the vault back from a backup (`restore_backup`).
    pub fn restore(&self, phrase: &str) -> Result<()> {
        self.init_with(Some(phrase), "").map(|_| ())
    }

    /// Restore, naming the identity again (the name is not part of the phrase).
    pub fn restore_named(&self, phrase: &str, name: &str) -> Result<()> {
        self.init_with(Some(phrase), name).map(|_| ())
    }

    fn init_with(&self, restore: Option<&str>, name: &str) -> Result<String> {
        if self.initialized() {
            return Err(Error::msg("this device already belongs to an identity"));
        }
        let (identity, phrase) = match restore {
            Some(p) => (Identity::from_recovery_phrase(p)?, zeroize::Zeroizing::new(String::new())),
            None => Identity::generate(),
        };
        let idp = identity.public();
        let now = now_ms();
        // The identity key signs this device's certificate and the backup key, and is then dropped: it is not
        // stored anywhere, and joining devices are vouched for by the devices that approve them.
        let cert = issue_cert(&identity, idp, self.device_key(), &self.inner.cfg.device_name, Some(self.inner.enc.public()), now);
        // A new identity starts at epoch 0. A restored one makes a key of its own at a far-off epoch (seconds since
        // 1970), so it cannot collide with the keys the identity's other devices already use; those devices seal
        // theirs to this one when they meet, and this one seals its key to them.
        let epoch = if restore.is_some() { (now / 1000) as u32 } else { 0 };
        self.add_vault_keys(vec![(epoch, *SecretKey::generate().as_bytes())])?;
        {
            let s = self.inner.store.lock().unwrap();
            s.meta_set("identity-pub", &idp)?;
            s.meta_set("charter", &serde_json::to_vec(&identity.charter(now)).expect("a charter serialises"))?;
            s.put_cert(&cert)?;
            if !name.trim().is_empty() {
                let n = sign_name(&identity, idp, name, now);
                s.meta_set("identity-name", &serde_json::to_vec(&n).expect("a name serialises"))?;
            }
        }
        *self.inner.identity_pub.write().unwrap() = Some(idp);
        drop(identity);
        self.refresh_membership();
        Ok(phrase.to_string())
    }

    /// The identity's statement of which key backups are sealed to.
    pub fn charter(&self) -> Option<Charter> {
        let v = self.inner.store.lock().unwrap().meta_get("charter").ok()??;
        let c: Charter = serde_json::from_slice(&v).ok()?;
        let idp = (*self.inner.identity_pub.read().unwrap())?;
        c.verify(&idp).is_ok().then_some(c)
    }

    fn absorb_charter(&self, c: Charter) {
        let Some(idp) = *self.inner.identity_pub.read().unwrap() else { return };
        if c.verify(&idp).is_err() || self.charter().is_some_and(|cur| cur.at_ms >= c.at_ms) {
            return;
        }
        let _ = self.inner.store.lock().unwrap().meta_set("charter", &serde_json::to_vec(&c).expect("a charter serialises"));
    }

    /// The identity's signed name, if it has one.
    pub fn identity_name(&self) -> Option<IdentityName> {
        let v = self.inner.store.lock().unwrap().meta_get("identity-name").ok()??;
        serde_json::from_slice(&v).ok()
    }

    /// Rename the identity. Any trusted device may; the change reaches the others on sync.
    pub fn set_identity_name(&self, name: &str) -> Result<()> {
        let n = {
            let idp = self.inner.identity_pub.read().unwrap().ok_or_else(|| Error::msg("not initialized"))?;
            // Strictly newer than what we hold, even if the clock is behind.
            let at = now_ms().max(self.identity_name().map_or(0, |c| c.at_ms + 1));
            sign_name(&self.inner.device, idp, name, at)
        };
        self.absorb_name(n.clone());
        self.broadcast(Req::PushName(n));
        Ok(())
    }

    fn absorb_name(&self, n: IdentityName) {
        let Some(idp) = *self.inner.identity_pub.read().unwrap() else { return };
        if n.verify(&idp).is_err() || !n.supersedes(self.identity_name().as_ref()) {
            return;
        }
        if !self.inner.membership.read().unwrap().accepts_record(&n.signer(), n.hash(), n.at_ms) {
            return;
        }
        if let Ok(v) = serde_json::to_vec(&n) {
            let _ = self.inner.store.lock().unwrap().meta_set("identity-name", &v);
        }
    }

    /// The member devices, each with the newest name and key it published.
    pub fn devices(&self) -> Result<Vec<DeviceCert>> {
        let m = self.inner.membership.read().unwrap();
        let mut out: Vec<DeviceCert> = m.members().iter().filter_map(|d| m.current(d).cloned()).collect();
        out.sort_by_key(|c| c.issued_at_ms);
        Ok(out)
    }

    // ---- joining ---------------------------------------------------------

    /// Ask the device at `addr` to let this one join. Returns the code to compare on both screens;
    /// the grant arrives in the background once the other side approves.
    pub async fn join_start(&self, addrs: Vec<SocketAddr>) -> Result<String> {
        if self.initialized() {
            return Err(Error::msg("this device already belongs to an identity"));
        }
        let (peer, addr) = self.connect_any(&addrs).await?;
        let me = self.device_key();
        let mine = nonce();
        let begin = Req::JoinBegin { name: self.inner.cfg.device_name.clone(), commit: join_commit(&me, &peer.key, &mine), enc: Some(self.inner.enc.public()) };
        let theirs = match tokio::time::timeout(Duration::from_secs(10), request(&peer.conn, &begin)).await {
            Ok(Ok(Resp::JoinNonce(n))) => n,
            Ok(Ok(Resp::Err(e))) => return Err(Error::msg(e)),
            // A device from before this exchange does not know the request and drops it.
            _ => return Err(Error::msg("that device did not answer the join request; update Hush on it and try again")),
        };
        let code = sas(&me, &peer.key, &mine, &theirs);
        self.inner.join_answer.send_replace(None);
        self.inner.join_granted.store(false, std::sync::atomic::Ordering::SeqCst);
        *self.inner.joining.lock().unwrap() = Some(code.clone());
        let d = self.clone();
        tokio::spawn(async move {
            let r = d.join_wait(peer, addr, mine).await;
            *d.inner.joining.lock().unwrap() = None;
            d.inner.join_granted.store(false, std::sync::atomic::Ordering::SeqCst);
            if let Err(e) = r {
                eprintln!("join failed: {e}");
            }
        });
        Ok(code)
    }

    /// Try every address at once (mDNS advertises all interfaces, some unreachable) and keep the first
    /// that answers.
    async fn connect_any(&self, addrs: &[SocketAddr]) -> Result<(hush_net::Peer, SocketAddr)> {
        if addrs.is_empty() {
            return Err(Error::msg("no address to connect to"));
        }
        let mut set = tokio::task::JoinSet::new();
        for a in addrs {
            let d = self.clone();
            let a = *a;
            set.spawn(async move {
                let r = tokio::time::timeout(Duration::from_secs(4), d.inner.node.connect(a)).await;
                (a, r)
            });
        }
        let mut last = Error::msg("could not connect to any address");
        while let Some(res) = set.join_next().await {
            match res {
                Ok((a, Ok(Ok(peer)))) => {
                    set.abort_all();
                    return Ok((peer, a));
                }
                Ok((_, Ok(Err(e)))) => last = e.into(),
                Ok((_, Err(_))) => last = Error::msg("connection timed out"),
                Err(_) => {}
            }
        }
        Err(last)
    }

    /// Answer on the joining device whether the approving device shows the same code. Yes: the grant is taken
    /// as soon as it arrives (or now, if it already has). No: the join stops.
    pub fn join_confirm(&self, same_code: bool) -> Result<()> {
        if self.inner.joining.lock().unwrap().is_none() {
            return Err(Error::msg("no join in progress"));
        }
        self.inner.join_answer.send_replace(Some(same_code));
        Ok(())
    }

    async fn join_answer(&self) -> Option<bool> {
        let mut rx = self.inner.join_answer.subscribe();
        rx.wait_for(|a| a.is_some()).await.ok().and_then(|a| *a)
    }

    async fn join_wait(&self, peer: hush_net::Peer, addr: SocketAddr, nonce: [u8; 32]) -> Result<()> {
        let reveal_req = Req::JoinReveal { nonce };
        let reveal = request(&peer.conn, &reveal_req);
        let resp = tokio::select! {
            r = tokio::time::timeout(Duration::from_secs(600), reveal) => r.map_err(|_| Error::msg("join timed out"))??,
            // "Not the same code" before the other side answered: stop at once.
            _ = async {
                let mut rx = self.inner.join_answer.subscribe();
                if rx.wait_for(|a| *a == Some(false)).await.is_err() { std::future::pending::<()>().await }
            } => {
                peer.conn.close(0u32.into(), b"codes differ");
                return Err(Error::msg("the codes did not match; join cancelled"));
            }
        };
        let grant = match resp {
            Resp::Grant(g) => g,
            Resp::Denied => return Err(Error::msg("join was denied")),
            Resp::Err(e) => return Err(Error::msg(e)),
            _ => return Err(Error::msg("unexpected reply to join")),
        };
        // Approved there; now the person here must say the codes match.
        self.inner.join_granted.store(true, std::sync::atomic::Ordering::SeqCst);
        match tokio::time::timeout(Duration::from_secs(600), self.join_answer()).await {
            Ok(Some(true)) => {}
            Ok(_) => return Err(Error::msg("the codes did not match; join cancelled")),
            Err(_) => return Err(Error::msg("join timed out waiting for the code to be confirmed here")),
        }
        // Accept the grant only if, by the records it carries, this device is now a member of that identity.
        let m = Membership::evaluate(&grant.identity_pub, &grant.certs, &grant.revocations);
        if !m.is_member(&self.device_key()) {
            return Err(Error::msg("the grant does not make this device a member"));
        }
        self.add_vault_keys(grant.vault_keys.clone())?;
        {
            let s = self.inner.store.lock().unwrap();
            s.meta_set("identity-pub", &grant.identity_pub)?;
            for c in grant.certs.iter().filter(|c| c.verify(&grant.identity_pub).is_ok()) {
                s.put_cert(c)?;
            }
            for r in grant.revocations.iter().filter(|r| r.verify(&grant.identity_pub).is_ok()) {
                s.put_revocation(r)?;
            }
        }
        *self.inner.identity_pub.write().unwrap() = Some(grant.identity_pub);
        if let Some(c) = grant.charter.clone() {
            self.absorb_charter(c);
        }
        self.refresh_membership();
        if let Some(n) = grant.name.clone() {
            self.absorb_name(n);
        }
        self.add_peer(addr);
        peer.conn.close(0u32.into(), b"joined");
        Ok(())
    }

    pub fn pending(&self) -> Vec<(String, String, String)> {
        self.inner.pending.lock().unwrap().iter().map(|p| (p.code.clone(), p.name.clone(), hex::encode(p.key))).collect()
    }

    /// Approve (or deny) a device waiting to join, identified by its code.
    pub fn resolve_join(&self, code: &str, approve: bool) -> Result<()> {
        let norm = |s: &str| s.chars().filter(|c| c.is_ascii_digit()).collect::<String>();
        let p = {
            let mut list = self.inner.pending.lock().unwrap();
            let want = norm(code);
            let i = list.iter().position(|p| norm(&p.code) == want).ok_or_else(|| Error::msg("no pending join with that code"))?;
            if list.iter().filter(|p| norm(&p.code) == want).count() > 1 {
                // A code names one device. If two requests show the same one, approving would be a coin toss
                // between them, so both are turned away and the real one asks again (with a new code).
                let mut i = 0;
                while i < list.len() {
                    if norm(&list[i].code) == want {
                        let _ = list.remove(i).reply.send(None);
                    } else {
                        i += 1;
                    }
                }
                return Err(Error::msg("two devices are asking with this code; start joining again on your device"));
            }
            list.remove(i)
        };
        if !approve {
            let _ = p.reply.send(None);
            return Ok(());
        }
        let grant = {
            let idp = self.inner.identity_pub.read().unwrap().ok_or_else(|| Error::msg("not initialized"))?;
            // This device vouches for the new one; the identity key is not involved (and not on any device).
            let cert = issue_cert(&self.inner.device, idp, p.key, &p.name, p.enc, now_ms());
            self.inner.store.lock().unwrap().put_cert(&cert)?;
            self.refresh_membership();
            let vault_keys: Vec<(u32, [u8; 32])> =
                self.inner.vault_keys.read().unwrap().iter().map(|(e, k)| (*e, *k.as_bytes())).collect();
            // Read these before building the grant: a store guard in the literal would live to the
            // end of the statement and `identity_name` needs the same lock.
            let name = self.identity_name();
            let charter = self.charter();
            let (certs, revocations) = {
                let s = self.inner.store.lock().unwrap();
                (s.certs()?, s.revocations()?)
            };
            Grant { identity_pub: idp, vault_keys, certs, revocations, name, charter }
        };
        let _ = p.reply.send(Some(grant));
        // Tell already-connected devices now; otherwise they would only learn of it on their next reconnect.
        if let Ok(certs) = self.inner.store.lock().unwrap().certs() {
            self.broadcast(Req::PushCerts(certs));
        }
        Ok(())
    }

    // ---- peers -----------------------------------------------------------

    /// Remember an address to dial (kept across restarts; needed where mDNS does not reach, e.g. a tailnet).
    pub fn add_peer(&self, addr: SocketAddr) {
        let list: Vec<String> = {
            let mut m = self.inner.manual.lock().unwrap();
            if !m.contains(&addr) {
                m.push(addr);
            }
            m.iter().map(|a| a.to_string()).collect()
        };
        if let Ok(v) = serde_json::to_vec(&list) {
            let _ = self.inner.store.lock().unwrap().meta_set("manual-peers", &v);
        }
    }

    pub fn manual_peers(&self) -> Vec<SocketAddr> {
        self.inner.manual.lock().unwrap().clone()
    }

    pub fn note_peer(&self, key: PublicKey, name: String, addrs: Vec<SocketAddr>) {
        self.inner.known.lock().unwrap().insert(key, PeerInfo { name, addrs });
    }

    pub fn peers(&self) -> Vec<(String, String, bool, Vec<SocketAddr>)> {
        let conns = self.inner.conns.lock().unwrap();
        let known = self.inner.known.lock().unwrap();
        let certs = self.devices().unwrap_or_default();
        certs
            .iter()
            .filter(|c| c.device != self.device_key())
            .map(|c| {
                let addrs = known.get(&c.device).map(|p| p.addrs.clone()).unwrap_or_default();
                (c.name.clone(), hex::encode(c.device), conns.contains_key(&c.device), addrs)
            })
            .collect()
    }

    pub fn data_dir(&self) -> &std::path::Path {
        &self.inner.cfg.data_dir
    }

    /// Devices that show a name: those a person can pick to join. Our own devices, found by their token, are
    /// dialled instead of listed.
    pub fn discovered(&self) -> Vec<Discovered> {
        self.inner.discovered.lock().unwrap().values().filter(|d| !d.name.is_empty()).cloned().collect()
    }

    /// What to advertise on the local network (L1). No fixed identifier: the id is random and changes every 15
    /// minutes, and the network appears as a token only this identity's devices can recognise. Names, which a person
    /// needs to pick a network to join, are shown only while a device that could join is nearby, or while this one
    /// has no identity yet.
    pub fn advertisement(&self) -> Advert {
        let window = now_ms() / 1000 / ADVERT_WINDOW_SECS;
        let id = {
            let mut g = self.inner.advert_id.lock().unwrap();
            if g.0 != window {
                *g = (window, hex::encode(SecretKey::generate().as_bytes()));
            }
            g.1.clone()
        };
        let net = self.net_token(window).map(hex::encode).unwrap_or_default();
        let joiner_near = now_ms().saturating_sub(self.inner.joiner_seen_ms.load(std::sync::atomic::Ordering::Relaxed)) < JOINER_NEAR_MS;
        let show = !self.initialized() || joiner_near;
        Advert {
            id,
            net,
            name: if show { self.inner.cfg.device_name.clone() } else { String::new() },
            identity_name: if show { self.identity_name().map(|n| n.name).unwrap_or_default() } else { String::new() },
        }
    }

    /// The mDNS network token for a 15-minute window, from the newest vault key (or the one before it).
    fn net_token_with(key: &SecretKey, window: u64) -> [u8; 16] {
        let h = Sha256::new().chain_update(b"hush/mdns-net/v1").chain_update(key.as_bytes()).chain_update(window.to_be_bytes()).finalize();
        h[..16].try_into().expect("16 bytes")
    }

    fn net_token(&self, window: u64) -> Option<[u8; 16]> {
        self.inner.identity_pub.read().unwrap().as_ref()?;
        let (_, key) = self.current_key().ok()?;
        Some(Self::net_token_with(&key, window))
    }

    /// Whether an advertised token is this identity's (this window or the next or previous; the two newest keys).
    fn net_token_matches(&self, token: &str) -> bool {
        let Ok(t) = hex::decode(token) else { return false };
        if self.inner.identity_pub.read().unwrap().is_none() {
            return false;
        }
        let window = now_ms() / 1000 / ADVERT_WINDOW_SECS;
        let keys: Vec<SecretKey> = self.inner.vault_keys.read().unwrap().values().rev().take(2).cloned().collect();
        keys.iter().any(|k| [window.saturating_sub(1), window, window + 1].iter().any(|w| Self::net_token_with(k, *w)[..] == t[..]))
    }

    /// Record a device seen on the network, by our own mDNS browser or by the platform's (Bonjour on
    /// iOS). One of ours (by its token) is dialled; the TLS handshake then shows which device it is. Our own
    /// advertisement is ignored.
    pub fn note_discovered(&self, mut rec: Discovered) {
        if rec.key == self.inner.advert_id.lock().unwrap().1 {
            return;
        }
        rec.ours = !rec.net.is_empty() && self.net_token_matches(&rec.net);
        if rec.net.is_empty() {
            // A device with no identity: it may be about to join, so this one shows its names for a while.
            self.inner.joiner_seen_ms.store(now_ms(), std::sync::atomic::Ordering::Relaxed);
        }
        let (ours, addrs) = (rec.ours, rec.addrs.clone());
        {
            // Bounded: every device on the network can advertise, and as many times as it likes under new ids.
            let mut list = self.inner.discovered.lock().unwrap();
            if !list.contains_key(&rec.key) && list.len() >= MAX_DISCOVERED {
                if let Some(k) = list.keys().next().cloned() {
                    list.remove(&k);
                }
            }
            list.insert(rec.key.clone(), rec);
        }
        if ours {
            let connected: Vec<SocketAddr> = self.inner.conns.lock().unwrap().values().map(|c| c.remote_address()).collect();
            let now = now_ms();
            let due: Vec<SocketAddr> = {
                let mut tried = self.inner.tried_addrs.lock().unwrap();
                tried.retain(|_, t| now.saturating_sub(*t) < 60_000);
                addrs.into_iter().filter(|a| !connected.contains(a) && tried.insert(*a, now).is_none()).collect()
            };
            for a in due {
                let d = self.clone();
                tokio::spawn(async move {
                    let _ = tokio::time::timeout(Duration::from_secs(5), d.dial(a)).await;
                });
            }
        }
    }

    /// A device stopped advertising.
    pub fn forget_discovered(&self, key: &str) {
        self.inner.discovered.lock().unwrap().remove(key);
    }

    // ---- vault -----------------------------------------------------------

    /// The key new entries are sealed with (newest epoch).
    fn current_key(&self) -> Result<(u32, SecretKey)> {
        self.inner
            .vault_keys
            .read()
            .unwrap()
            .iter()
            .next_back()
            .map(|(e, k)| (*e, k.clone()))
            .ok_or_else(|| Error::msg("not initialized"))
    }

    /// Add vault keys to the ones this device holds. The whole set is written back: entries stay sealed under
    /// the epoch they were written in, so an older key is needed for as long as such an entry exists.
    fn add_vault_keys(&self, keys: Vec<(u32, [u8; 32])>) -> Result<()> {
        let mut m = self.inner.vault_keys.write().unwrap();
        let mut all: BTreeMap<u32, [u8; 32]> = m.iter().map(|(e, k)| (*e, *k.as_bytes())).collect();
        all.extend(keys.iter().copied());
        let list: Vec<(u32, [u8; 32])> = all.into_iter().collect();
        let mut buf = Vec::new();
        ciborium::into_writer(&list, &mut buf).map_err(|_| Error::msg("cannot encode keys"))?;
        let stored = self.ks_put("vault-keys", &buf);
        {
            use zeroize::Zeroize;
            buf.zeroize();
        }
        stored?;
        for (e, k) in keys {
            m.insert(e, SecretKey::from_bytes(k));
        }
        Ok(())
    }

    fn local_op(&self, entry: EntryId, kind: OpKind) -> SignedOp {
        let hlc = self.inner.clock.lock().unwrap().now(now_ms());
        SignedOp::sign(Op { entry, hlc, device: self.device_key(), kind }, &self.inner.device)
    }

    fn commit_local(&self, op: SignedOp) -> Result<()> {
        {
            let m = self.inner.membership.read().unwrap();
            self.inner.lww.lock().unwrap().apply_if(&op, |o, h| m.accepts_op(&o.device, h, o.hlc.wall_ms))?;
        }
        self.inner.store.lock().unwrap().append_op(&op)?;
        self.broadcast(Req::PushOps(vec![op]));
        Ok(())
    }

    /// Entry ciphertext on the wire and at rest: `epoch (4 bytes) || sealed entry`.
    fn seal(&self, id: &EntryId, entry: &Entry) -> Result<Vec<u8>> {
        let (epoch, key) = self.current_key()?;
        let mut blob = epoch.to_be_bytes().to_vec();
        blob.extend(hush_vault::seal_entry(&key, id, entry));
        Ok(blob)
    }

    fn open(&self, id: &EntryId, blob: &[u8]) -> Option<Entry> {
        let epoch = u32::from_be_bytes(blob.get(..4)?.try_into().ok()?);
        let key = self.inner.vault_keys.read().unwrap().get(&epoch)?.clone();
        hush_vault::open_entry(&key, id, &blob[4..]).ok()
    }

    pub fn vault_put(&self, id: Option<EntryId>, entry: &Entry) -> Result<EntryId> {
        let id = id.unwrap_or_else(hush_vault::new_id);
        let blob = self.seal(&id, entry)?;
        self.commit_local(self.local_op(id, OpKind::Put(blob)))?;
        Ok(id)
    }

    pub fn vault_delete(&self, id: &EntryId) -> Result<()> {
        let op = self.local_op(*id, OpKind::Delete);
        self.commit_local(op)
    }

    pub fn vault_get(&self, id: &EntryId) -> Result<Option<Entry>> {
        self.current_key()?;
        let lww = self.inner.lww.lock().unwrap();
        match lww.get(id) {
            Some(blob) => Ok(Some(self.open(id, blob).ok_or_else(|| Error::msg("this entry uses a newer key than this device has yet; connect to your other devices"))?)),
            None => Ok(None),
        }
    }

    pub fn vault_list(&self) -> Result<Vec<EntrySummary>> {
        self.current_key()?;
        let lww = self.inner.lww.lock().unwrap();
        let mut out: Vec<EntrySummary> = lww
            .live()
            .filter(|(id, _)| !is_internal(id))
            .filter_map(|(id, blob)| {
                let e = self.open(id, blob)?;
                Some(EntrySummary { id: hex::encode(id), title: e.title.clone(), url: e.url.clone(), username: e.username.clone(), has_otp: !e.otp.is_empty(), wifi: e.wifi.is_some(), fields: e.fields.iter().map(|f| f.label.clone()).collect(), has_password: !e.password.is_empty() })
            })
            .collect();
        out.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        Ok(out)
    }

    /// The current one-time code of a login, computed here from the clock. Never stored, synced or recorded.
    pub fn vault_code(&self, id: &EntryId) -> Result<hush_vault::totp::Code> {
        let e = self.vault_get(id)?.ok_or_else(|| Error::msg("no such entry"))?;
        if e.otp.is_empty() {
            return Err(Error::msg("this login has no one-time code"));
        }
        let t = hush_vault::totp::Totp::parse(&e.otp).map_err(|err| Error::msg(err.to_string()))?;
        Ok(t.code_now())
    }

    pub fn vault_all(&self) -> Result<Vec<Entry>> {
        Ok(self.vault_all_ids()?.into_iter().map(|(_, e)| e).collect())
    }

    /// Every entry with its id, failing if any cannot be read here.
    fn vault_all_ids(&self) -> Result<Vec<(String, Entry)>> {
        self.current_key()?;
        let lww = self.inner.lww.lock().unwrap();
        // Used for exports and backups: one that leaves entries out without saying so is worse than none.
        let mut out = Vec::new();
        let mut locked = 0usize;
        for (id, blob) in lww.live().filter(|(id, _)| !is_internal(id)) {
            match self.open(id, blob) {
                Some(e) => out.push((hex::encode(id), e)),
                None => locked += 1,
            }
        }
        if locked > 0 {
            return Err(Error::msg(format!(
                "{locked} of {} entries cannot be read on this device (it lacks their key), so the export would be incomplete; connect to your other devices and try again",
                locked + out.len()
            )));
        }
        Ok(out)
    }

    // ---- backups -----------------------------------------------------------

    fn last_backup_ms(&self) -> Option<u64> {
        let v = self.inner.store.lock().unwrap().meta_get("last-backup").ok()??;
        Some(u64::from_le_bytes(v.as_slice().try_into().ok()?))
    }

    /// Where automatic backups go: the folder chosen in the settings, else the configured default.
    pub fn backup_dir(&self) -> Option<PathBuf> {
        match self.inner.store.lock().unwrap().meta_get("backup-dir").ok().flatten() {
            Some(v) if v.is_empty() => None, // turned off
            Some(v) => Some(PathBuf::from(String::from_utf8_lossy(&v).into_owned())),
            None => self.inner.cfg.backup_dir.clone(),
        }
    }

    /// Choose the folder for automatic backups (for instance one a sync service copies off this computer), or
    /// `None` to stop them. The next backup is written there soon after.
    pub fn set_backup_dir(&self, dir: Option<&std::path::Path>) -> Result<()> {
        let v = match dir {
            Some(d) if !d.is_absolute() => return Err(Error::msg("give the backup folder as a full path")),
            Some(d) => d.to_string_lossy().into_owned().into_bytes(),
            None => Vec::new(),
        };
        let s = self.inner.store.lock().unwrap();
        s.meta_set("backup-dir", &v)?;
        s.meta_delete("last-backup").ok();
        s.meta_delete("backup-failed").ok();
        Ok(())
    }

    /// A backup of every password, sealed to the identity's backup key: only the recovery phrase opens it.
    pub fn backup_bytes(&self) -> Result<Vec<u8>> {
        let c = self.charter().ok_or_else(|| Error::msg("this device has no backup key yet; connect it to your other devices once"))?;
        let entries = self.vault_all_ids()?;
        let out = crate::backup::write(&c.identity, &c.backup, now_ms(), &entries)?;
        let _ = self.inner.store.lock().unwrap().meta_set("last-backup", &now_ms().to_le_bytes());
        Ok(out)
    }

    /// Write a backup to `path`.
    pub fn backup_to(&self, path: &std::path::Path) -> Result<()> {
        let b = self.backup_bytes()?;
        crate::backup::save(path, &b)
    }

    /// Write a backup into the backup folder now, keeping the newest few. Returns where it went.
    pub fn backup_now(&self) -> Result<PathBuf> {
        let dir = self.backup_dir().ok_or_else(|| Error::msg("automatic backups are off; choose a folder first"))?;
        let path = dir.join(crate::backup::file_name(now_ms()));
        self.backup_to(&path)?;
        crate::backup::prune(&dir, self.inner.cfg.backup_keep.max(1));
        Ok(path)
    }

    fn backup_if_due(&self) {
        if self.backup_dir().is_none() || self.inner.vault_keys.read().unwrap().is_empty() || self.status().revoked {
            return;
        }
        let every = self.inner.cfg.backup_every.as_millis() as u64;
        let now = now_ms();
        if self.last_backup_ms().is_some_and(|t| now.saturating_sub(t) < every) {
            return;
        }
        // After a failure, wait an hour (or the interval, if shorter) before trying again.
        let failed = self.inner.store.lock().unwrap().meta_get("backup-failed").ok().flatten().and_then(|v| Some(u64::from_le_bytes(v.as_slice().try_into().ok()?)));
        if failed.is_some_and(|t| now.saturating_sub(t) < every.min(3_600_000)) {
            return;
        }
        if let Err(e) = self.backup_now() {
            // Usually: some entries use a key this device has not received yet.
            eprintln!("hushd: automatic backup skipped: {e}");
            let _ = self.inner.store.lock().unwrap().meta_set("backup-failed", &now.to_le_bytes());
        }
    }

    /// Bring back the passwords in a backup file, with the recovery phrase that opens it. On a device not yet
    /// set up this first restores the identity from the phrase. Entries this device already has, or that were
    /// deleted since, are left as they are. Returns how many entries came back.
    pub fn restore_backup(&self, phrase: &str, bytes: &[u8]) -> Result<usize> {
        let id = Identity::from_recovery_phrase(phrase)?;
        let entries = crate::backup::read(bytes, &id)?;
        if !self.initialized() {
            self.restore(phrase)?;
        } else if *self.inner.identity_pub.read().unwrap() != Some(id.public()) {
            return Err(Error::msg("this backup belongs to a different identity than this device"));
        }
        drop(id);
        let mut n = 0;
        for (hid, e) in entries {
            let Ok(eid) = hex::decode(&hid).map_err(|_| ()).and_then(|v| EntryId::try_from(v.as_slice()).map_err(|_| ())) else { continue };
            let present = {
                let lww = self.inner.lww.lock().unwrap();
                lww.get(&eid).is_some() || lww.has_tombstone(&eid)
            };
            if !present {
                self.vault_put(Some(eid), &e)?;
                n += 1;
            }
        }
        Ok(n)
    }

    /// Start a new vault key epoch, sealed to each member device's own key: a device removed before this never
    /// receives it. The epoch is at least the time in seconds, so two devices rotating at once rarely pick the
    /// same number.
    pub fn rotate_vault_key(&self) -> Result<u32> {
        let (prev_epoch, _) = self.current_key()?;
        let epoch = (prev_epoch + 1).max((now_ms() / 1000) as u32);
        let new = SecretKey::generate();
        self.add_vault_keys(vec![(epoch, *new.as_bytes())])?;
        let members: Vec<PublicKey> = self.inner.membership.read().unwrap().members().iter().copied().collect();
        for m in members {
            self.seal_key_to(epoch, &new, &m)?;
        }
        Ok(epoch)
    }

    /// Put a vault key in the log for one member, sealed to its encryption key.
    fn seal_key_to(&self, epoch: u32, key: &SecretKey, to: &PublicKey) -> Result<bool> {
        let Some(enc) = self.inner.membership.read().unwrap().enc_key(to) else { return Ok(false) };
        let blob = hush_core::crypto::seal_to(&enc, &keyseal_aad(epoch, to), key.as_bytes())?;
        let mut v = Vec::new();
        ciborium::into_writer(&KeySeal { epoch, to: *to, blob }, &mut v).map_err(|_| Error::msg("cannot encode a key"))?;
        self.commit_local(self.local_op(keyseal_id(epoch, to), OpKind::Put(v)))?;
        Ok(true)
    }

    /// Give every member the vault keys it lacks: a device that joined from the recovery phrase gets the
    /// identity's older keys this way, and devices that published their encryption key late catch up.
    fn seal_missing_keys(&self) {
        let members: Vec<PublicKey> = self.inner.membership.read().unwrap().members().iter().copied().collect();
        let held: Vec<(u32, SecretKey)> = self.inner.vault_keys.read().unwrap().iter().map(|(e, k)| (*e, k.clone())).collect();
        for m in members {
            for (e, k) in &held {
                if self.inner.lww.lock().unwrap().get(&keyseal_id(*e, &m)).is_none() {
                    let _ = self.seal_key_to(*e, k, &m);
                }
            }
        }
    }

    /// Take the vault keys other devices sealed to this one.
    fn adopt_sealed_keys(&self) {
        let me = self.device_key();
        let seals: Vec<KeySeal> = self
            .inner
            .lww
            .lock()
            .unwrap()
            .live()
            .filter(|(id, _)| is_keyseal(id))
            .filter_map(|(_, v)| ciborium::from_reader::<KeySeal, _>(v).ok())
            .filter(|k| k.to == me)
            .collect();
        let held: BTreeMap<u32, [u8; 32]> = self.inner.vault_keys.read().unwrap().iter().map(|(e, k)| (*e, *k.as_bytes())).collect();
        let mut found = Vec::new();
        let mut replaced = Vec::new();
        for k in seals {
            let Ok(pt) = self.inner.enc.open(&keyseal_aad(k.epoch, &me), &k.blob) else { continue };
            let Ok(arr) = <[u8; 32]>::try_from(&pt[..]) else { continue };
            match held.get(&k.epoch) {
                None => found.push((k.epoch, arr)),
                // Two devices rotated in the same second and chose the same epoch with different keys (M2). The
                // seal that wins in the log is the same on every device, so everyone takes that key.
                Some(mine) if *mine != arr => {
                    found.push((k.epoch, arr));
                    replaced.push((k.epoch, SecretKey::from_bytes(*mine)));
                }
                Some(_) => {}
            }
        }
        // Entries sealed with a key being replaced are read with it first and written again afterwards, under the
        // current key, so they stay readable everywhere.
        let mut rewrite = Vec::new();
        if !replaced.is_empty() {
            let lww = self.inner.lww.lock().unwrap();
            for (id, blob) in lww.live().filter(|(id, _)| !is_internal(id)) {
                let Some(epoch) = blob.get(..4).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes) else { continue };
                if let Some((_, old)) = replaced.iter().find(|(e, _)| *e == epoch) {
                    if let Ok(e) = hush_vault::open_entry(old, id, &blob[4..]) {
                        rewrite.push((*id, e));
                    }
                }
            }
        }
        if !found.is_empty() {
            let _ = self.add_vault_keys(found);
        }
        for (id, e) in rewrite {
            let _ = self.vault_put(Some(id), &e);
        }
    }

    /// Recompute membership from every record held, then act on it: replay the log under the new rules, drop
    /// connections to devices that are no longer members, and erase this device if it was removed.
    fn refresh_membership(&self) {
        let Some(idp) = *self.inner.identity_pub.read().unwrap() else { return };
        let (certs, revs, ops) = {
            let s = self.inner.store.lock().unwrap();
            (s.certs().unwrap_or_default(), s.revocations().unwrap_or_default(), s.load_ops().unwrap_or_default())
        };
        let m = Membership::evaluate(&idp, &certs, &revs);
        let mut lww = LwwMap::new();
        for op in &ops {
            let _ = lww.apply_if(op, |o, h| m.accepts_op(&o.device, h, o.hlc.wall_ms));
        }
        {
            let mut conns = self.inner.conns.lock().unwrap();
            let mut known = self.inner.known.lock().unwrap();
            conns.retain(|k, c| {
                let keep = m.is_member(k);
                if !keep {
                    c.close(2u32.into(), b"removed");
                    known.remove(k);
                }
                keep
            });
        }
        *self.inner.lww.lock().unwrap() = lww;
        *self.inner.membership.write().unwrap() = m;
        self.on_membership();
    }

    fn on_membership(&self) {
        let me = self.device_key();
        let removed = {
            let m = self.inner.membership.read().unwrap();
            m.is_removed(&me) && !m.removed_only_by_counter(&me)
        };
        if removed {
            if !self.inner.vault_keys.read().unwrap().is_empty() {
                self.wipe();
            }
            return;
        }
        if self.inner.identity_pub.read().unwrap().is_none() {
            return;
        }
        self.adopt_sealed_keys();
        self.adopt_rotations();
        self.seal_missing_keys();
    }

    /// This device was removed: erase the vault keys, the entries and the clips. A device under someone
    /// else's control will not do this, which is why removal also starts a new vault key; this is for the
    /// lost device that comes back online.
    fn wipe(&self) {
        eprintln!("this device was removed from its identity; erasing its passwords and clips");
        let _ = self.inner.cfg.keystore.delete(&ks_name(&self.inner.cfg.profile, "vault-keys"));
        self.inner.vault_keys.write().unwrap().clear();
        let _ = self.inner.store.lock().unwrap().wipe_data();
        *self.inner.lww.lock().unwrap() = LwwMap::new();
        for (_, c) in self.inner.conns.lock().unwrap().drain() {
            c.close(2u32.into(), b"removed");
        }
    }

    /// Learn newer vault keys from rotation records written before keys were sealed per device (each wrapped
    /// under the previous key), following the chain epoch by epoch.
    fn adopt_rotations(&self) {
        loop {
            let (epoch, key) = match self.current_key() {
                Ok(c) => c,
                Err(_) => return,
            };
            let id = keyrot_id(epoch + 1);
            let wrapped = self.inner.lww.lock().unwrap().get(&id).map(|b| b.to_vec());
            let Some(wrapped) = wrapped else { return };
            match hush_core::crypto::unwrap_key(&key, &keyrot_aad(&id), &wrapped) {
                Ok(next) => {
                    if self.add_vault_keys(vec![(epoch + 1, *next.as_bytes())]).is_err() {
                        return;
                    }
                }
                Err(_) => return,
            }
        }
    }

    // ---- removing devices ----------------------------------------------------------

    /// Remove a device from the network: it is no longer trusted here or (once they sync) anywhere,
    /// and new vault entries use a fresh key it never receives. It keeps what it already had.
    pub async fn remove_device(&self, target: &PublicKey) -> Result<()> {
        if *target == self.device_key() {
            return Err(Error::msg("cannot remove this device from itself; use another device"));
        }
        if !self.is_trusted(target) {
            return Err(Error::msg("that device is not part of this network"));
        }
        let idp = self.inner.identity_pub.read().unwrap().ok_or_else(|| Error::msg("not initialized"))?;
        // Dated no earlier than anything this device has seen. The date is for people; what decides which of the
        // removed device's records stay is the list of them this device had accepted.
        let at = self.inner.clock.lock().unwrap().now(now_ms()).wall_ms;
        let rev = revoke(&self.inner.device, idp, *target, at, self.records_of(target)?);
        self.tell_removed(target, &rev).await;
        self.apply_revocation(rev.clone())?;
        self.rotate_vault_key()?;
        self.broadcast(Req::PushRevocations(vec![rev]));
        Ok(())
    }

    /// Remove a device with the recovery phrase: the identity key signs the removal, which no device's
    /// counter-removal can undo. This settles two devices that removed each other (a stolen one removed its
    /// remover back): the removed device's own removals of the devices it was in conflict with are left out, so
    /// those come back, and with them the devices they approved.
    pub async fn remove_device_with_phrase(&self, phrase: &str, target: &PublicKey) -> Result<()> {
        let idp = self.inner.identity_pub.read().unwrap().ok_or_else(|| Error::msg("not initialized"))?;
        let id = Identity::from_recovery_phrase(phrase)?;
        if id.public() != idp {
            return Err(Error::msg("that recovery phrase belongs to a different identity"));
        }
        if *target == self.device_key() {
            return Err(Error::msg("cannot remove this device from itself; use another device"));
        }
        let (known, partners) = {
            let m = self.inner.membership.read().unwrap();
            let known = m.is_member(target) || m.is_removed(target);
            let partners: Vec<PublicKey> = m.conflicts().filter_map(|(x, y)| if x == target { Some(*y) } else if y == target { Some(*x) } else { None }).collect();
            (known, partners)
        };
        if !known {
            return Err(Error::msg("that device is not part of this network"));
        }
        let undo: Vec<StmtHash> = {
            let m = self.inner.membership.read().unwrap();
            let store = self.inner.store.lock().unwrap();
            store.revocations()?.iter().chain(m.revocations()).filter(|r| r.signer() == *target && partners.contains(&r.device)).map(|r| r.hash()).collect()
        };
        let keep: Vec<StmtHash> = self.records_of(target)?.into_iter().filter(|h| !undo.contains(h)).collect();
        let at = self.inner.clock.lock().unwrap().now(now_ms()).wall_ms;
        let rev = revoke(&id, idp, *target, at, keep);
        drop(id);
        self.tell_removed(target, &rev).await;
        self.apply_revocation(rev.clone())?;
        if self.inner.membership.read().unwrap().is_member(&self.device_key()) {
            self.rotate_vault_key()?;
        }
        self.broadcast(Req::PushRevocations(vec![rev]));
        Ok(())
    }

    /// Tell the removed device first, best effort, while it is still connected: it erases itself, and knows why
    /// it stopped syncing.
    async fn tell_removed(&self, target: &PublicKey, rev: &Revocation) {
        let conn = self.inner.conns.lock().unwrap().get(target).cloned();
        if let Some(c) = conn {
            let _ = tokio::time::timeout(Duration::from_secs(2), request(&c, &Req::PushRevocations(vec![rev.clone()]))).await;
        }
    }

    /// Every device this identity has had, members or not, each with its newest certificate: what the user
    /// picks from to settle a mutual removal.
    pub fn all_devices(&self) -> Vec<DeviceCert> {
        let m = self.inner.membership.read().unwrap();
        let mut by: BTreeMap<PublicKey, DeviceCert> = BTreeMap::new();
        for c in m.certs() {
            if by.get(&c.device).is_none_or(|o| o.issued_at_ms < c.issued_at_ms) {
                by.insert(c.device, c.clone());
            }
        }
        by.into_values().collect()
    }

    /// The hashes of everything `device` signed that this device accepts: its entries, the devices it vouched for,
    /// the removals and the name it signed. A removal lists them so they stay valid, and nothing else from it.
    fn records_of(&self, device: &PublicKey) -> Result<Vec<StmtHash>> {
        let mut keep: Vec<StmtHash> = self.inner.store.lock().unwrap().load_ops()?.iter().filter(|o| o.op.device == *device).map(|o| o.hash()).collect();
        {
            let m = self.inner.membership.read().unwrap();
            keep.extend(m.certs().iter().filter(|c| c.signer() == *device).map(|c| c.hash()));
            keep.extend(m.revocations().iter().filter(|r| r.signer() == *device).map(|r| r.hash()));
        }
        if let Some(n) = self.identity_name().filter(|n| n.signer() == *device) {
            keep.push(n.hash());
        }
        keep.sort();
        keep.dedup();
        Ok(keep)
    }

    fn apply_revocation(&self, rev: Revocation) -> Result<()> {
        let idp = self.inner.identity_pub.read().unwrap().ok_or_else(|| Error::msg("not initialized"))?;
        rev.verify(&idp)?;
        if self.inner.store.lock().unwrap().put_revocation(&rev)? {
            self.refresh_membership();
        }
        Ok(())
    }

    fn absorb_revocations(&self, revs: Vec<Revocation>) {
        let Some(idp) = *self.inner.identity_pub.read().unwrap() else { return };
        let mut new = Vec::new();
        {
            let s = self.inner.store.lock().unwrap();
            for r in revs.into_iter().filter(|r| r.verify(&idp).is_ok()) {
                if s.put_revocation(&r).unwrap_or(false) {
                    new.push(r);
                }
            }
        }
        if !new.is_empty() {
            self.refresh_membership();
            // Pass on what was new to us, so it reaches devices we are already connected to (sync runs only
            // when a connection opens). Records already held are not stored again, so this cannot loop.
            self.broadcast(Req::PushRevocations(new));
        }
    }

    // ---- clips -----------------------------------------------------------

    /// Record a local copy and tell peers it exists. Content stays here until someone fetches it.
    pub fn clip_capture(&self, content: &[u8], mime: &str, concealed: bool) -> Result<ClipId> {
        self.clip_capture_named(content, mime, None, concealed)
    }

    /// Like `clip_capture`, with a file name for file clips.
    pub fn clip_capture_named(&self, content: &[u8], mime: &str, name: Option<String>, concealed: bool) -> Result<ClipId> {
        if content.len() as u64 > self.inner.cfg.max_clip_bytes {
            return Err(Error::msg(format!(
                "too large: {} bytes (limit {}); raise the limit in the settings",
                content.len(),
                self.inner.cfg.max_clip_bytes
            )));
        }
        let id = hush_vault::new_id();
        let now = now_ms();
        let keep_ms = self.clip_keep().0;
        // The preview is part of what is announced, so it is left out entirely while previews are off; this
        // device still shows one in its own list (`clip_list` reads the content it holds).
        let snippet = if concealed || !mime.starts_with("text/") || !self.previews() { None } else { Some(snippet_of(content)) };
        let meta = ClipMeta {
            id,
            origin: self.device_key(),
            created_ms: now,
            // Secrets are short-lived; ordinary clips follow the retention setting.
            expires_ms: now + if concealed { SECRET_TTL_MS.min(keep_ms) } else { keep_ms },
            mime: mime.to_owned(),
            size: content.len() as u64,
            hash: Sha256::digest(content).into(),
            snippet,
            name,
            secret: concealed,
            sig: Vec::new(),
        };
        let meta = ClipMeta { sig: self.inner.device.sign(&meta.signing_bytes()), ..meta };
        {
            let s = self.inner.store.lock().unwrap();
            s.put_clip(&meta)?;
            s.set_content(&id, content)?;
        }
        let _ = self.prune();
        self.broadcast(Req::PushClips(vec![meta]));
        Ok(id)
    }

    pub fn clip_list(&self, limit: usize) -> Result<Vec<ClipSummary>> {
        let mut rows = self.inner.store.lock().unwrap().list_clips(now_ms(), limit)?;
        // Clips announced without a preview: show one from the content once it is here (copied on this device,
        // or fetched). Never for secrets, and only for text small enough to be worth reading.
        {
            let s = self.inner.store.lock().unwrap();
            for r in rows.iter_mut().filter(|r| r.meta.snippet.is_none() && !r.meta.secret && r.cached && r.meta.mime.starts_with("text/") && r.meta.size <= LOCAL_SNIPPET_MAX) {
                if let Ok(Some(c)) = s.content(&r.meta.id) {
                    r.meta.snippet = Some(snippet_of(&c));
                }
            }
        }
        let conns = self.inner.conns.lock().unwrap();
        let certs = self.devices().unwrap_or_default();
        Ok(rows
            .into_iter()
            .map(|ClipRow { meta, pinned, cached }| {
                let name = certs.iter().find(|c| c.device == meta.origin).map(|c| c.name.clone()).unwrap_or_default();
                let local = meta.origin == self.device_key();
                ClipSummary {
                    id: hex::encode(meta.id),
                    origin: hex::encode(meta.origin),
                    origin_name: name,
                    created_ms: meta.created_ms,
                    mime: meta.mime,
                    size: meta.size,
                    name: meta.name,
                    secret: meta.secret,
                    snippet: meta.snippet,
                    cached,
                    pinned,
                    online: local || conns.contains_key(&meta.origin),
                }
            })
            .collect())
    }

    /// Whether a clip is still within its lifetime (or pinned). Expired content is refused even before the next prune.
    fn clip_live(&self, id: &ClipId) -> bool {
        self.inner.store.lock().unwrap().clip(id).ok().flatten().is_some_and(|r| r.pinned || r.meta.expires_ms > now_ms())
    }

    pub fn clip_pin(&self, id: &ClipId, pinned: bool) -> Result<()> {
        Ok(self.inner.store.lock().unwrap().set_pinned(id, pinned)?)
    }

    /// Return a clip's content, fetching it from the origin (or any peer holding it) if needed.
    pub async fn clip_content(&self, id: &ClipId) -> Result<Vec<u8>> {
        if !self.clip_live(id) {
            return Err(Error::msg("unknown clip"));
        }
        if let Some(c) = self.inner.store.lock().unwrap().content(id)? {
            return Ok(c);
        }
        let meta = self.inner.store.lock().unwrap().clip(id)?.ok_or_else(|| Error::msg("unknown clip"))?.meta;
        let mut candidates: Vec<quinn::Connection> = Vec::new();
        {
            let conns = self.inner.conns.lock().unwrap();
            if let Some(c) = conns.get(&meta.origin) {
                candidates.push(c.clone());
            }
            candidates.extend(conns.iter().filter(|(k, _)| **k != meta.origin).map(|(_, c)| c.clone()));
        }
        if candidates.is_empty() {
            return Err(Error::msg("the device holding this clip is offline"));
        }
        for conn in candidates {
            if let Some(bytes) = fetch_all(&conn, id, meta.size).await {
                // set_content verifies size and hash; a peer cannot substitute different data.
                if self.inner.store.lock().unwrap().set_content(id, &bytes).is_ok() {
                    return Ok(bytes);
                }
            }
        }
        Err(Error::msg("could not fetch the clip from any connected device"))
    }

    pub fn prune(&self) -> Result<usize> {
        let (ms, count) = self.clip_keep();
        Ok(self.inner.store.lock().unwrap().prune_kept(now_ms(), ms, count)?)
    }

    // ---- networking ----------------------------------------------------------

    fn is_trusted(&self, k: &PublicKey) -> bool {
        self.inner.membership.read().unwrap().is_member(k)
    }

    fn broadcast(&self, req: Req) {
        let conns: Vec<quinn::Connection> = self.inner.conns.lock().unwrap().values().cloned().collect();
        if conns.is_empty() {
            return;
        }
        let req = Arc::new(req);
        for c in conns {
            let req = req.clone();
            tokio::spawn(async move {
                let _ = request(&c, &req).await;
            });
        }
    }

    fn spawn_accept(&self) {
        for link in [false, true] {
            let d = self.clone();
            tokio::spawn(async move {
                let node = if link { &d.inner.link_node } else { &d.inner.node };
                while let Some(incoming) = node.accept().await {
                    let Ok(peer) = incoming else { continue };
                    let d = d.clone();
                    tokio::spawn(async move { d.serve(peer).await });
                }
            });
        }
    }

    // ---- links (Bluetooth LE and the like) ----------------------------------------------------------

    /// The frames to send on links, for the platform's link driver. Taken once; None after that.
    pub fn take_link_frames(&self) -> Option<tokio::sync::mpsc::UnboundedReceiver<hush_net::link::Outbound>> {
        self.inner.link_out.lock().unwrap().take()
    }

    /// A link opened. `dial`: this side starts QUIC (the BLE central does; the peripheral waits).
    pub fn link_up(&self, id: hush_net::link::LinkId, max_frame: usize, dial: bool) {
        self.inner.link_hub.link_up(id, max_frame);
        if dial && self.initialized() {
            let d = self.clone();
            tokio::spawn(async move {
                let _ = tokio::time::timeout(Duration::from_secs(45), d.dial(hush_net::link::link_addr(id))).await;
            });
        }
    }

    pub fn link_down(&self, id: hush_net::link::LinkId) {
        self.inner.link_hub.link_down(id);
        let addr = hush_net::link::link_addr(id);
        self.inner.conns.lock().unwrap().retain(|_, c| {
            let gone = c.remote_address() == addr;
            if gone {
                c.close(0u32.into(), b"link down");
            }
            !gone
        });
    }

    pub fn link_frame(&self, id: hush_net::link::LinkId, frame: &[u8]) {
        self.inner.link_hub.frame_in(id, frame);
    }

    /// The secret behind the link token: derived from a vault key, so only current members know it. A removal
    /// rotates the vault key, and with it the token a removed device could recognise (M13).
    fn presence_secret(key: &SecretKey) -> [u8; 32] {
        Sha256::new().chain_update(b"hush/link-presence-key/v2").chain_update(key.as_bytes()).finalize().into()
    }

    /// What this device shows on links so its other devices recognise it (rotates; None before an identity).
    pub fn presence_token(&self) -> Option<[u8; 8]> {
        self.inner.identity_pub.read().unwrap().as_ref()?;
        let (_, key) = self.current_key().ok()?;
        Some(hush_net::link::presence_token(&Self::presence_secret(&key), now_ms() / 1000))
    }

    /// Whether a device on a link showed this identity's token: worth connecting to. The two newest keys are tried,
    /// so a device that has not yet heard of a rotation is still recognised.
    pub fn presence_matches(&self, token: &[u8]) -> bool {
        if self.inner.identity_pub.read().unwrap().is_none() {
            return false;
        }
        let keys: Vec<SecretKey> = self.inner.vault_keys.read().unwrap().values().rev().take(2).cloned().collect();
        keys.iter().any(|k| hush_net::link::presence_matches(&Self::presence_secret(k), now_ms() / 1000, token))
    }

    fn spawn_maintain(&self) {
        let d = self.clone();
        tokio::spawn(async move {
            let mut tick = 0u64;
            loop {
                if d.is_closed() {
                    break;
                }
                if d.initialized() {
                    d.dial_known().await;
                    // Every tick, so a 60-second secret is gone within a few seconds of expiring (L7).
                    let _ = d.prune();
                    if tick % 20 == 0 {
                        d.backup_if_due();
                    }
                }
                tick += 1;
                tokio::time::sleep(d.inner.cfg.maintain_every).await;
            }
        });
    }

    async fn dial_known(&self) {
        let mut targets: Vec<(Option<PublicKey>, SocketAddr)> = Vec::new();
        {
            let conns = self.inner.conns.lock().unwrap();
            let known = self.inner.known.lock().unwrap();
            for (k, info) in known.iter() {
                // Connected only over a link counts as not connected for IP: dial it, and move over.
                let on_ip = conns.get(k).is_some_and(|c| hush_net::link::link_of(&c.remote_address()).is_none());
                if *k == self.device_key() || on_ip {
                    continue;
                }
                // A device on our network whose certificate we lack may have been restored from the recovery
                // phrase: try it now and then, and it shows its certificate.
                let fresh = self.is_trusted(k) || {
                    let mut tried = self.inner.tried.lock().unwrap();
                    let now = now_ms();
                    let due = tried.get(k).map_or(true, |&t| now.saturating_sub(t) > 60_000);
                    if due {
                        tried.insert(*k, now);
                    }
                    due && !self.inner.membership.read().unwrap().is_removed(k)
                };
                if fresh {
                    targets.extend(info.addrs.iter().map(|a| (Some(*k), *a)));
                }
            }
            // Manual addresses are dialled only while nothing is connected from there.
            let connected: Vec<SocketAddr> = conns.values().map(|c| c.remote_address()).collect();
            for a in self.inner.manual.lock().unwrap().iter() {
                if !connected.iter().any(|c| c == a || (c.ip().to_canonical() == a.ip().to_canonical() && c.port() == a.port())) {
                    targets.push((None, *a));
                }
            }
        }
        for (key, addr) in targets {
            if let Some(k) = key {
                if self.inner.conns.lock().unwrap().get(&k).is_some_and(|c| hush_net::link::link_of(&c.remote_address()).is_none()) {
                    continue;
                }
            }
            let d = self.clone();
            tokio::spawn(async move {
                let _ = tokio::time::timeout(Duration::from_secs(5), d.dial(addr)).await;
            });
        }
    }

    /// Dial a peer, require it to be one of ours, then sync. A link address goes over the link endpoint; an IP
    /// connection replaces a link one to the same device (it is much faster).
    async fn dial(&self, addr: SocketAddr) -> Result<()> {
        let over_link = hush_net::link::link_of(&addr);
        if over_link.is_some_and(|id| !self.inner.link_hub.is_up(id)) {
            return Err(Error::msg("link is down"));
        }
        let node = if over_link.is_some() { &self.inner.link_node } else { &self.inner.node };
        let peer = node.connect(addr).await?;
        if !self.is_trusted(&peer.key) && !self.introduce(&peer.conn, &peer.key).await {
            peer.conn.close(1u32.into(), b"untrusted");
            return Err(Error::msg("peer is not one of our devices"));
        }
        {
            let mut conns = self.inner.conns.lock().unwrap();
            match conns.get(&peer.key) {
                Some(old) if over_link.is_none() && hush_net::link::link_of(&old.remote_address()).is_some() => {
                    old.close(0u32.into(), b"moved to IP");
                    conns.remove(&peer.key);
                }
                Some(_) => {
                    peer.conn.close(0u32.into(), b"duplicate");
                    return Ok(());
                }
                None => {}
            }
        }
        let conn = peer.conn.clone();
        let key = peer.key;
        self.register(key, conn.clone());
        if over_link.is_none() {
            // Remember where it answered, so it is dialled again later (devices found by token have no key in their
            // advertisement to remember them by).
            let mut known = self.inner.known.lock().unwrap();
            let p = known.entry(key).or_insert_with(|| PeerInfo { name: String::new(), addrs: Vec::new() });
            if !p.addrs.contains(&addr) {
                p.addrs.push(addr);
            }
        }
        let d = self.clone();
        tokio::spawn(async move { d.serve(peer).await });
        self.sync(&conn).await
    }

    fn register(&self, key: PublicKey, conn: quinn::Connection) {
        self.inner.conns.lock().unwrap().insert(key, conn);
    }

    fn unregister(&self, key: &PublicKey, id: usize) {
        let mut c = self.inner.conns.lock().unwrap();
        if c.get(key).map(|x| x.stable_id()) == Some(id) {
            c.remove(key);
        }
    }

    /// Meet a device we do not trust yet: show our certificates (it may not know us, if we were restored from the
    /// recovery phrase), then learn its records. It is trusted if, with them, it is a member. Records that do not
    /// make it one are not kept.
    async fn introduce(&self, conn: &quinn::Connection, key: &PublicKey) -> bool {
        let Some(idp) = *self.inner.identity_pub.read().unwrap() else { return false };
        let mine: Vec<DeviceCert> = {
            let m = self.inner.membership.read().unwrap();
            m.certs().iter().filter(|c| c.device == self.device_key()).cloned().collect()
        };
        let _ = tokio::time::timeout(Duration::from_secs(5), request(conn, &Req::Present(mine))).await;
        let Ok(Ok(Resp::Certs(theirs))) = tokio::time::timeout(Duration::from_secs(5), request(conn, &Req::PullCerts)).await else { return false };
        let theirs_revs = match tokio::time::timeout(Duration::from_secs(5), request(conn, &Req::PullRevocations)).await {
            Ok(Ok(Resp::Revocations(r))) => r,
            _ => Vec::new(),
        };
        let (mut certs, mut revs) = {
            let s = self.inner.store.lock().unwrap();
            (s.certs().unwrap_or_default(), s.revocations().unwrap_or_default())
        };
        certs.extend(theirs.iter().cloned());
        revs.extend(theirs_revs.iter().cloned());
        if !Membership::evaluate(&idp, &certs, &revs).is_member(key) {
            return false;
        }
        self.absorb_certs(theirs);
        self.absorb_revocations(theirs_revs);
        self.is_trusted(key)
    }

    /// Exchange everything: certificates, vault ops and clip announcements, in both directions.
    async fn sync(&self, conn: &quinn::Connection) -> Result<()> {
        if let Resp::Certs(cs) = request(conn, &Req::PullCerts).await? {
            self.absorb_certs(cs);
        }
        if let Resp::Revocations(rs) = request(conn, &Req::PullRevocations).await? {
            self.absorb_revocations(rs);
        }
        if let Ok(Resp::Charter(Some(c))) = request(conn, &Req::PullCharter).await {
            self.absorb_charter(c);
        }
        // A peer from before identity names does not know this request; carry on with the rest of the sync.
        if let Ok(Resp::Name(Some(n))) = request(conn, &Req::PullName).await {
            self.absorb_name(n);
        }
        // The op log moves in pages (M3: one message for the whole log stopped working past 16 MB), and not at all
        // when both sides already hold the same ops.
        let (count, hash) = self.ops_digest();
        let same = matches!(request(conn, &Req::OpsDigest).await, Ok(Resp::Digest { count: c, hash: h }) if c == count && h == hash);
        if !same {
            let mut offset = 0u64;
            loop {
                let Resp::OpsPage { ops, more } = request(conn, &Req::PullOpsPage { offset }).await? else { break };
                offset += ops.len() as u64;
                let empty = ops.is_empty();
                self.absorb_ops(ops);
                if !more || empty {
                    break;
                }
            }
        }
        if let Resp::Clips(cs) = request(conn, &Req::ListClips).await? {
            self.absorb_clips(cs);
        }
        let (certs, revs) = {
            let s = self.inner.store.lock().unwrap();
            (s.certs()?, s.revocations()?)
        };
        request(conn, &Req::PushCerts(certs)).await?;
        request(conn, &Req::PushRevocations(revs)).await?;
        // Only the dialing side runs this sync, so the name goes both ways here, like the ops and clips: a peer
        // that only ever accepts our connections would otherwise never learn it. Older peers refuse it; fine.
        if let Some(n) = self.identity_name() {
            let _ = request(conn, &Req::PushName(n)).await;
        }
        if !same {
            let ops = self.inner.store.lock().unwrap().load_ops()?;
            for page in ops.chunks(crate::proto::OPS_PAGE) {
                request(conn, &Req::PushOps(page.to_vec())).await?;
            }
        }
        let mine: Vec<ClipMeta> = self
            .inner
            .store
            .lock()
            .unwrap()
            .list_clips(now_ms(), 1000)?
            .into_iter()
            .map(|r| r.meta)
            .collect();
        request(conn, &Req::PushClips(mine)).await?;
        Ok(())
    }

    /// Publish this device's name (if the OS computer name changed) and its encryption key (installs from before
    /// keys were sealed per device have none on record), in a certificate it signs for itself. That never makes
    /// a device a member; it only updates one that is.
    fn refresh_own_cert(&self) {
        let me = self.device_key();
        let name = self.inner.cfg.device_name.clone();
        let enc = self.inner.enc.public();
        let (cur, has_key) = {
            let m = self.inner.membership.read().unwrap();
            (m.current(&me).cloned(), m.enc_key(&me) == Some(enc))
        };
        let Some(cur) = cur else { return };
        if cur.name == name && has_key {
            return;
        }
        let Some(idp) = *self.inner.identity_pub.read().unwrap() else { return };
        let cert = issue_cert(&self.inner.device, idp, me, &name, Some(enc), now_ms().max(cur.issued_at_ms + 1));
        if self.inner.store.lock().unwrap().put_cert(&cert).unwrap_or(false) {
            self.refresh_membership();
            self.broadcast(Req::PushCerts(vec![cert]));
        }
    }

    fn absorb_certs(&self, certs: Vec<DeviceCert>) {
        let Some(idp) = *self.inner.identity_pub.read().unwrap() else { return };
        let mut new = Vec::new();
        {
            let s = self.inner.store.lock().unwrap();
            for c in certs.into_iter().filter(|c| c.verify(&idp).is_ok()) {
                if s.put_cert(&c).unwrap_or(false) {
                    new.push(c);
                }
            }
        }
        if !new.is_empty() {
            self.refresh_membership();
            // As with removals: pass new certificates on to the devices we are connected to.
            self.broadcast(Req::PushCerts(new));
        }
    }

    fn absorb_ops(&self, ops: Vec<SignedOp>) {
        let mut new = Vec::new();
        for op in ops {
            // Far-future ops are refused for now: they would pin their entry and drag the clock (M4). The sender
            // offers them again on the next connect.
            if !hush_core::hlc::plausible(op.op.hlc, now_ms()) {
                continue;
            }
            let changed = {
                let m = self.inner.membership.read().unwrap();
                self.inner.lww.lock().unwrap().apply_if(&op, |o, h| m.accepts_op(&o.device, h, o.hlc.wall_ms))
            };
            if changed.is_err() {
                continue;
            }
            self.inner.clock.lock().unwrap().observe(op.op.hlc, now_ms());
            if self.inner.store.lock().unwrap().append_op(&op).unwrap_or(false) {
                new.push(op);
            }
        }
        if new.is_empty() {
            return;
        }
        // Pass on what was new to us, so devices that reach the writer only through this one get it too.
        // An op already held is not appended again, so this cannot loop.
        self.broadcast(Req::PushOps(new));
        let before = self.inner.vault_keys.read().unwrap().len();
        self.adopt_sealed_keys();
        self.adopt_rotations();
        // A key just adopted (say, the own key of a device restored from the phrase) goes on to the members
        // that do not have it yet.
        if self.inner.vault_keys.read().unwrap().len() > before {
            self.seal_missing_keys();
        }
    }

    fn absorb_clips(&self, clips: Vec<ClipMeta>) {
        let now = now_ms();
        for m in clips {
            // Only the device that copied it can announce a clip: the announcement carries its signature (M11).
            let signed = hush_core::identity::verify_device_sig(&m.origin, &m.signing_bytes(), &m.sig).is_ok();
            if m.expires_ms > now && signed && self.is_trusted(&m.origin) {
                let _ = self.inner.store.lock().unwrap().put_clip(&m);
            }
        }
        let _ = self.prune();
    }

    /// The number of ops held and a hash over their sorted hashes: equal on two devices holding the same set.
    fn ops_digest(&self) -> (u64, [u8; 32]) {
        use sha2::Digest;
        let ops = self.inner.store.lock().unwrap().load_ops().unwrap_or_default();
        let mut hashes: Vec<_> = ops.iter().map(|o| o.hash()).collect();
        hashes.sort_unstable();
        let mut h = sha2::Sha256::new();
        h.update(b"hush/ops-digest/v1");
        for x in &hashes {
            h.update(x);
        }
        (hashes.len() as u64, h.finalize().into())
    }

    /// Serve one connection: answer requests until it closes.
    async fn serve(&self, peer: hush_net::Peer) {
        let trusted = self.is_trusted(&peer.key);
        if !trusted {
            return self.serve_untrusted(peer).await;
        }
        // An inbound connection from a known device counts as a live link too.
        self.inner.conns.lock().unwrap().entry(peer.key).or_insert_with(|| peer.conn.clone());
        let id = peer.conn.stable_id();
        loop {
            let Ok((mut send, mut recv)) = peer.conn.accept_bi().await else { break };
            let d = self.clone();
            let key = peer.key;
            tokio::spawn(async move {
                let Ok(req) = read_msg::<Req>(&mut recv).await else { return };
                let resp = d.handle(key, req).await;
                let _ = write_msg(&mut send, &resp).await;
                let _ = send.finish();
            });
        }
        self.unregister(&peer.key, id);
    }

    /// A device we do not trust may only ask to join (or show a certificate). Its requests are answered one at a
    /// time, small, and few, and only so many such connections are served at once, overall and per address (M5).
    async fn serve_untrusted(&self, peer: hush_net::Peer) {
        let ip = peer.conn.remote_address().ip().to_canonical();
        {
            let mut by_ip = self.inner.untrusted.lock().unwrap();
            let total: usize = by_ip.values().sum();
            let here = by_ip.get(&ip).copied().unwrap_or(0);
            if total >= MAX_UNTRUSTED_CONNS || here >= MAX_UNTRUSTED_PER_ADDR {
                peer.conn.close(3u32.into(), b"busy");
                return;
            }
            *by_ip.entry(ip).or_default() += 1;
        }
        for _ in 0..MAX_UNTRUSTED_REQUESTS {
            let Ok(Ok((mut send, mut recv))) = tokio::time::timeout(Duration::from_secs(60), peer.conn.accept_bi()).await else { break };
            let Ok(Ok(req)) = tokio::time::timeout(Duration::from_secs(10), hush_net::frame::read_msg_max::<Req>(&mut recv, MAX_UNTRUSTED_MSG)).await else { break };
            // Joining is done over the network, never over Bluetooth: a link only carries devices that showed this
            // identity's token, so anything else asking there is refused, and the join endpoint is not within radio
            // range of strangers (M15). A device restored from the phrase may still show its certificate.
            let over_link = hush_net::link::link_of(&peer.conn.remote_address()).is_some();
            let resp = if over_link && !matches!(req, Req::Present(_)) {
                Resp::Err("joining is not offered over Bluetooth".into())
            } else {
                self.handle_from(peer.key, ip, req).await
            };
            let _ = write_msg(&mut send, &resp).await;
            let _ = send.finish();
            // A device that has just been approved (or shown its certificate) is trusted from now on.
            if self.is_trusted(&peer.key) {
                break;
            }
        }
        {
            let mut by_ip = self.inner.untrusted.lock().unwrap();
            if let Some(n) = by_ip.get_mut(&ip) {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    by_ip.remove(&ip);
                }
            }
        }
        // Approved in the meantime: keep serving it as one of ours.
        if self.is_trusted(&peer.key) && peer.conn.close_reason().is_none() {
            Box::pin(self.serve(peer)).await;
        }
    }

    async fn handle_from(&self, from: PublicKey, ip: std::net::IpAddr, req: Req) -> Resp {
        match req {
            Req::JoinReveal { nonce } => self.handle_join_reveal(from, Some(ip), nonce).await,
            other => self.handle(from, other).await,
        }
    }

    async fn handle(&self, from: PublicKey, req: Req) -> Resp {
        match req {
            Req::Join { .. } => return Resp::Err("this device runs an older Hush; update it to join".into()),
            Req::JoinBegin { name, commit, enc } => return self.handle_join_begin(from, name, commit, enc),
            Req::Present(certs) => {
                self.handle_present(from, certs);
                return Resp::Ok;
            }
            Req::JoinReveal { nonce } => return self.handle_join_reveal(from, None, nonce).await,
            _ => {}
        }
        if !self.is_trusted(&from) {
            return Resp::Err("not a trusted device".into());
        }
        match req {
            Req::Join { .. } | Req::JoinBegin { .. } | Req::JoinReveal { .. } | Req::Present(_) => unreachable!(),
            Req::PullCerts => Resp::Certs(self.inner.store.lock().unwrap().certs().unwrap_or_default()),
            Req::PullCharter => Resp::Charter(self.charter()),
            Req::PushCerts(cs) => {
                self.absorb_certs(cs);
                Resp::Ok
            }
            Req::PullOps => Resp::Err("ask for pages (pull_ops_page)".into()),
            Req::OpsDigest => {
                let (count, hash) = self.ops_digest();
                Resp::Digest { count, hash }
            }
            Req::PullOpsPage { offset } => {
                let ops = self.inner.store.lock().unwrap().load_ops().unwrap_or_default();
                let start = (offset as usize).min(ops.len());
                let end = (start + crate::proto::OPS_PAGE).min(ops.len());
                Resp::OpsPage { ops: ops[start..end].to_vec(), more: end < ops.len() }
            }
            Req::PullName => Resp::Name(self.identity_name()),
            Req::PushName(n) => {
                self.absorb_name(n);
                Resp::Ok
            }
            Req::PullRevocations => Resp::Revocations(self.inner.store.lock().unwrap().revocations().unwrap_or_default()),
            Req::PushRevocations(rs) => {
                self.absorb_revocations(rs);
                Resp::Ok
            }
            Req::PushOps(ops) => {
                self.absorb_ops(ops);
                Resp::Ok
            }
            Req::PushClips(cs) => {
                self.absorb_clips(cs);
                Resp::Ok
            }
            Req::ListClips => Resp::Clips(
                self.inner
                    .store
                    .lock()
                    .unwrap()
                    .list_clips(now_ms(), 1000)
                    .map(|v| v.into_iter().map(|r| r.meta).collect())
                    .unwrap_or_default(),
            ),
            Req::FetchRange { id, offset, len } if !self.clip_live(&id) => {
                let _ = (offset, len);
                Resp::Err("content not available here".into())
            }
            Req::FetchRange { id, offset, len } => {
                match self.inner.store.lock().unwrap().content_range(&id, offset, len.min(crate::proto::CHUNK)) {
                    Ok(Some((total, data))) => Resp::Chunk { total, data },
                    _ => Resp::Err("content not available here".into()),
                }
            }
        }
    }

    fn join_refusal(&self, from: &PublicKey) -> Option<Resp> {
        if !self.initialized() {
            return Some(Resp::Err("this device has no identity yet".into()));
        }
        if self.is_trusted(from) {
            return Some(Resp::Err("already a member".into()));
        }
        None
    }

    /// A device we do not trust shows its certificates (it may have been restored from the recovery phrase). Kept
    /// only if, with them, that device is a member: a stranger cannot fill the store with records.
    fn handle_present(&self, from: PublicKey, certs: Vec<DeviceCert>) {
        let Some(idp) = *self.inner.identity_pub.read().unwrap() else { return };
        let certs: Vec<DeviceCert> = certs.into_iter().filter(|c| c.device == from && !c.is_self_issued()).take(8).collect();
        let (mut all, revs) = {
            let s = self.inner.store.lock().unwrap();
            (s.certs().unwrap_or_default(), s.revocations().unwrap_or_default())
        };
        all.extend(certs.iter().cloned());
        if Membership::evaluate(&idp, &all, &revs).is_member(&from) {
            self.absorb_certs(certs);
        }
    }

    /// First half of a join: remember the joiner's commitment and answer with our nonce.
    fn handle_join_begin(&self, from: PublicKey, name: String, commit: [u8; 32], enc: Option<PublicKey>) -> Resp {
        if let Some(r) = self.join_refusal(&from) {
            return r;
        }
        let now = now_ms();
        let mut offers = self.inner.join_offers.lock().unwrap();
        offers.retain(|_, o| now.saturating_sub(o.at_ms) < JOIN_OFFER_TTL_MS);
        if offers.len() >= MAX_PENDING_JOINS && !offers.contains_key(&from) {
            return Resp::Err("too many pending joins".into());
        }
        let mine = nonce();
        offers.insert(from, JoinOffer { name: clean_name(&name), enc, commit, nonce: mine, at_ms: now });
        Resp::JoinNonce(mine)
    }

    /// Second half: the joiner shows its nonce. If it is the one it committed to, the code is fixed and the
    /// request waits for a person to approve it.
    async fn handle_join_reveal(&self, from: PublicKey, ip: Option<std::net::IpAddr>, joiner_nonce: [u8; 32]) -> Resp {
        if let Some(r) = self.join_refusal(&from) {
            return r;
        }
        let me = self.device_key();
        // One reveal per offer: a second try needs a new offer, and with it a new nonce from us.
        let Some(offer) = self.inner.join_offers.lock().unwrap().remove(&from) else {
            return Resp::Err("no join in progress; start again".into());
        };
        if now_ms().saturating_sub(offer.at_ms) >= JOIN_OFFER_TTL_MS || join_commit(&from, &me, &joiner_nonce) != offer.commit {
            return Resp::Err("join request did not match; start again".into());
        }
        let code = sas(&from, &me, &joiner_nonce, &offer.nonce);
        let (tx, rx) = oneshot::channel();
        {
            let mut p = self.inner.pending.lock().unwrap();
            // A device asking again replaces its earlier request (dropping the sender denies it).
            p.retain(|p| p.key != from);
            // One address cannot fill the list with requests under fresh keys and lock real devices out (M5).
            if ip.is_some() && p.iter().filter(|x| x.ip == ip).count() >= MAX_PENDING_PER_ADDR {
                return Resp::Err("too many pending joins from this address".into());
            }
            if p.len() >= MAX_PENDING_JOINS {
                return Resp::Err("too many pending joins".into());
            }
            p.push(PendingJoin { code: code.clone(), name: offer.name, key: from, enc: offer.enc, ip, reply: tx });
        }
        let r = tokio::time::timeout(Duration::from_secs(600), rx).await;
        self.inner.pending.lock().unwrap().retain(|p| !(p.key == from && p.code == code));
        match r {
            Ok(Ok(Some(g))) => Resp::Grant(g),
            _ => Resp::Denied,
        }
    }
}

/// Pull a clip's content in chunks. The announced size bounds the transfer.
async fn fetch_all(conn: &quinn::Connection, id: &ClipId, expected: u64) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(expected.min(64 * 1024 * 1024) as usize);
    loop {
        let offset = out.len() as u64;
        match request(conn, &Req::FetchRange { id: *id, offset, len: crate::proto::CHUNK }).await.ok()? {
            Resp::Chunk { total, data } => {
                if total != expected || (data.is_empty() && offset < total) || offset + data.len() as u64 > total {
                    return None;
                }
                out.extend_from_slice(&data);
                if out.len() as u64 == total {
                    return Some(out);
                }
            }
            _ => return None,
        }
    }
}

pub(crate) async fn request(conn: &quinn::Connection, req: &Req) -> Result<Resp> {
    let (mut s, mut r) = conn.open_bi().await.map_err(hush_net::Error::from)?;
    write_msg(&mut s, req).await?;
    let _ = s.finish();
    Ok(read_msg(&mut r).await?)
}

const KEYROT_PREFIX: &[u8; 12] = b"hush.keyrot.";

fn keyrot_id(epoch: u32) -> EntryId {
    let mut id = [0u8; 16];
    id[..12].copy_from_slice(KEYROT_PREFIX);
    id[12..].copy_from_slice(&epoch.to_be_bytes());
    id
}

fn is_keyrot(id: &EntryId) -> bool {
    &id[..12] == KEYROT_PREFIX
}

const KEYSEAL_PREFIX: &[u8; 8] = b"hush.ks.";

/// A vault key in the log, sealed to one device's encryption key.
#[derive(serde::Serialize, serde::Deserialize)]
struct KeySeal {
    epoch: u32,
    to: PublicKey,
    blob: Vec<u8>,
}

fn keyseal_id(epoch: u32, to: &PublicKey) -> EntryId {
    let h = Sha256::new().chain_update(b"hush/keyseal-id/v1").chain_update(epoch.to_be_bytes()).chain_update(to).finalize();
    let mut id = [0u8; 16];
    id[..8].copy_from_slice(KEYSEAL_PREFIX);
    id[8..].copy_from_slice(&h[..8]);
    id
}

fn is_keyseal(id: &EntryId) -> bool {
    &id[..8] == KEYSEAL_PREFIX
}

fn keyseal_aad(epoch: u32, to: &PublicKey) -> Vec<u8> {
    let mut a = b"hush/keyseal/v1".to_vec();
    a.extend_from_slice(&epoch.to_be_bytes());
    a.extend_from_slice(to);
    a
}

/// Records in the log that are not vault entries.
fn is_internal(id: &EntryId) -> bool {
    is_keyrot(id) || is_keyseal(id)
}

fn keyrot_aad(id: &EntryId) -> Vec<u8> {
    let mut a = b"hush/key-rotation/v1".to_vec();
    a.extend_from_slice(id);
    a
}

fn load_vault_keys(ks: &dyn KeyStore, profile: &str) -> Result<BTreeMap<u32, SecretKey>> {
    let mut out = BTreeMap::new();
    if let Some(v) = ks.get(&ks_name(profile, "vault-keys"))? {
        let list: Vec<(u32, [u8; 32])> = ciborium::from_reader(v.as_slice()).map_err(|_| Error::msg("corrupt vault keys"))?;
        for (e, k) in list {
            out.insert(e, SecretKey::from_bytes(k));
        }
    }
    Ok(out)
}
