//! The Hush engine: owns identity, vault, clips and the connections to other devices.

use crate::error::{Error, Result};
use crate::proto::{Grant, Req, Resp};
use hush_core::crypto::SecretKey;
use hush_core::hlc::Clock;
use hush_core::identity::{DeviceCert, DeviceKey, Identity, IdentityName, PublicKey, Revocation};
use hush_core::oplog::{EntryId, LwwMap, Op, OpKind, SignedOp};
use hush_keystore::KeyStore;
use hush_net::frame::{read_msg, write_msg};
use hush_net::{policy_any, Node};
use hush_store::{ClipId, ClipMeta, ClipRow, Store};
use hush_vault::Entry;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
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
}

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
        }
    }
}

/// Lifetime of a clip sent with `hush secret`.
pub const SECRET_TTL_MS: u64 = 60_000;

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Short code both users compare when approving a device. Derived from both device keys,
/// so a man in the middle (who must use different keys on each leg) produces different codes.
pub fn sas(a: &PublicKey, b: &PublicKey) -> String {
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    let mut h = Sha256::new();
    h.update(b"hush/sas/v1");
    h.update(lo);
    h.update(hi);
    let d = h.finalize();
    let n = u32::from_be_bytes([d[0], d[1], d[2], d[3]]) % 1_000_000;
    format!("{:03} {:03}", n / 1000, n % 1000)
}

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
    identity: RwLock<Option<Identity>>,
    identity_pub: RwLock<Option<PublicKey>>,
    /// Every vault key epoch this device holds. New entries use the newest; old ones stay readable.
    vault_keys: RwLock<BTreeMap<u32, SecretKey>>,
    revoked: RwLock<HashSet<PublicKey>>,
    pub(crate) trusted: RwLock<HashSet<PublicKey>>,
    lww: Mutex<LwwMap>,
    clock: Mutex<Clock>,
    conns: Mutex<HashMap<PublicKey, quinn::Connection>>,
    pub(crate) known: Mutex<HashMap<PublicKey, PeerInfo>>,
    /// Addresses added by hand, to dial before their key is known.
    manual: Mutex<Vec<SocketAddr>>,
    pending: Mutex<Vec<PendingJoin>>,
    joining: Mutex<Option<String>>,
    /// Devices seen on the network (mDNS), whether or not they are ours.
    pub(crate) discovered: Mutex<HashMap<String, Discovered>>,
    /// While set, local copies are not recorded or announced.
    pub paused: std::sync::atomic::AtomicBool,
    closed: std::sync::atomic::AtomicBool,
}

#[derive(Clone, Debug)]
pub struct Discovered {
    pub name: String,
    /// The identity's name as the device advertises it (unverified until joined); empty if none.
    pub identity_name: String,
    pub key: String,
    pub net: String,
    pub addrs: Vec<SocketAddr>,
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
    pub pending_joins: usize,
    /// This device has been removed from its network by another device.
    pub revoked: bool,
    /// Local copies are not being recorded.
    pub paused: bool,
    pub key_epoch: Option<u32>,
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
        let db_key = SecretKey::from_bytes(get_or_create("db-key")?);
        let store = Store::open(cfg.data_dir.join("hush.db"), &db_key)?;

        let identity_pub = match store.meta_get("identity-pub")? {
            Some(v) => Some(arr32(&v)?),
            None => None,
        };
        let identity = match ks.get(&ks_name(&cfg.profile, "identity-seed"))? {
            Some(v) => Some(Identity::from_seed(&arr32(&v)?)),
            None => None,
        };
        let vault_keys = load_vault_keys(&*ks, &cfg.profile)?;
        let revoked: HashSet<PublicKey> = store.revocations()?.into_iter().map(|r| r.device).collect();

