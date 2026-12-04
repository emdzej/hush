//! macOS Keychain backend. Items are generic passwords, local to this device
//! (never iCloud-synchronised), under a per-app service name.
//!
//! TODO: Secure Enclave-wrapped key with biometric access control; shared
//! access group for the iOS/macOS extensions.

use crate::{KeyStore, KeyStoreError, Result};
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
use zeroize::Zeroizing;

/// errSecItemNotFound
const NOT_FOUND: i32 = -25300;

pub struct KeychainStore {
    service: String,
}

impl KeychainStore {
    pub fn new(service: impl Into<String>) -> Self {
        Self { service: service.into() }
    }
}

fn backend(e: security_framework::base::Error) -> KeyStoreError {
    KeyStoreError::Backend(e.to_string())
}

impl KeyStore for KeychainStore {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        match get_generic_password(&self.service, name) {
            Ok(v) => Ok(Some(Zeroizing::new(v))),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(backend(e)),
        }
    }
    fn put(&self, name: &str, secret: &[u8]) -> Result<()> {
        set_generic_password(&self.service, name, secret).map_err(backend)
    }
    fn delete(&self, name: &str) -> Result<()> {
        match delete_generic_password(&self.service, name) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == NOT_FOUND => Ok(()),
            Err(e) => Err(backend(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Touches the real login keychain; run explicitly with `--ignored`.
    #[test]
    #[ignore]
    fn keychain_conforms() {
        let s = KeychainStore::new("app.hush.test");
        crate::conformance(&s, "conformance-key");
    }
}
