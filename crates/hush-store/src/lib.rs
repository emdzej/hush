//! Encrypted local storage. The database key comes from the OS key store.
//!
//! * `ops`: persisted signed vault operations (replayed into an `LwwMap` on start).
//! * `clips`: clipboard announcements, with content cached only once fetched.

use hush_core::crypto::SecretKey;
use hush_core::oplog::SignedOp;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("wrong database key or corrupt database")]
    BadKey,
    #[error("content does not match announced hash")]
    HashMismatch,
    #[error("unknown clip")]
    UnknownClip,
    #[error("encoding error")]
    Encoding,
}

pub type Result<T> = std::result::Result<T, Error>;

pub type ClipId = [u8; 16];

/// What is announced to peers. Content is fetched lazily.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipMeta {
    pub id: ClipId,
    pub origin: [u8; 32],
    pub created_ms: u64,
    pub expires_ms: u64,
    pub mime: String,
    pub size: u64,
    pub hash: [u8; 32],
    /// Short preview; `None` for concealed items or when previews are off.
    pub snippet: Option<String>,
    /// File name, for file clips.
    #[serde(default)]
    pub name: Option<String>,
    /// Sent as a secret: no preview, short lifetime.
    #[serde(default)]
    pub secret: bool,
    /// The origin device's signature over everything above (`signing_bytes`), so no other device can announce a
    /// clip in its name or alter one on the way (M11).
    #[serde(default)]
    pub sig: Vec<u8>,
}

