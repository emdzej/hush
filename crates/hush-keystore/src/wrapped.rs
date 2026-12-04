//! A key store whose secrets are encrypted by a platform-held, non-exportable wrapping key.
//!
//! Used on Android: the wrapping key is an AES-256-GCM key inside the Android Keystore (hardware
//! backed where the device has a TEE or StrongBox) and never leaves it. Each secret is wrapped by
//! that key and the wrapped blob is written to an app-private file. The `KeyStore` trait is unchanged.
//!
//! What is stored where:
//! * Android Keystore: the wrapping key only.
//! * `<dir>/<name>`: `wrap(name, secret)`, an authenticated ciphertext. The name is bound in as
//!   associated data, so a blob moved to another name fails to unwrap.

use crate::{KeyStore, KeyStoreError, Result};
use std::sync::Arc;
use zeroize::Zeroizing;

/// Encrypts and decrypts small secrets under a key the platform keeps. Implementations must be
/// authenticated (e.g. AES-GCM) and bind `name` as associated data.
pub trait SecretWrapper: Send + Sync {
    fn wrap(&self, name: &str, plain: &[u8]) -> std::result::Result<Vec<u8>, String>;
    fn unwrap(&self, name: &str, wrapped: &[u8]) -> std::result::Result<Vec<u8>, String>;
}

pub struct WrappedKeyStore {
    dir: std::path::PathBuf,
    wrapper: Arc<dyn SecretWrapper>,
}

impl WrappedKeyStore {
    pub fn new(dir: impl Into<std::path::PathBuf>, wrapper: Arc<dyn SecretWrapper>) -> Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir).map_err(|e| KeyStoreError::Backend(e.to_string()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
        Ok(Self { dir, wrapper })
    }

    fn path(&self, name: &str) -> std::path::PathBuf {
        let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
        self.dir.join(safe)
    }
}

fn be<E: ToString>(e: E) -> KeyStoreError {
    KeyStoreError::Backend(e.to_string())
}

impl KeyStore for WrappedKeyStore {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        match std::fs::read(self.path(name)) {
            Ok(blob) => Ok(Some(Zeroizing::new(self.wrapper.unwrap(name, &blob).map_err(be)?))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(be(e)),
        }
    }
    fn put(&self, name: &str, secret: &[u8]) -> Result<()> {
        use std::io::Write;
        let blob = self.wrapper.wrap(name, secret).map_err(be)?;
        let path = self.path(name);
        let tmp = path.with_extension("tmp");
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp).map_err(be)?;
        f.write_all(&blob).and_then(|_| f.sync_all()).map_err(be)?;
        std::fs::rename(&tmp, &path).map_err(be)
    }
    fn delete(&self, name: &str) -> Result<()> {
        match std::fs::remove_file(self.path(name)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(be(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Test wrapper: XOR with a fixed pad plus the name as a tag. NOT secure; shape only.
    struct Fake;
    impl SecretWrapper for Fake {
        fn wrap(&self, name: &str, plain: &[u8]) -> std::result::Result<Vec<u8>, String> {
            let mut v = name.as_bytes().to_vec();
            v.push(0);
            v.extend(plain.iter().map(|b| b ^ 0x5a));
            Ok(v)
        }
        fn unwrap(&self, name: &str, w: &[u8]) -> std::result::Result<Vec<u8>, String> {
            let tag = name.as_bytes();
            if w.len() <= tag.len() || &w[..tag.len()] != tag || w[tag.len()] != 0 {
                return Err("name mismatch".into());
            }
            Ok(w[tag.len() + 1..].iter().map(|b| b ^ 0x5a).collect())
        }
    }

    #[test]
    fn wrapped_store_conforms_and_does_not_store_plaintext() {
        let dir = std::env::temp_dir().join(format!("hush-wks-{}", std::process::id()));
        let s = WrappedKeyStore::new(&dir, Arc::new(Fake)).unwrap();
        crate::conformance(&s, "profile/device-key");
        s.put("a/b", b"topsecret").unwrap();
        let raw = std::fs::read(dir.join("a_b")).unwrap();
        assert_ne!(raw, b"topsecret");
        assert!(!raw.windows(9).any(|w| w == b"topsecret"));
        // a blob moved to another name must not unwrap
        std::fs::copy(dir.join("a_b"), dir.join("c_d")).unwrap();
        assert!(s.get("c/d").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
