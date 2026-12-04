//! The Hush engine: owns identity, vault, clips and the connections to other devices.

use crate::error::{Error, Result};
use crate::proto::{Grant, Req, Resp};
use hush_core::crypto::SecretKey;
use hush_core::hlc::Clock;
use hush_core::identity::{DeviceCert, DeviceKey, Identity, PublicKey};
use hush_core::oplog::{EntryId, LwwMap, Op, OpKind, SignedOp};
use hush_keystore::KeyStore;
use hush_net::frame::{read_msg, write_msg};
use hush_net::{policy_any, Node};
use hush_store::{ClipId, ClipMeta, ClipRow, Store};
use hush_vault::Entry;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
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
    identity: RwLock<Option<Identity>>,
    identity_pub: RwLock<Option<PublicKey>>,
    vault_key: RwLock<Option<SecretKey>>,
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
}

#[derive(Clone, Debug)]
pub struct Discovered {
    pub name: String,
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
    pub listen: String,
    pub devices: usize,
    pub connected: usize,
    pub joining_code: Option<String>,
    pub pending_joins: usize,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EntrySummary {
    pub id: String,
    pub title: String,
    pub url: String,
    pub username: String,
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
        let vault_key = match ks.get(&ks_name(&cfg.profile, "vault-key"))? {
            Some(v) => Some(SecretKey::from_bytes(arr32(&v)?)),
            None => None,
        };

        // Trust only certificates that chain to our identity.
        let mut trusted = HashSet::new();
        if let Some(idp) = identity_pub {
            for c in store.certs()? {
                if c.verify(&idp).is_ok() {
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
            identity: RwLock::new(identity),
            identity_pub: RwLock::new(identity_pub),
            vault_key: RwLock::new(vault_key),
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
        });
        let d = Daemon { inner };
        d.spawn_accept();
        d.spawn_maintain();
        if d.inner.cfg.mdns {
            crate::discovery::spawn(d.clone());
        }
        if d.inner.cfg.clipboard {
            crate::clipboard::spawn(d.clone());
        }
        Ok(d)
    }

    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.inner.node.local_addr()?)
    }

    pub fn device_key(&self) -> PublicKey {
        self.inner.device.public()
    }

    pub fn initialized(&self) -> bool {
        self.inner.identity_pub.read().unwrap().is_some() && self.inner.vault_key.read().unwrap().is_some()
    }

    pub fn status(&self) -> Status {
        let idp = *self.inner.identity_pub.read().unwrap();
        Status {
            device_name: self.inner.cfg.device_name.clone(),
            device_key: hex::encode(self.device_key()),
            initialized: self.initialized(),
            net_id: idp.map(|p| net_id(&p)),
            listen: self.local_addr().map(|a| a.to_string()).unwrap_or_default(),
            devices: self.inner.trusted.read().unwrap().len(),
            connected: self.inner.conns.lock().unwrap().len(),
            joining_code: self.inner.joining.lock().unwrap().clone(),
            pending_joins: self.inner.pending.lock().unwrap().len(),
        }
    }

    fn ks_put(&self, name: &str, v: &[u8]) -> Result<()> {
        Ok(self.inner.cfg.keystore.put(&ks_name(&self.inner.cfg.profile, name), v)?)
    }

    // ---- identity ------------------------------------------------------

    /// Create a new identity on this device. Returns the 24-word recovery phrase, to be shown once.
    pub fn init(&self) -> Result<String> {
        if self.initialized() {
            return Err(Error::msg("this device already belongs to an identity"));
        }
        let (identity, phrase) = Identity::generate();
        let vault_key = SecretKey::generate();
        let idp = identity.public();
        let cert = identity.issue_cert(self.device_key(), &self.inner.cfg.device_name, now_ms());
        self.ks_put("identity-seed", &identity.seed()[..])?;
        self.ks_put("vault-key", vault_key.as_bytes())?;
        {
            let s = self.inner.store.lock().unwrap();
            s.meta_set("identity-pub", &idp)?;
            s.put_cert(&cert)?;
        }
        self.inner.trusted.write().unwrap().insert(cert.device);
        *self.inner.identity_pub.write().unwrap() = Some(idp);
        *self.inner.identity.write().unwrap() = Some(identity);
        *self.inner.vault_key.write().unwrap() = Some(vault_key);
        Ok(phrase.to_string())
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
        self.ks_put("vault-key", &grant.vault_key)?;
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
        *self.inner.vault_key.write().unwrap() = Some(SecretKey::from_bytes(grant.vault_key));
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
            let vk = self.inner.vault_key.read().unwrap();
            let vk = vk.as_ref().ok_or_else(|| Error::msg("no vault key"))?;
            Grant {
                identity_pub: idp,
                identity_seed: *id.seed(),
                vault_key: *vk.as_bytes(),
                certs: self.inner.store.lock().unwrap().certs()?,
            }
        };
        let _ = p.reply.send(Some(grant));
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

    // ---- vault -----------------------------------------------------------

    fn vault_key(&self) -> Result<SecretKey> {
        self.inner.vault_key.read().unwrap().clone().ok_or_else(|| Error::msg("not initialized"))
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

    pub fn vault_put(&self, id: Option<EntryId>, entry: &Entry) -> Result<EntryId> {
        let key = self.vault_key()?;
        let id = id.unwrap_or_else(hush_vault::new_id);
        let op = self.local_op(id, OpKind::Put(hush_vault::seal_entry(&key, &id, entry)));
        self.commit_local(op)?;
        Ok(id)
    }

    pub fn vault_delete(&self, id: &EntryId) -> Result<()> {
        let op = self.local_op(*id, OpKind::Delete);
        self.commit_local(op)
    }

    pub fn vault_get(&self, id: &EntryId) -> Result<Option<Entry>> {
        let key = self.vault_key()?;
        let lww = self.inner.lww.lock().unwrap();
        match lww.get(id) {
            Some(blob) => Ok(Some(hush_vault::open_entry(&key, id, blob)?)),
            None => Ok(None),
        }
    }

    pub fn vault_list(&self) -> Result<Vec<EntrySummary>> {
        let key = self.vault_key()?;
        let lww = self.inner.lww.lock().unwrap();
        let mut out: Vec<EntrySummary> = lww
            .live()
            .filter_map(|(id, blob)| {
                let e = hush_vault::open_entry(&key, id, blob).ok()?;
                Some(EntrySummary { id: hex::encode(id), title: e.title.clone(), url: e.url.clone(), username: e.username.clone() })
            })
            .collect();
        out.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        Ok(out)
    }

    pub fn vault_all(&self) -> Result<Vec<Entry>> {
        let key = self.vault_key()?;
        let lww = self.inner.lww.lock().unwrap();
        Ok(lww.live().filter_map(|(id, blob)| hush_vault::open_entry(&key, id, blob).ok()).collect())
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
        let d = self.clone();
        tokio::spawn(async move {
            while let Some(incoming) = d.inner.node.accept().await {
                let Ok(peer) = incoming else { continue };
                let d = d.clone();
                tokio::spawn(async move { d.serve(peer).await });
            }
        });
    }

    fn spawn_maintain(&self) {
        let d = self.clone();
        tokio::spawn(async move {
            let mut tick = 0u64;
            loop {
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
                if *k != self.device_key() && !conns.contains_key(k) && self.is_trusted(k) {
                    targets.extend(info.addrs.iter().map(|a| (Some(*k), *a)));
                }
            }
            for a in self.inner.manual.lock().unwrap().iter() {
                targets.push((None, *a));
            }
        }
        for (key, addr) in targets {
            if let Some(k) = key {
                if self.inner.conns.lock().unwrap().contains_key(&k) {
                    continue;
                }
            }
            let d = self.clone();
            tokio::spawn(async move {
                let _ = tokio::time::timeout(Duration::from_secs(5), d.dial(addr)).await;
            });
        }
    }

    /// Dial a peer, require it to be one of ours, then sync.
    async fn dial(&self, addr: SocketAddr) -> Result<()> {
        let peer = self.inner.node.connect(addr).await?;
        if !self.is_trusted(&peer.key) {
            peer.conn.close(1u32.into(), b"untrusted");
            return Err(Error::msg("peer is not one of our devices"));
        }
        if self.inner.conns.lock().unwrap().contains_key(&peer.key) {
            peer.conn.close(0u32.into(), b"duplicate");
            return Ok(());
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
        if let Resp::Ops(ops) = request(conn, &Req::PullOps).await? {
            self.absorb_ops(ops);
        }
        if let Resp::Clips(cs) = request(conn, &Req::ListClips).await? {
            self.absorb_clips(cs);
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

    fn absorb_certs(&self, certs: Vec<DeviceCert>) {
        let Some(idp) = *self.inner.identity_pub.read().unwrap() else { return };
        for c in certs {
            if c.verify(&idp).is_ok() {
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
            Req::PullOps => Resp::Ops(self.inner.store.lock().unwrap().load_ops().unwrap_or_default()),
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
