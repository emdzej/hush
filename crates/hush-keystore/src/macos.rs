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

/// On iOS, new items are stored as "this device only, after first unlock" (M9): they are left out of backups that
/// can be restored onto another device. They are kept under a new account name (`v2/NAME`) so items written before
/// this, which have no such class, are found, copied over and only then deleted. macOS uses the login keychain,
/// whose items do not move to other devices; there the names are unchanged.
#[cfg(target_os = "ios")]
const PREFIX: &str = "v2/";
#[cfg(not(target_os = "ios"))]
const PREFIX: &str = "";

impl KeychainStore {
    fn read(&self, account: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        match generic_password(self.options(account)) {
            Ok(v) => Ok(Some(Zeroizing::new(v))),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(backend(e)),
        }
    }

    fn remove(&self, account: &str) -> Result<()> {
        match delete_generic_password_options(self.options(account)) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == NOT_FOUND => Ok(()),
            Err(e) => Err(backend(e)),
        }
    }

    /// Add a new item with the device-only class, or replace the data of one that exists (its class stays).
    fn write(&self, account: &str, secret: &[u8]) -> Result<()> {
        if self.read(account)?.is_some() {
            return set_generic_password_options(secret, self.options(account)).map_err(backend);
        }
        #[allow(unused_mut)]
        let mut o = self.options(account);
        #[cfg(target_os = "ios")]
        {
            use security_framework::access_control::{ProtectionMode, SecAccessControl};
            let ac = SecAccessControl::create_with_protection(Some(ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly), 0).map_err(backend)?;
            o.set_access_control(ac);
        }
        set_generic_password_options(secret, o).map_err(backend)
    }
}

impl KeyStore for KeychainStore {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let account = format!("{PREFIX}{name}");
        if let Some(v) = self.read(&account)? {
            return Ok(Some(v));
        }
        if PREFIX.is_empty() {
            return Ok(None);
        }
        // An item from before the device-only class: copy it, check the copy, then remove the original.
        let Some(v) = self.read(name)? else { return Ok(None) };
        if self.write(&account, &v).is_ok() && self.read(&account)?.is_some_and(|c| c[..] == v[..]) {
            let _ = self.remove(name);
        }
        Ok(Some(v))
    }
    fn put(&self, name: &str, secret: &[u8]) -> Result<()> {
        self.write(&format!("{PREFIX}{name}"), secret)?;
        if !PREFIX.is_empty() {
            let _ = self.remove(name);
        }
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<()> {
        self.remove(&format!("{PREFIX}{name}"))?;
        if !PREFIX.is_empty() {
            self.remove(name)?;
        }
        Ok(())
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
