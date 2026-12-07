//! Symmetric primitives: XChaCha20-Poly1305 sealing and HKDF derivation.

use crate::{Error, Result};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    AeadCore, XChaCha20Poly1305, XNonce,
};
use hkdf::Hkdf;
use rand_core::OsRng;
use sha2::Sha256;
use zeroize::{Zeroize, ZeroizeOnDrop};

pub const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;

/// 256-bit symmetric key, wiped on drop.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct SecretKey([u8; KEY_LEN]);

impl SecretKey {
    pub fn generate() -> Self {
        let mut k = [0u8; KEY_LEN];
        rand_core::RngCore::fill_bytes(&mut OsRng, &mut k);
        Self(k)
    }
    pub fn from_bytes(b: [u8; KEY_LEN]) -> Self {
        Self(b)
    }
    pub fn as_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }
}

impl std::fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretKey(..)")
    }
}

/// Encrypt `plaintext`. Output is `nonce || ciphertext`. `aad` is authenticated, not stored.
pub fn seal(key: &SecretKey, aad: &[u8], plaintext: &[u8]) -> Vec<u8> {
    let cipher = XChaCha20Poly1305::new(key.as_bytes().into());
    let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
    let ct = cipher
        .encrypt(&nonce, Payload { msg: plaintext, aad })
        .expect("encryption cannot fail for in-memory buffers");
    let mut out = Vec::with_capacity(NONCE_LEN + ct.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    out
}

pub fn open(key: &SecretKey, aad: &[u8], blob: &[u8]) -> Result<Vec<u8>> {
    if blob.len() < NONCE_LEN {
        return Err(Error::Truncated);
    }
    let (nonce, ct) = blob.split_at(NONCE_LEN);
    XChaCha20Poly1305::new(key.as_bytes().into())
        .decrypt(XNonce::from_slice(nonce), Payload { msg: ct, aad })
        .map_err(|_| Error::Decrypt)
}

/// HKDF-SHA256 with `info` as the domain-separation label.
pub fn derive(ikm: &[u8], info: &[u8]) -> SecretKey {
    let mut out = [0u8; KEY_LEN];
    Hkdf::<Sha256>::new(None, ikm)
        .expand(info, &mut out)
        .expect("32 bytes is a valid HKDF output length");
    SecretKey(out)
}

/// The X25519 public key for a 32-byte secret.
pub fn x25519_public(secret: &[u8; 32]) -> [u8; 32] {
    curve25519_dalek::MontgomeryPoint::mul_base_clamped(*secret).to_bytes()
}

fn seal_key(shared: &[u8; 32], eph: &[u8; 32], recipient: &[u8; 32]) -> Result<SecretKey> {
    // An all-zero shared secret means a low-order point was given as the recipient: refuse it.
    if shared.iter().all(|b| *b == 0) {
        return Err(Error::BadKey);
    }
    let mut ikm = Vec::with_capacity(96);
    ikm.extend_from_slice(shared);
    ikm.extend_from_slice(eph);
    ikm.extend_from_slice(recipient);
    let k = derive(&ikm, b"hush/seal/x25519/v1");
    ikm.zeroize();
    Ok(k)
}

/// Seal `plaintext` so only the holder of the X25519 secret for `recipient` can open it (an ephemeral key
/// agreement, then XChaCha20-Poly1305). Output: `ephemeral public key (32) || sealed`.
pub fn seal_to(recipient: &[u8; 32], label: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
    let mut eph_secret = [0u8; 32];
    rand_core::RngCore::fill_bytes(&mut OsRng, &mut eph_secret);
    let eph = x25519_public(&eph_secret);
    let shared = curve25519_dalek::MontgomeryPoint(*recipient).mul_clamped(eph_secret).to_bytes();
    eph_secret.zeroize();
    let key = seal_key(&shared, &eph, recipient)?;
    let mut out = eph.to_vec();
    out.extend(seal(&key, label, plaintext));
    Ok(out)
}

pub fn open_sealed(secret: &[u8; 32], label: &[u8], blob: &[u8]) -> Result<zeroize::Zeroizing<Vec<u8>>> {
    if blob.len() < 32 {
        return Err(Error::Truncated);
    }
    let eph: [u8; 32] = blob[..32].try_into().expect("32 bytes");
    let shared = curve25519_dalek::MontgomeryPoint(eph).mul_clamped(*secret).to_bytes();
    let key = seal_key(&shared, &eph, &x25519_public(secret))?;
    Ok(zeroize::Zeroizing::new(open(&key, label, &blob[32..])?))
}

/// Wrap `inner` under `wrapping` (e.g. the vault key under a device key).
pub fn wrap_key(wrapping: &SecretKey, label: &[u8], inner: &SecretKey) -> Vec<u8> {
    seal(wrapping, label, inner.as_bytes())
}

pub fn unwrap_key(wrapping: &SecretKey, label: &[u8], blob: &[u8]) -> Result<SecretKey> {
    let mut pt = open(wrapping, label, blob)?;
    let arr: [u8; KEY_LEN] = pt.as_slice().try_into().map_err(|_| Error::BadKey)?;
    pt.zeroize();
    Ok(SecretKey(arr))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_aad_binding() {
        let k = SecretKey::generate();
        let blob = seal(&k, b"ctx", b"hello");
        assert_eq!(open(&k, b"ctx", &blob).unwrap(), b"hello");
        assert_eq!(open(&k, b"other", &blob), Err(Error::Decrypt));
        assert_eq!(open(&SecretKey::generate(), b"ctx", &blob), Err(Error::Decrypt));
    }

    #[test]
    fn tamper_and_truncation_rejected() {
        let k = SecretKey::generate();
        let mut blob = seal(&k, b"", b"hello");
        *blob.last_mut().unwrap() ^= 1;
        assert_eq!(open(&k, b"", &blob), Err(Error::Decrypt));
        assert_eq!(open(&k, b"", &blob[..10]), Err(Error::Truncated));
    }

    #[test]
    fn nonces_are_unique() {
        let k = SecretKey::generate();
        assert_ne!(seal(&k, b"", b"x"), seal(&k, b"", b"x"));
    }

    #[test]
    fn wrap_roundtrip() {
        let (a, b) = (SecretKey::generate(), SecretKey::generate());
        let w = wrap_key(&a, b"vault", &b);
        assert_eq!(unwrap_key(&a, b"vault", &w).unwrap().as_bytes(), b.as_bytes());
        assert!(unwrap_key(&a, b"nope", &w).is_err());
    }

    #[test]
    fn sealed_boxes_open_only_for_their_recipient_and_label() {
        let mut a = [0u8; 32];
        rand_core::RngCore::fill_bytes(&mut OsRng, &mut a);
        let mut b = [0u8; 32];
        rand_core::RngCore::fill_bytes(&mut OsRng, &mut b);
        let blob = seal_to(&x25519_public(&a), b"vault key 3", b"k").unwrap();
        assert_eq!(&open_sealed(&a, b"vault key 3", &blob).unwrap()[..], b"k");
        assert!(open_sealed(&a, b"vault key 4", &blob).is_err(), "bound to its label");
        assert!(open_sealed(&b, b"vault key 3", &blob).is_err(), "only the recipient opens it");
        assert!(seal_to(&[0u8; 32], b"x", b"k").is_err(), "a low-order recipient is refused");
        assert_ne!(seal_to(&x25519_public(&a), b"x", b"k").unwrap(), seal_to(&x25519_public(&a), b"x", b"k").unwrap());
    }

    #[test]
    fn derive_is_domain_separated() {
        let a = derive(b"ikm", b"a");
        assert_eq!(a.as_bytes(), derive(b"ikm", b"a").as_bytes());
        assert_ne!(a.as_bytes(), derive(b"ikm", b"b").as_bytes());
    }
}