impl ClipMeta {
    /// What the origin signs: a domain label and the announcement without its signature.
    pub fn signing_bytes(&self) -> Vec<u8> {
        let unsigned = ClipMeta { sig: Vec::new(), ..self.clone() };
        let mut buf = b"hush/clip-announce/v1".to_vec();
        ciborium::into_writer(&unsigned, &mut buf).expect("encoding to memory");
        buf
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipRow {
    pub meta: ClipMeta,
    pub pinned: bool,
    pub cached: bool,
}

pub struct Store {
    db: Connection,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS ops (
    seq     INTEGER PRIMARY KEY AUTOINCREMENT,
    entry   BLOB NOT NULL,
    wall_ms INTEGER NOT NULL,
    counter INTEGER NOT NULL,
    device  BLOB NOT NULL,
    op      BLOB NOT NULL,
    UNIQUE (entry, wall_ms, counter, device)
);
CREATE TABLE IF NOT EXISTS clips (
    id         BLOB PRIMARY KEY,
    created_ms INTEGER NOT NULL,
    expires_ms INTEGER NOT NULL,
    pinned     INTEGER NOT NULL DEFAULT 0,
    meta       BLOB NOT NULL,
    content    BLOB
);
CREATE TABLE IF NOT EXISTS meta (k TEXT PRIMARY KEY, v BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS revoked (device BLOB PRIMARY KEY, rec BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS certs (device BLOB PRIMARY KEY, cert BLOB NOT NULL);
-- Every device certificate (kind 0) and removal (kind 1) ever accepted, keyed by its statement hash. Only
-- grows: which ones count is worked out from all of them (hush_core::membership). Replaces `certs` and
-- `revoked`, which held one record per device.
CREATE TABLE IF NOT EXISTS membership (hash BLOB PRIMARY KEY, kind INTEGER NOT NULL, rec BLOB NOT NULL);
CREATE INDEX IF NOT EXISTS clips_created ON clips (created_ms DESC);
";

impl Store {
    pub fn open(path: impl AsRef<Path>, key: &SecretKey) -> Result<Self> {
        let db = Connection::open(path)?;
        Self::init(db, key)
    }

    /// Close the database file now, releasing its locks (iOS kills an app suspended while holding a lock on a
    /// file in a shared container). Later calls see an empty in-memory database and fail.
    pub fn close(&mut self) {
        if let Ok(empty) = Connection::open_in_memory() {
            let _ = std::mem::replace(&mut self.db, empty).close();
        }
    }

    pub fn open_in_memory(key: &SecretKey) -> Result<Self> {
        Self::init(Connection::open_in_memory()?, key)
    }

    fn init(db: Connection, key: &SecretKey) -> Result<Self> {
        // Raw 256-bit key, no KDF: it is already uniformly random.
        let pragma = format!("x'{}'", hex::encode(key.as_bytes()));
        db.pragma_update(None, "key", &pragma)?;
        // A wrong key surfaces on first read.
        db.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))
            .map_err(|_| Error::BadKey)?;
        // WAL and a busy timeout let a second process (an iOS extension) read while the app writes.
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        // Deleted clips and entries are overwritten with zeros rather than left in free pages (L7).
        db.pragma_update(None, "secure_delete", "ON")?;
        db.execute_batch(SCHEMA)?;
        let s = Self { db };
        s.migrate_membership()?;
        Ok(s)
    }

    /// Move records from the one-per-device tables into `membership`, once.
    fn migrate_membership(&self) -> Result<()> {
        let n: i64 = self.db.query_row("SELECT count(*) FROM certs", [], |r| r.get(0))?;
        let m: i64 = self.db.query_row("SELECT count(*) FROM revoked", [], |r| r.get(0))?;
        if n == 0 && m == 0 {
            return Ok(());
        }
        let certs: Vec<Vec<u8>> = self.db.prepare("SELECT cert FROM certs")?.query_map([], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
        for b in certs {
            if let Ok(c) = ciborium::from_reader::<hush_core::identity::DeviceCert, _>(b.as_slice()) {
                self.put_cert(&c)?;
            }
        }
        let revs: Vec<Vec<u8>> = self.db.prepare("SELECT rec FROM revoked")?.query_map([], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
        for b in revs {
            if let Ok(r) = ciborium::from_reader::<hush_core::identity::Revocation, _>(b.as_slice()) {
                self.put_revocation(&r)?;
            }
        }
        self.db.execute_batch("DELETE FROM certs; DELETE FROM revoked;")?;
        Ok(())
    }

    /// Erase the vault and clips, for a device that was removed from its identity. Membership records stay,
    /// so the device can tell whether it was let back in (and then sync again).
    pub fn wipe_data(&self) -> Result<()> {
        self.db.execute_batch("DELETE FROM ops; DELETE FROM clips;")?;
        // Overwrite freed pages rather than leaving the content in the file.
        let _ = self.db.execute_batch("VACUUM;");
        Ok(())
    }

    // ---- ops -----------------------------------------------------------

    /// Persist an op. Returns false if it was already stored.
    pub fn append_op(&self, op: &SignedOp) -> Result<bool> {
        let mut buf = Vec::new();
        ciborium::into_writer(op, &mut buf).map_err(|_| Error::Encoding)?;
        let n = self.db.execute(
            "INSERT OR IGNORE INTO ops (entry, wall_ms, counter, device, op) VALUES (?1,?2,?3,?4,?5)",
            params![
                &op.op.entry[..],
                op.op.hlc.wall_ms as i64,
                op.op.hlc.counter,
                &op.op.device[..],
                buf
            ],
        )?;
        Ok(n > 0)
    }

    pub fn load_ops(&self) -> Result<Vec<SignedOp>> {
        let mut stmt = self.db.prepare("SELECT op FROM ops ORDER BY seq")?;
        let blobs = stmt.query_map([], |r| r.get::<_, Vec<u8>>(0))?;
        blobs
            .map(|b| ciborium::from_reader(b?.as_slice()).map_err(|_| Error::Encoding))
            .collect()
    }

    // ---- meta and device certificates ------------------------------------

    pub fn meta_get(&self, k: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.db.query_row("SELECT v FROM meta WHERE k = ?1", [k], |r| r.get(0)).optional()?)
    }

    pub fn meta_set(&self, k: &str, v: &[u8]) -> Result<()> {
        self.db.execute("INSERT INTO meta (k, v) VALUES (?1, ?2) ON CONFLICT(k) DO UPDATE SET v = ?2", params![k, v])?;
        Ok(())
    }

    pub fn meta_delete(&self, k: &str) -> Result<()> {
        self.db.execute("DELETE FROM meta WHERE k = ?1", [k])?;
        Ok(())
    }

    fn put_membership(&self, kind: i64, hash: &[u8], rec: &impl serde::Serialize) -> Result<bool> {
        let mut buf = Vec::new();
        ciborium::into_writer(rec, &mut buf).map_err(|_| Error::Encoding)?;
        Ok(self.db.execute("INSERT OR IGNORE INTO membership (hash, kind, rec) VALUES (?1, ?2, ?3)", params![hash, kind, buf])? > 0)
    }

    fn membership<T: serde::de::DeserializeOwned>(&self, kind: i64) -> Result<Vec<T>> {
        let mut stmt = self.db.prepare("SELECT rec FROM membership WHERE kind = ?1 ORDER BY rowid")?;
        let rows = stmt.query_map([kind], |r| r.get::<_, Vec<u8>>(0))?;
        rows.map(|b| ciborium::from_reader(b?.as_slice()).map_err(|_| Error::Encoding)).collect()
    }

    /// Keep a device certificate. Returns false if it was already here.
    pub fn put_cert(&self, cert: &hush_core::identity::DeviceCert) -> Result<bool> {
        self.put_membership(0, &cert.hash(), cert)
    }

    /// Every certificate held, whether it counts or not (see `hush_core::membership`).
    pub fn certs(&self) -> Result<Vec<hush_core::identity::DeviceCert>> {
        self.membership(0)
    }

    pub fn put_revocation(&self, r: &hush_core::identity::Revocation) -> Result<bool> {
        self.put_membership(1, &r.hash(), r)
    }

    pub fn revocations(&self) -> Result<Vec<hush_core::identity::Revocation>> {
        self.membership(1)
    }

    // ---- clips ---------------------------------------------------------

    /// Record an announcement. Re-announcing an existing id is a no-op.
    pub fn put_clip(&self, meta: &ClipMeta) -> Result<bool> {
        let mut buf = Vec::new();
        ciborium::into_writer(meta, &mut buf).map_err(|_| Error::Encoding)?;
        let n = self.db.execute(
            "INSERT OR IGNORE INTO clips (id, created_ms, expires_ms, meta) VALUES (?1,?2,?3,?4)",
            params![&meta.id[..], meta.created_ms as i64, meta.expires_ms as i64, buf],
        )?;
        Ok(n > 0)
    }

    /// Cache fetched content after verifying it against the announced hash and size.
    pub fn set_content(&self, id: &ClipId, content: &[u8]) -> Result<()> {
        let meta = self.clip(id)?.ok_or(Error::UnknownClip)?.meta;
        let digest: [u8; 32] = Sha256::digest(content).into();
        if digest != meta.hash || content.len() as u64 != meta.size {
            return Err(Error::HashMismatch);
        }
        self.db.execute("UPDATE clips SET content = ?2 WHERE id = ?1", params![&id[..], content])?;
        Ok(())
    }

    pub fn content(&self, id: &ClipId) -> Result<Option<Vec<u8>>> {
        Ok(self
            .db
            .query_row("SELECT content FROM clips WHERE id = ?1", [&id[..]], |r| r.get(0))
            .optional()?
            .flatten())
    }

    /// A slice of the cached content, for chunked transfer. `None` if the content is not cached.
    pub fn content_range(&self, id: &ClipId, offset: u64, len: u64) -> Result<Option<(u64, Vec<u8>)>> {
        // SQLite substr on a BLOB is 1-based and byte-oriented.
        Ok(self
            .db
            .query_row(
                "SELECT length(content), substr(content, ?2, ?3) FROM clips WHERE id = ?1 AND content IS NOT NULL",
                params![&id[..], offset as i64 + 1, len as i64],
                |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, Vec<u8>>(1)?)),
            )
            .optional()?)
    }

    pub fn clip(&self, id: &ClipId) -> Result<Option<ClipRow>> {
        self.db
            .query_row(
                "SELECT meta, pinned, content IS NOT NULL FROM clips WHERE id = ?1",
                [&id[..]],
                Self::row,
            )
            .optional()?
            .transpose()
    }

    /// Newest first, excluding expired unpinned clips.
    pub fn list_clips(&self, now_ms: u64, limit: usize) -> Result<Vec<ClipRow>> {
        let mut stmt = self.db.prepare(
            "SELECT meta, pinned, content IS NOT NULL FROM clips
             WHERE pinned = 1 OR expires_ms > ?1
             ORDER BY created_ms DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![now_ms as i64, limit as i64], Self::row)?;
        rows.map(|r| r?).collect()
    }

    pub fn set_pinned(&self, id: &ClipId, pinned: bool) -> Result<()> {
        self.db.execute("UPDATE clips SET pinned = ?2 WHERE id = ?1", params![&id[..], pinned])?;
        Ok(())
    }

    /// Delete expired, unpinned clips (metadata and cached content). Returns the count.
    pub fn prune(&self, now_ms: u64) -> Result<usize> {
        self.prune_kept(now_ms, u64::MAX, 0)
    }

    /// Delete unpinned clips that expired, are older than `max_age_ms`, or are beyond the newest `max_count`
    /// (0: no limit). Pinned clips are kept and do not count. Returns the count.
    pub fn prune_kept(&self, now_ms: u64, max_age_ms: u64, max_count: u32) -> Result<usize> {
        let cutoff = now_ms.saturating_sub(max_age_ms);
        let mut n = self.db.execute(
            "DELETE FROM clips WHERE pinned = 0 AND (expires_ms <= ?1 OR created_ms <= ?2)",
            params![now_ms as i64, cutoff as i64],
        )?;
        if max_count > 0 {
            n += self.db.execute(
                "DELETE FROM clips WHERE pinned = 0 AND id NOT IN
                   (SELECT id FROM clips WHERE pinned = 0 ORDER BY created_ms DESC, id DESC LIMIT ?1)",
                [max_count as i64],
            )?;
        }
        if n > 0 {
            // Copy the deletion out of the write-ahead log, so old pages holding the content do not linger there.
            let _ = self.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        }
        Ok(n)
    }

    fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Result<ClipRow>> {
        let blob: Vec<u8> = r.get(0)?;
        let pinned: bool = r.get(1)?;
        let cached: bool = r.get(2)?;
        Ok(ciborium::from_reader::<ClipMeta, _>(blob.as_slice())
            .map(|meta| ClipRow { meta, pinned, cached })
            .map_err(|_| Error::Encoding))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hush_core::hlc::Hlc;
    use hush_core::identity::DeviceKey;
    use hush_core::oplog::{LwwMap, Op, OpKind};
    use std::collections::HashSet;

    fn meta(n: u8, created: u64, ttl: u64, content: &[u8]) -> ClipMeta {
        ClipMeta {
            id: [n; 16],
            origin: [9; 32],
            created_ms: created,
            expires_ms: created + ttl,
            mime: "text/plain".into(),
            size: content.len() as u64,
            hash: Sha256::digest(content).into(),
            snippet: None,
            name: None,
            secret: false,
            sig: Vec::new(),
        }
    }

    #[test]
    fn ops_persist_and_replay() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hush.db");
        let key = SecretKey::generate();
        let dev = DeviceKey::generate();
        let op = SignedOp::sign(
            Op { entry: [1; 16], hlc: Hlc { wall_ms: 5, counter: 0 }, device: dev.public(), kind: OpKind::Put(b"v".to_vec()) },
            &dev,
        );
        {
            let s = Store::open(&path, &key).unwrap();
            assert!(s.append_op(&op).unwrap());
            assert!(!s.append_op(&op).unwrap(), "duplicate ignored");
        }
        let s = Store::open(&path, &key).unwrap();
        let mut map = LwwMap::new();
        let trusted = HashSet::from([dev.public()]);
        for o in s.load_ops().unwrap() {
            map.apply(&o, &trusted).unwrap();
        }
        assert_eq!(map.get(&[1; 16]), Some(&b"v"[..]));
    }

    #[test]
    fn wrong_key_is_rejected_and_file_is_not_plaintext() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hush.db");
        let key = SecretKey::generate();
        let s = Store::open(&path, &key).unwrap();
        s.put_clip(&meta(1, 0, 10, b"super secret clipboard")).unwrap();
        drop(s);
        assert!(matches!(Store::open(&path, &SecretKey::generate()), Err(Error::BadKey)));
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.starts_with(b"SQLite format 3"));
    }

