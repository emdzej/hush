//! macOS Keychain backend. Items are generic passwords, local to this device
//! (never iCloud-synchronised), under a per-app service name.
//!
//! TODO: Secure Enclave-wrapped key with biometric access control; shared
//! access group for the iOS/macOS extensions.

use crate::{KeyStore, KeyStoreError, Result};
use security_framework::passwords::{
    delete_generic_password_options, generic_password, set_generic_password_options,
};
use security_framework::passwords_options::PasswordOptions;
use zeroize::Zeroizing;

/// errSecItemNotFound
const NOT_FOUND: i32 = -25300;

pub struct KeychainStore {
    service: String,
    /// Keychain access group, so an app and its extensions (iOS) can share the same items.
    access_group: Option<String>,
}

impl KeychainStore {
    pub fn new(service: impl Into<String>) -> Self {
        Self { service: service.into(), access_group: None }
    }

    /// Items live in `group` (must be listed in the app's `keychain-access-groups` entitlement).
    pub fn with_access_group(service: impl Into<String>, group: impl Into<String>) -> Self {
        Self { service: service.into(), access_group: Some(group.into()) }
    }

    fn options(&self, name: &str) -> PasswordOptions {
        let mut o = PasswordOptions::new_generic_password(&self.service, name);
        if let Some(g) = &self.access_group {
            o.set_access_group(g);
        }
        o
    }
}

fn backend(e: security_framework::base::Error) -> KeyStoreError {
    KeyStoreError::Backend(e.to_string())
}

impl KeyStore for KeychainStore {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        match generic_password(self.options(name)) {
            Ok(v) => Ok(Some(Zeroizing::new(v))),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(backend(e)),
        }
    }
    fn put(&self, name: &str, secret: &[u8]) -> Result<()> {
        set_generic_password_options(secret, self.options(name)).map_err(backend)
    }
    fn delete(&self, name: &str) -> Result<()> {
        match delete_generic_password_options(self.options(name)) {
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