        // Trust only certificates that chain to our identity.
        let mut trusted = HashSet::new();
        if let Some(idp) = identity_pub {
            for c in store.certs()? {
                if c.verify(&idp).is_ok() && !revoked.contains(&c.device) {
                    trusted.insert(c.device);
                }
            }
        }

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
            let _ = lww.apply(&op, &trusted);
        }

        let inner = Arc::new(Inner {
            cfg,
            store: Mutex::new(store),
            device,
            node,
            link_hub,
            link_node,
            link_out: Mutex::new(Some(link_out)),
            identity: RwLock::new(identity),
            identity_pub: RwLock::new(identity_pub),
            vault_keys: RwLock::new(vault_keys),
            revoked: RwLock::new(revoked),
            trusted: RwLock::new(trusted),
            lww: Mutex::new(lww),
            clock: Mutex::new(clock),
            conns: Mutex::new(HashMap::new()),
            known: Mutex::new(HashMap::new()),
            manual: Mutex::new(manual),
            pending: Mutex::new(Vec::new()),
            joining: Mutex::new(None),
            discovered: Mutex::new(HashMap::new()),
            paused: std::sync::atomic::AtomicBool::new(false),
            closed: std::sync::atomic::AtomicBool::new(false),
        });
        let d = Daemon { inner };
        d.refresh_own_cert();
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

    /// Stop networking: close every connection and the listening socket. State on disk is untouched,
    /// so a new `Daemon::start` on the same data directory resumes where this one left off.
    pub fn shutdown(&self) {
        self.inner.closed.store(true, std::sync::atomic::Ordering::Relaxed);
        for (_, c) in self.inner.conns.lock().unwrap().drain() {
            c.close(0u32.into(), b"shutdown");
        }
        self.inner.node.close();
        self.inner.link_node.close();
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
            devices: self.inner.trusted.read().unwrap().len(),
            connected: self.inner.conns.lock().unwrap().len(),
            joining_code: self.inner.joining.lock().unwrap().clone(),
            pending_joins: self.inner.pending.lock().unwrap().len(),
            revoked: self.inner.revoked.read().unwrap().contains(&self.device_key()),
            paused: self.inner.paused.load(std::sync::atomic::Ordering::Relaxed),
            key_epoch: self.inner.vault_keys.read().unwrap().keys().next_back().copied(),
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

    /// Rebuild an identity from its recovery phrase on a fresh device (after losing every device).
    /// The vault starts empty: bring it back with `vault import-encrypted` from a backup export.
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
        let cert = identity.issue_cert(self.device_key(), &self.inner.cfg.device_name, now_ms());
        self.ks_put("identity-seed", &identity.seed()[..])?;
        self.set_vault_keys(vec![(0, *SecretKey::generate().as_bytes())])?;
        {
            let s = self.inner.store.lock().unwrap();
            s.meta_set("identity-pub", &idp)?;
            s.put_cert(&cert)?;
        }
        self.inner.trusted.write().unwrap().insert(cert.device);
        *self.inner.identity_pub.write().unwrap() = Some(idp);
        if !name.trim().is_empty() {
            let n = identity.sign_name(name, now_ms());
            self.inner.store.lock().unwrap().meta_set("identity-name", &serde_json::to_vec(&n).expect("a name serialises"))?;
        }
        *self.inner.identity.write().unwrap() = Some(identity);
        Ok(phrase.to_string())
    }

    /// The identity's signed name, if it has one.
    pub fn identity_name(&self) -> Option<IdentityName> {
        let v = self.inner.store.lock().unwrap().meta_get("identity-name").ok()??;
        serde_json::from_slice(&v).ok()
    }

    /// Rename the identity. Any trusted device may; the change reaches the others on sync.
    pub fn set_identity_name(&self, name: &str) -> Result<()> {
        let n = {
            let id = self.inner.identity.read().unwrap();
            let id = id.as_ref().ok_or_else(|| Error::msg("not initialized"))?;
            // Strictly newer than what we hold, even if the clock is behind.
            let at = now_ms().max(self.identity_name().map_or(0, |c| c.at_ms + 1));
            id.sign_name(name, at)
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
        if let Ok(v) = serde_json::to_vec(&n) {
            let _ = self.inner.store.lock().unwrap().meta_set("identity-name", &v);
        }
    }

    pub fn devices(&self) -> Result<Vec<DeviceCert>> {
        Ok(self.inner.store.lock().unwrap().certs()?)
    }

    // ---- joining ---------------------------------------------------------

    /// Ask the device at `addr` to let this one join. Returns the code to compare on both screens;
    /// the grant arrives in the background once the other side approves.
    pub async fn join_start(&self, addrs: Vec<SocketAddr>) -> Result<String> {
        if self.initialized() {
            return Err(Error::msg("this device already belongs to an identity"));
        }
        let (peer, addr) = self.connect_any(&addrs).await?;
        let code = sas(&peer.key, &self.device_key());
        *self.inner.joining.lock().unwrap() = Some(code.clone());
        let d = self.clone();
        tokio::spawn(async move {
            let r = d.join_wait(peer, addr).await;
            *d.inner.joining.lock().unwrap() = None;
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

    async fn join_wait(&self, peer: hush_net::Peer, addr: SocketAddr) -> Result<()> {
        let resp = tokio::time::timeout(
            Duration::from_secs(600),
            request(&peer.conn, &Req::Join { name: self.inner.cfg.device_name.clone() }),
        )
        .await
        .map_err(|_| Error::msg("join timed out"))??;
        let grant = match resp {
            Resp::Grant(g) => g,
            Resp::Denied => return Err(Error::msg("join was denied")),
            Resp::Err(e) => return Err(Error::msg(e)),
            _ => return Err(Error::msg("unexpected reply to join")),
        };
        // Accept only certificates that chain to the identity we were just given.
        let mut certs = Vec::new();
        for c in &grant.certs {
            c.verify(&grant.identity_pub)?;
            certs.push(c.clone());
        }
        if !certs.iter().any(|c| c.device == self.device_key()) {
            return Err(Error::msg("grant did not include a certificate for this device"));
        }
        self.ks_put("identity-seed", &grant.identity_seed)?;
        self.set_vault_keys(grant.vault_keys.clone())?;
        {
            let s = self.inner.store.lock().unwrap();
            s.meta_set("identity-pub", &grant.identity_pub)?;
            for c in &certs {
                s.put_cert(c)?;
            }
        }
        {
            let mut t = self.inner.trusted.write().unwrap();
            for c in &certs {
                t.insert(c.device);
            }
        }
        *self.inner.identity.write().unwrap() = Some(Identity::from_seed(&grant.identity_seed));
        *self.inner.identity_pub.write().unwrap() = Some(grant.identity_pub);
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
            let i = list.iter().position(|p| norm(&p.code) == norm(code)).ok_or_else(|| Error::msg("no pending join with that code"))?;
            list.remove(i)
        };
        if !approve {
            let _ = p.reply.send(None);
            return Ok(());
        }
        let grant = {
            let id = self.inner.identity.read().unwrap();
            let id = id.as_ref().ok_or_else(|| Error::msg("not initialized"))?;
            let idp = id.public();
            let cert = id.issue_cert(p.key, &p.name, now_ms());
            {
                let s = self.inner.store.lock().unwrap();
                s.put_cert(&cert)?;
            }
            self.inner.trusted.write().unwrap().insert(cert.device);
            let vault_keys: Vec<(u32, [u8; 32])> =
                self.inner.vault_keys.read().unwrap().iter().map(|(e, k)| (*e, *k.as_bytes())).collect();
            // Read these before building the grant: a store guard in the literal would live to the
            // end of the statement and `identity_name` needs the same lock.
            let name = self.identity_name();
            let certs = self.inner.store.lock().unwrap().certs()?;
            Grant {
                identity_pub: idp,
                identity_seed: *id.seed(),
                vault_keys,
                certs,
                name,
            }
        };
        let _ = p.reply.send(Some(grant));
        // Tell already-connected devices now; otherwise they would only learn of it on their next reconnect.
        if let Ok(certs) = self.devices() {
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

    pub fn discovered(&self) -> Vec<Discovered> {
        self.inner.discovered.lock().unwrap().values().cloned().collect()
    }

    /// Record a device seen on the network, by our own mDNS browser or by the platform's (Bonjour on
    /// iOS). Devices in our network are also remembered as peers so they get dialled. Our own
    /// advertisement is ignored.
    pub fn note_discovered(&self, rec: Discovered) {
        if rec.key == hex::encode(self.device_key()) {
            return;
        }
        let ours = self.status().net_id.is_some_and(|n| n == rec.net);
        let peer = ours.then(|| hex::decode(&rec.key).ok().and_then(|v| PublicKey::try_from(v).ok())).flatten();
        let (name, addrs) = (rec.name.clone(), rec.addrs.clone());
        self.inner.discovered.lock().unwrap().insert(rec.key.clone(), rec);
        if let Some(k) = peer {
            self.note_peer(k, name, addrs);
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

    fn set_vault_keys(&self, keys: Vec<(u32, [u8; 32])>) -> Result<()> {
        let mut buf = Vec::new();
        ciborium::into_writer(&keys, &mut buf).map_err(|_| Error::msg("cannot encode keys"))?;
        self.ks_put("vault-keys", &buf)?;
        let mut m = self.inner.vault_keys.write().unwrap();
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
            let t = self.inner.trusted.read().unwrap();
            self.inner.lww.lock().unwrap().apply(&op, &t)?;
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
            .filter(|(id, _)| !is_keyrot(id))
            .filter_map(|(id, blob)| {
                let e = self.open(id, blob)?;
                Some(EntrySummary { id: hex::encode(id), title: e.title.clone(), url: e.url.clone(), username: e.username.clone(), has_otp: !e.otp.is_empty(), wifi: e.wifi.is_some() })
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
        self.current_key()?;
        let lww = self.inner.lww.lock().unwrap();
        Ok(lww.live().filter(|(id, _)| !is_keyrot(id)).filter_map(|(id, blob)| self.open(id, blob)).collect())
    }

    /// Start a new vault key epoch. The new key is stored in the log wrapped under the previous one, so a
    /// device that was offline can follow the chain when it reconnects; a removed device cannot.
    pub fn rotate_vault_key(&self) -> Result<u32> {
        let (prev_epoch, prev) = self.current_key()?;
        let epoch = prev_epoch + 1;
        let new = SecretKey::generate();
        let id = keyrot_id(epoch);
        let wrapped = hush_core::crypto::wrap_key(&prev, &keyrot_aad(&id), &new);
        self.set_vault_keys(vec![(epoch, *new.as_bytes())])?;
        self.commit_local(self.local_op(id, OpKind::Put(wrapped)))?;
        Ok(epoch)
    }

    /// Learn newer vault keys from rotation records in the log, following the chain epoch by epoch.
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
                    if self.set_vault_keys(vec![(epoch + 1, *next.as_bytes())]).is_err() {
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
        let rev = {
            let id = self.inner.identity.read().unwrap();
            id.as_ref().ok_or_else(|| Error::msg("not initialized"))?.revoke(*target, now_ms())
        };
        // Tell the device itself first, best effort, so it knows why it stopped syncing.
        let conn = self.inner.conns.lock().unwrap().get(target).cloned();
        if let Some(c) = conn {
            let _ = tokio::time::timeout(Duration::from_secs(2), request(&c, &Req::PushRevocations(vec![rev.clone()]))).await;
        }
        self.apply_revocation(rev.clone())?;
        self.rotate_vault_key()?;
        self.broadcast(Req::PushRevocations(vec![rev]));
        Ok(())
    }

    fn apply_revocation(&self, rev: Revocation) -> Result<()> {
        let idp = self.inner.identity_pub.read().unwrap().ok_or_else(|| Error::msg("not initialized"))?;
        rev.verify(&idp)?;
        {
            let s = self.inner.store.lock().unwrap();
            s.put_revocation(&rev)?;
            s.remove_cert(&rev.device)?;
        }
        self.inner.revoked.write().unwrap().insert(rev.device);
        self.inner.trusted.write().unwrap().remove(&rev.device);
        self.inner.known.lock().unwrap().remove(&rev.device);
        if let Some(c) = self.inner.conns.lock().unwrap().remove(&rev.device) {
            c.close(2u32.into(), b"removed");
        }
        Ok(())
    }

    fn absorb_revocations(&self, revs: Vec<Revocation>) {
        for r in revs {
            if !self.inner.revoked.read().unwrap().contains(&r.device) {
                let _ = self.apply_revocation(r);
            }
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
        let snippet = if concealed || !mime.starts_with("text/") {
            None
        } else {
            Some(String::from_utf8_lossy(content).chars().take(80).collect::<String>())
        };
        let meta = ClipMeta {
            id,
            origin: self.device_key(),
            created_ms: now,
            // Secrets are short-lived; ordinary clips follow the retention setting.
            expires_ms: now + if concealed { SECRET_TTL_MS.min(self.inner.cfg.clip_ttl_ms) } else { self.inner.cfg.clip_ttl_ms },
            mime: mime.to_owned(),
            size: content.len() as u64,
            hash: Sha256::digest(content).into(),
            snippet,
            name,
            secret: concealed,
        };
        {
            let s = self.inner.store.lock().unwrap();
            s.put_clip(&meta)?;
            s.set_content(&id, content)?;
        }
        self.broadcast(Req::PushClips(vec![meta]));
        Ok(id)
    }

    pub fn clip_list(&self, limit: usize) -> Result<Vec<ClipSummary>> {
        let rows = self.inner.store.lock().unwrap().list_clips(now_ms(), limit)?;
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

    pub fn clip_pin(&self, id: &ClipId, pinned: bool) -> Result<()> {
        Ok(self.inner.store.lock().unwrap().set_pinned(id, pinned)?)
    }

    /// Return a clip's content, fetching it from the origin (or any peer holding it) if needed.
    pub async fn clip_content(&self, id: &ClipId) -> Result<Vec<u8>> {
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
        Ok(self.inner.store.lock().unwrap().prune(now_ms())?)
    }

    // ---- networking ----------------------------------------------------------

    fn is_trusted(&self, k: &PublicKey) -> bool {
        self.inner.trusted.read().unwrap().contains(k)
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

    /// What this device shows on links so its other devices recognise it (rotates; None before an identity).
    pub fn presence_token(&self) -> Option<[u8; 8]> {
        let idp = (*self.inner.identity_pub.read().unwrap())?;
        Some(hush_net::link::presence_token(&idp, now_ms() / 1000))
    }

    /// Whether a device on a link showed this identity's token: worth connecting to.
    pub fn presence_matches(&self, token: &[u8]) -> bool {
        match *self.inner.identity_pub.read().unwrap() {
            Some(idp) => hush_net::link::presence_matches(&idp, now_ms() / 1000, token),
            None => false,
        }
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
                    if tick % 20 == 0 {
                        let _ = d.prune();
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
                if *k != self.device_key() && !on_ip && self.is_trusted(k) {
                    targets.extend(info.addrs.iter().map(|a| (Some(*k), *a)));
                }
            }
            for a in self.inner.manual.lock().unwrap().iter() {
                targets.push((None, *a));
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
        if !self.is_trusted(&peer.key) {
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

    /// Exchange everything: certificates, vault ops and clip announcements, in both directions.
    async fn sync(&self, conn: &quinn::Connection) -> Result<()> {
        if let Resp::Certs(cs) = request(conn, &Req::PullCerts).await? {
            self.absorb_certs(cs);
        }
        if let Resp::Revocations(rs) = request(conn, &Req::PullRevocations).await? {
            self.absorb_revocations(rs);
        }
        // A peer from before identity names does not know this request; carry on with the rest of the sync.
        if let Ok(Resp::Name(Some(n))) = request(conn, &Req::PullName).await {
            self.absorb_name(n);
        }
        if let Resp::Ops(ops) = request(conn, &Req::PullOps).await? {
            self.absorb_ops(ops);
        }
        if let Resp::Clips(cs) = request(conn, &Req::ListClips).await? {
            self.absorb_clips(cs);
        }
        let revs = self.inner.store.lock().unwrap().revocations()?;
        request(conn, &Req::PushRevocations(revs)).await?;
        // Only the dialing side runs this sync, so the name goes both ways here, like the ops and clips: a peer
        // that only ever accepts our connections would otherwise never learn it. Older peers refuse it; fine.
        if let Some(n) = self.identity_name() {
            let _ = request(conn, &Req::PushName(n)).await;
        }
        let ops = self.inner.store.lock().unwrap().load_ops()?;
        request(conn, &Req::PushOps(ops)).await?;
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

    /// If this device was renamed (the OS computer name changed), certify the new name so the
    /// other devices list it correctly. Any trusted device holds the identity key, so it can.
    fn refresh_own_cert(&self) {
        let me = self.device_key();
        let name = self.inner.cfg.device_name.clone();
        let Ok(certs) = self.devices() else { return };
        let Some(mine) = certs.iter().find(|c| c.device == me) else { return };
        if mine.name == name {
            return;
        }
        let cert = {
            let id = self.inner.identity.read().unwrap();
            let Some(id) = id.as_ref() else { return };
            id.issue_cert(me, &name, now_ms().max(mine.issued_at_ms + 1))
        };
        let _ = self.inner.store.lock().unwrap().put_cert(&cert);
    }

    fn absorb_certs(&self, certs: Vec<DeviceCert>) {
        let Some(idp) = *self.inner.identity_pub.read().unwrap() else { return };
        let held: HashMap<PublicKey, u64> =
            self.devices().unwrap_or_default().into_iter().map(|c| (c.device, c.issued_at_ms)).collect();
        for c in certs {
            // A device may be re-certified under a new name; keep the newest certificate.
            if held.get(&c.device).is_some_and(|&t| t >= c.issued_at_ms) {
                continue;
            }
            if c.verify(&idp).is_ok() && !self.inner.revoked.read().unwrap().contains(&c.device) {
                let _ = self.inner.store.lock().unwrap().put_cert(&c);
                self.inner.trusted.write().unwrap().insert(c.device);
            }
        }
    }

    fn absorb_ops(&self, ops: Vec<SignedOp>) {
        for op in ops {
            let changed = {
                let t = self.inner.trusted.read().unwrap();
                self.inner.lww.lock().unwrap().apply(&op, &t)
            };
            self.inner.clock.lock().unwrap().observe(op.op.hlc, now_ms());
            if changed.is_ok() {
                let _ = self.inner.store.lock().unwrap().append_op(&op);
            }
        }
        self.adopt_rotations();
    }

    fn absorb_clips(&self, clips: Vec<ClipMeta>) {
        let now = now_ms();
        for m in clips {
            if m.expires_ms > now && self.is_trusted(&m.origin) {
                let _ = self.inner.store.lock().unwrap().put_clip(&m);
            }
        }
    }

    /// Serve one connection: answer requests until it closes.
    async fn serve(&self, peer: hush_net::Peer) {
        let trusted = self.is_trusted(&peer.key);
        if trusted {
            // An inbound connection from a known device counts as a live link too.
            self.inner.conns.lock().unwrap().entry(peer.key).or_insert_with(|| peer.conn.clone());
        }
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
            if !trusted {
                // Untrusted peers get one request (a join); keep the connection until it is answered.
            }
        }
        self.unregister(&peer.key, id);
    }

    async fn handle(&self, from: PublicKey, req: Req) -> Resp {
        if let Req::Join { name } = req {
            return self.handle_join(from, name).await;
        }
        if !self.is_trusted(&from) {
            return Resp::Err("not a trusted device".into());
        }
        match req {
            Req::Join { .. } => unreachable!(),
            Req::PullCerts => Resp::Certs(self.devices().unwrap_or_default()),
            Req::PushCerts(cs) => {
                self.absorb_certs(cs);
                Resp::Ok
            }
            Req::PullOps => Resp::Ops(self.inner.store.lock().unwrap().load_ops().unwrap_or_default()),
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
            Req::FetchRange { id, offset, len } => {
                match self.inner.store.lock().unwrap().content_range(&id, offset, len.min(crate::proto::CHUNK)) {
                    Ok(Some((total, data))) => Resp::Chunk { total, data },
                    _ => Resp::Err("content not available here".into()),
                }
            }
        }
    }

    async fn handle_join(&self, from: PublicKey, name: String) -> Resp {
        if !self.initialized() {
            return Resp::Err("this device has no identity yet".into());
        }
        if self.is_trusted(&from) {
            return Resp::Err("already a member".into());
        }
        let code = sas(&from, &self.device_key());
        let (tx, rx) = oneshot::channel();
        {
            let mut p = self.inner.pending.lock().unwrap();
            if p.len() >= 8 {
                return Resp::Err("too many pending joins".into());
            }
            p.push(PendingJoin { code: code.clone(), name, key: from, reply: tx });
        }
        let r = tokio::time::timeout(Duration::from_secs(600), rx).await;
        self.inner.pending.lock().unwrap().retain(|p| p.code != code);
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