    #[test]
    fn content_is_hash_verified() {
        let s = Store::open_in_memory(&SecretKey::generate()).unwrap();
        s.put_clip(&meta(1, 0, 100, b"hello")).unwrap();
        assert!(!s.clip(&[1; 16]).unwrap().unwrap().cached);
        assert!(matches!(s.set_content(&[1; 16], b"HELLO"), Err(Error::HashMismatch)));
        s.set_content(&[1; 16], b"hello").unwrap();
        assert_eq!(s.content(&[1; 16]).unwrap().unwrap(), b"hello");
        assert!(s.clip(&[1; 16]).unwrap().unwrap().cached);
        assert!(matches!(s.set_content(&[7; 16], b"x"), Err(Error::UnknownClip)));
    }

    #[test]
    fn content_can_be_read_in_ranges() {
        let s = Store::open_in_memory(&SecretKey::generate()).unwrap();
        let data: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
        s.put_clip(&meta(1, 0, 100, &data)).unwrap();
        assert_eq!(s.content_range(&[1; 16], 0, 10).unwrap(), None, "not cached yet");
        s.set_content(&[1; 16], &data).unwrap();
        let (total, a) = s.content_range(&[1; 16], 0, 400).unwrap().unwrap();
        let (_, b) = s.content_range(&[1; 16], 400, 400).unwrap().unwrap();
        let (_, c) = s.content_range(&[1; 16], 800, 400).unwrap().unwrap();
        assert_eq!((total, a.len(), b.len(), c.len()), (1000, 400, 400, 200));
        assert_eq!([a, b, c].concat(), data);
        assert_eq!(s.content_range(&[1; 16], 1000, 10).unwrap().unwrap().1.len(), 0);
    }

