//! Abstraction over the OS secure store (Keychain, DPAPI, Secret Service, Keystore).
//!
//! The store holds small secrets only: device key, database key, wrapped vault
//! key. Bulk data lives in the encrypted database. Each platform provides an
//! implementation; `MemoryKeyStore` is for tests.

use std::collections::HashMap;
use std::sync::Mutex;
use zeroize::Zeroizing;

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub mod macos;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(windows)]
pub mod windows;

pub mod wrapped;
pub use wrapped::{SecretWrapper, WrappedKeyStore};

#[derive(Debug, thiserror::Error)]
pub enum KeyStoreError {
    #[error("key store backend error: {0}")]
    Backend(String),
}

pub type Result<T> = std::result::Result<T, KeyStoreError>;

/// A named-secret store. Names are namespaced by the implementation.
pub trait KeyStore: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>>;
    fn put(&self, name: &str, secret: &[u8]) -> Result<()>;
    /// Deleting a missing name is not an error.
    fn delete(&self, name: &str) -> Result<()>;
}

#[derive(Default)]
pub struct MemoryKeyStore {
    inner: Mutex<HashMap<String, Vec<u8>>>,
}

impl MemoryKeyStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl KeyStore for MemoryKeyStore {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        Ok(self.inner.lock().unwrap().get(name).map(|v| Zeroizing::new(v.clone())))
    }
    fn put(&self, name: &str, secret: &[u8]) -> Result<()> {
        self.inner.lock().unwrap().insert(name.to_owned(), secret.to_vec());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<()> {
        self.inner.lock().unwrap().remove(name);
        Ok(())
    }
}

/// Plain files, owner-only (0600) on Unix. This is a *fallback* for platforms without a native
/// backend yet (on Linux it is used when no Secret Service is running; Windows uses DPAPI, `windows::DpapiStore`); it protects against
/// other users but not against malware running as you.
pub struct FileKeyStore {
    dir: std::path::PathBuf,
}

impl FileKeyStore {
    pub fn new(dir: impl Into<std::path::PathBuf>) -> Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir).map_err(|e| KeyStoreError::Backend(e.to_string()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
        Ok(Self { dir })
    }

    fn path(&self, name: &str) -> std::path::PathBuf {
        // Names are namespaced like "profile/key"; keep the file name flat and safe.
        let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
        self.dir.join(safe)
    }
}

impl KeyStore for FileKeyStore {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        match std::fs::read(self.path(name)) {
            Ok(v) => Ok(Some(Zeroizing::new(v))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(KeyStoreError::Backend(e.to_string())),
        }
    }
    fn put(&self, name: &str, secret: &[u8]) -> Result<()> {
        use std::io::Write;
        let path = self.path(name);
        let tmp = path.with_extension("tmp");
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp).map_err(|e| KeyStoreError::Backend(e.to_string()))?;
        f.write_all(secret).and_then(|_| f.sync_all()).map_err(|e| KeyStoreError::Backend(e.to_string()))?;
        std::fs::rename(&tmp, &path).map_err(|e| KeyStoreError::Backend(e.to_string()))
    }
    fn delete(&self, name: &str) -> Result<()> {
        match std::fs::remove_file(self.path(name)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(KeyStoreError::Backend(e.to_string())),
        }
    }
}

/// Shared conformance checks every implementation must pass.
pub fn conformance(store: &dyn KeyStore, name: &str) {
    assert!(store.get(name).unwrap().is_none());
    store.put(name, b"one").unwrap();
    assert_eq!(&**store.get(name).unwrap().unwrap(), b"one");
    store.put(name, b"two").unwrap(); // overwrite
    assert_eq!(&**store.get(name).unwrap().unwrap(), b"two");
    store.delete(name).unwrap();
    assert!(store.get(name).unwrap().is_none());
    store.delete(name).unwrap(); // idempotent
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_conforms() {
        conformance(&MemoryKeyStore::new(), "k");
    }

    #[test]
    fn file_store_conforms_and_is_private() {
        let dir = std::env::temp_dir().join(format!("hush-ks-{}", std::process::id()));
        let s = FileKeyStore::new(&dir).unwrap();
        conformance(&s, "profile/device-key");
        s.put("a/b", b"x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("a_b")).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "secret files must be owner-only");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
