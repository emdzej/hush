//! Windows: secrets encrypted with DPAPI under the signed-in user's key (M8).
//!
//! Each secret is a file in the key directory holding `MAGIC || CryptProtectData(secret)`. DPAPI's
//! key is derived from the user's logon credentials and kept by Windows, so a copied file is
//! useless on another machine or to another account, and a backup of the folder holds no keys.
//! The name is bound in as DPAPI's optional entropy, so a blob moved to another name fails.
//!
//! Older versions kept the secrets in plain files in the same folder. A plain file is read once
//! and rewritten protected (`migrate`), so an upgrade needs nothing from the user.

use crate::{KeyStore, KeyStoreError, Result};
use std::path::PathBuf;
use windows_sys::Win32::Foundation::{LocalFree, HLOCAL};
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"HUSHDP1\0";

pub struct DpapiStore {
    dir: PathBuf,
}

fn be<E: ToString>(e: E) -> KeyStoreError {
    KeyStoreError::Backend(e.to_string())
}

fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 }
}

fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    // SAFETY: DPAPI returned a LocalAlloc'd buffer of cbData bytes; copied, wiped, then freed.
    unsafe {
        let s = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let v = s.to_vec();
        s.iter_mut().for_each(|b| *b = 0);
        LocalFree(out.pbData as HLOCAL);
        v
    }
}

fn protect(name: &str, plain: &[u8]) -> Result<Vec<u8>> {
    let input = blob(plain);
    let entropy = blob(name.as_bytes());
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY: all pointers are valid for the call; `out` is filled by DPAPI.
    let ok = unsafe {
        CryptProtectData(&input, std::ptr::null(), &entropy, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
    };
    if ok == 0 {
        return Err(be(format!("CryptProtectData failed: {}", std::io::Error::last_os_error())));
    }
    Ok(take(out))
}

fn unprotect(name: &str, data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let input = blob(data);
    let entropy = blob(name.as_bytes());
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY: as in `protect`.
    let ok = unsafe {
        CryptUnprotectData(&input, std::ptr::null_mut(), &entropy, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
    };
    if ok == 0 {
        return Err(be(format!("CryptUnprotectData failed for {name}: {}", std::io::Error::last_os_error())));
    }
    Ok(Zeroizing::new(take(out)))
}

impl DpapiStore {
    pub fn new(dir: impl Into<PathBuf>) -> Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir).map_err(be)?;
        Ok(Self { dir })
    }

    fn path(&self, name: &str) -> PathBuf {
        let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
        self.dir.join(safe)
    }

    fn write(&self, name: &str, bytes: &[u8]) -> Result<()> {
        use std::io::Write;
        let path = self.path(name);
        let tmp = path.with_extension("tmp");
        let mut f = std::fs::File::create(&tmp).map_err(be)?;
        f.write_all(bytes).and_then(|_| f.sync_all()).map_err(be)?;
        drop(f);
        std::fs::rename(&tmp, &path).map_err(be)
    }
}

impl KeyStore for DpapiStore {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let raw = match std::fs::read(self.path(name)) {
            Ok(v) => Zeroizing::new(v),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(be(e)),
        };
        if let Some(sealed) = raw.strip_prefix(MAGIC.as_slice()) {
            return unprotect(name, sealed).map(Some);
        }
        // A plain file from an older version: protect it in place.
        self.put(name, &raw)?;
        Ok(Some(raw))
    }
    fn put(&self, name: &str, secret: &[u8]) -> Result<()> {
        let mut bytes = MAGIC.to_vec();
        bytes.extend(protect(name, secret)?);
        self.write(name, &bytes)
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

    #[test]
    fn dpapi_store_conforms_migrates_and_binds_the_name() {
        let dir = std::env::temp_dir().join(format!("hush-dpapi-{}", std::process::id()));
        let s = DpapiStore::new(&dir).unwrap();
        crate::conformance(&s, "profile/device-key");

        s.put("a/b", b"topsecret").unwrap();
        let raw = std::fs::read(dir.join("a_b")).unwrap();
        assert!(raw.starts_with(MAGIC));
        assert!(!raw.windows(9).any(|w| w == b"topsecret"));
        std::fs::copy(dir.join("a_b"), dir.join("c_d")).unwrap();
        assert!(s.get("c/d").is_err(), "a blob moved to another name must not open");

        // A plain file from before is read, then rewritten protected.
        std::fs::write(dir.join("old"), b"legacy-key").unwrap();
        assert_eq!(&**s.get("old").unwrap().unwrap(), b"legacy-key");
        assert!(std::fs::read(dir.join("old")).unwrap().starts_with(MAGIC));
        assert_eq!(&**s.get("old").unwrap().unwrap(), b"legacy-key");
        let _ = std::fs::remove_dir_all(dir);
    }
}