    #[test]
    fn retention_prunes_unpinned_only() {
        let s = Store::open_in_memory(&SecretKey::generate()).unwrap();
        s.put_clip(&meta(1, 0, 100, b"old")).unwrap();
        s.put_clip(&meta(2, 0, 100, b"old pinned")).unwrap();
        s.put_clip(&meta(3, 150, 100, b"fresh")).unwrap();
        s.set_pinned(&[2; 16], true).unwrap();
        s.set_content(&[1; 16], b"old").unwrap();

        let ids = |rows: Vec<ClipRow>| rows.into_iter().map(|r| r.meta.id[0]).collect::<Vec<_>>();
        assert_eq!(ids(s.list_clips(200, 10).unwrap()), vec![3, 2]);

        assert_eq!(s.prune(200).unwrap(), 1);
        assert!(s.clip(&[1; 16]).unwrap().is_none());
        assert_eq!(s.content(&[1; 16]).unwrap(), None);
        assert!(s.clip(&[2; 16]).unwrap().is_some());
    }

    #[test]
    fn keep_limits_age_and_count_but_never_pinned() {
        let s = Store::open_in_memory(&SecretKey::generate()).unwrap();
        for n in 1..=5u8 {
            s.put_clip(&meta(n, n as u64 * 100, 10_000, b"x")).unwrap();
        }
        s.set_pinned(&[1; 16], true).unwrap();
        let ids = |rows: Vec<ClipRow>| rows.into_iter().map(|r| r.meta.id[0]).collect::<Vec<_>>();

        // At most 2 unpinned: 5 and 4 stay, the pinned 1 stays and does not count.
        assert_eq!(s.prune_kept(600, u64::MAX, 2).unwrap(), 2);
        assert_eq!(ids(s.list_clips(600, 10).unwrap()), vec![5, 4, 1]);

        // Older than 150 ms at time 600: 4 (created 400) goes, 5 (created 500) stays.
        assert_eq!(s.prune_kept(600, 150, 0).unwrap(), 1);
        assert_eq!(ids(s.list_clips(600, 10).unwrap()), vec![5, 1]);
    }

