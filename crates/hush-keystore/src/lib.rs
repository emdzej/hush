//! Abstraction over the OS secure store (Keychain, DPAPI, Secret Service, Keystore).
//!
//! The store holds small secrets only: device key, database key, wrapped vault
//! key. Bulk data lives in the encrypted database. Each platform provides an
//! implementation; `MemoryKeyStore` is for tests.

use std::collections::HashMap;
use std::sync::Mutex;
use zeroize::Zeroizing;

#[cfg(target_os = "macos")]
pub mod macos;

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
}
