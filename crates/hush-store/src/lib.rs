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
CREATE INDEX IF NOT EXISTS clips_created ON clips (created_ms DESC);
";

impl Store {
    pub fn open(path: impl AsRef<Path>, key: &SecretKey) -> Result<Self> {
        let db = Connection::open(path)?;
        Self::init(db, key)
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
        db.execute_batch(SCHEMA)?;
        Ok(Self { db })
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

    pub fn put_cert(&self, cert: &hush_core::identity::DeviceCert) -> Result<()> {
        let mut buf = Vec::new();
        ciborium::into_writer(cert, &mut buf).map_err(|_| Error::Encoding)?;
        self.db.execute(
            "INSERT INTO certs (device, cert) VALUES (?1, ?2) ON CONFLICT(device) DO UPDATE SET cert = ?2",
            params![&cert.device[..], buf],
        )?;
        Ok(())
    }

    pub fn remove_cert(&self, device: &[u8; 32]) -> Result<()> {
        self.db.execute("DELETE FROM certs WHERE device = ?1", [&device[..]])?;
        Ok(())
    }

    pub fn certs(&self) -> Result<Vec<hush_core::identity::DeviceCert>> {
        let mut stmt = self.db.prepare("SELECT cert FROM certs ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| r.get::<_, Vec<u8>>(0))?;
        rows.map(|b| ciborium::from_reader(b?.as_slice()).map_err(|_| Error::Encoding)).collect()
    }

    pub fn put_revocation(&self, r: &hush_core::identity::Revocation) -> Result<()> {
        let mut buf = Vec::new();
        ciborium::into_writer(r, &mut buf).map_err(|_| Error::Encoding)?;
        self.db.execute(
            "INSERT INTO revoked (device, rec) VALUES (?1, ?2) ON CONFLICT(device) DO UPDATE SET rec = ?2",
            params![&r.device[..], buf],
        )?;
        Ok(())
    }

    pub fn revocations(&self) -> Result<Vec<hush_core::identity::Revocation>> {
        let mut stmt = self.db.prepare("SELECT rec FROM revoked ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| r.get::<_, Vec<u8>>(0))?;
        rows.map(|b| ciborium::from_reader(b?.as_slice()).map_err(|_| Error::Encoding)).collect()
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
        Ok(self.db.execute(
            "DELETE FROM clips WHERE pinned = 0 AND expires_ms <= ?1",
            [now_ms as i64],
        )?)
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
    fn meta_and_certs_persist() {
        use hush_core::identity::{DeviceKey, Identity};
        let s = Store::open_in_memory(&SecretKey::generate()).unwrap();
        assert_eq!(s.meta_get("name").unwrap(), None);
        s.meta_set("name", b"mac").unwrap();
        s.meta_set("name", b"mac2").unwrap();
        assert_eq!(s.meta_get("name").unwrap().unwrap(), b"mac2");

        let (id, _) = Identity::generate();
        let cert = id.issue_cert(DeviceKey::generate().public(), "pixel", 1);
        s.put_cert(&cert).unwrap();
        s.put_cert(&cert).unwrap();
        assert_eq!(s.certs().unwrap(), vec![cert.clone()]);
        s.remove_cert(&cert.device).unwrap();
        assert!(s.certs().unwrap().is_empty());
    }

    #[test]
    fn reannounce_is_idempotent() {
        let s = Store::open_in_memory(&SecretKey::generate()).unwrap();
        let m = meta(1, 0, 100, b"x");
        assert!(s.put_clip(&m).unwrap());
        assert!(!s.put_clip(&m).unwrap());
    }
}