    #[test]
    fn meta_and_certs_persist() {
        use hush_core::identity::{DeviceKey, Identity};
        let s = Store::open_in_memory(&SecretKey::generate()).unwrap();
        assert_eq!(s.meta_get("name").unwrap(), None);
        s.meta_set("name", b"mac").unwrap();
        s.meta_set("name", b"mac2").unwrap();
        assert_eq!(s.meta_get("name").unwrap().unwrap(), b"mac2");

        let (id, _) = Identity::generate();
        let dev = DeviceKey::generate().public();
        let cert = hush_core::identity::issue_cert(&id, id.public(), dev, "pixel", None, 1);
        assert!(s.put_cert(&cert).unwrap());
        assert!(!s.put_cert(&cert).unwrap(), "the same record twice is kept once");
        // A second certificate for the same device (a rename) is kept beside the first: membership needs both.
        let renamed = hush_core::identity::issue_cert(&id, id.public(), dev, "pixel 2", None, 2);
        s.put_cert(&renamed).unwrap();
        assert_eq!(s.certs().unwrap(), vec![cert.clone(), renamed]);
        let r = hush_core::identity::revoke(&id, id.public(), dev, 3, vec![]);
        assert!(s.put_revocation(&r).unwrap());
        assert_eq!(s.revocations().unwrap(), vec![r]);
    }

    #[test]
    fn one_per_device_records_move_to_the_membership_table() {
        use hush_core::identity::{DeviceKey, Identity};
        let dir = tempfile::tempdir().unwrap();
        let key = SecretKey::generate();
        let (id, _) = Identity::generate();
        let cert = hush_core::identity::issue_cert(&id, id.public(), DeviceKey::generate().public(), "old", None, 1);
        {
            let s = Store::open(dir.path().join("db"), &key).unwrap();
            let mut buf = Vec::new();
            ciborium::into_writer(&cert, &mut buf).unwrap();
            s.db.execute("INSERT INTO certs (device, cert) VALUES (?1, ?2)", params![&cert.device[..], buf]).unwrap();
        }
        let s = Store::open(dir.path().join("db"), &key).unwrap();
        assert_eq!(s.certs().unwrap(), vec![cert]);
        let left: i64 = s.db.query_row("SELECT count(*) FROM certs", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn wiping_erases_entries_and_clips_but_not_membership() {
        use hush_core::identity::{DeviceKey, Identity};
        let s = Store::open_in_memory(&SecretKey::generate()).unwrap();
        let (id, _) = Identity::generate();
        let dev = DeviceKey::generate();
        s.put_cert(&hush_core::identity::issue_cert(&id, id.public(), dev.public(), "d", None, 1)).unwrap();
        let op = hush_core::oplog::SignedOp::sign(
            hush_core::oplog::Op { entry: [1; 16], hlc: hush_core::hlc::Hlc { wall_ms: 1, counter: 0 }, device: dev.public(), kind: hush_core::oplog::OpKind::Delete },
            &dev,
        );
        s.append_op(&op).unwrap();
        s.wipe_data().unwrap();
        assert!(s.load_ops().unwrap().is_empty());
        assert_eq!(s.certs().unwrap().len(), 1);
    }

    #[test]
    fn reannounce_is_idempotent() {
        let s = Store::open_in_memory(&SecretKey::generate()).unwrap();
        let m = meta(1, 0, 100, b"x");
        assert!(s.put_clip(&m).unwrap());
        assert!(!s.put_clip(&m).unwrap());
    }

    #[test]
    fn a_clip_announcement_is_bound_to_its_origin() {
        use hush_core::identity::{verify_device_sig, DeviceKey};
        let origin = DeviceKey::generate();
        let mut m = meta(1, 10, 100, b"hello");
        m.origin = origin.public();
        m.snippet = Some("hello".into());
        m.sig = origin.sign(&m.signing_bytes());
        assert!(verify_device_sig(&m.origin, &m.signing_bytes(), &m.sig).is_ok());
        // Another device naming the same origin, or a changed preview, does not verify.
        let other = DeviceKey::generate();
        let forged = ClipMeta { sig: other.sign(&m.signing_bytes()), ..m.clone() };
        assert!(verify_device_sig(&forged.origin, &forged.signing_bytes(), &forged.sig).is_err());
        let altered = ClipMeta { snippet: Some("pay here".into()), ..m.clone() };
        assert!(verify_device_sig(&altered.origin, &altered.signing_bytes(), &altered.sig).is_err());
        // The signature survives storage.
        let s = Store::open_in_memory(&hush_core::crypto::SecretKey::generate()).unwrap();
        s.put_clip(&m).unwrap();
        assert_eq!(s.clip(&m.id).unwrap().unwrap().meta.sig, m.sig);
    }
}
