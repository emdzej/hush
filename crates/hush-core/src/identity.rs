//! Identity (root key), device keys, and the signed records that say who belongs to an identity.
//!
//! The identity key is derived from 32 bytes of entropy shown to the user as a 24-word recovery phrase. It is
//! used when the identity is created and when it is restored from the phrase, and is not kept on any device
//! afterwards. Devices vouch for each other instead: a device certificate is signed by the identity (the
//! first device, or one restored from the phrase) or by a device that is a member (it approved the join).
//! Removals and the identity's name are signed the same way. Which records count is decided by
//! [`crate::membership`], from all of them at once, so every device reaches the same answer.
//!
//! Records written before devices vouched for each other carry no `issuer` and were signed by the identity
//! key; they still verify, with the same bytes.

use crate::{crypto, Error, Result};
use bip39::Mnemonic;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub type PublicKey = [u8; 32];
/// A short, stable name for a signed record: what a removal lists to say which of the removed device's
/// records stay valid.
pub type StmtHash = [u8; 16];

const CERT_DOMAIN: &[u8] = b"hush/device-cert/v1";
const CERT_DOMAIN_V2: &[u8] = b"hush/device-cert/v2";
const IDENTITY_LABEL: &[u8] = b"hush/identity/ed25519/v1";
const BACKUP_LABEL: &[u8] = b"hush/backup/x25519/v1";

/// Check a device's signature over `msg` (the caller adds its own domain label to `msg`).
pub fn verify_device_sig(public: &PublicKey, msg: &[u8], sig: &[u8]) -> Result<()> {
    verify_sig(public, msg, sig)
}

pub(crate) fn verify_sig(public: &PublicKey, msg: &[u8], sig: &[u8]) -> Result<()> {
    let vk = VerifyingKey::from_bytes(public).map_err(|_| Error::BadKey)?;
    let sig = Signature::from_slice(sig).map_err(|_| Error::BadSignature)?;
    vk.verify(msg, &sig).map_err(|_| Error::BadSignature)
}

pub(crate) fn stmt_hash(signing_bytes: &[u8]) -> StmtHash {
    Sha256::digest(signing_bytes)[..16].try_into().expect("16 bytes")
}

fn cbor(v: &impl Serialize, domain: &[u8]) -> Vec<u8> {
    let mut out = domain.to_vec();
    ciborium::into_writer(v, &mut out).expect("serialising to a Vec cannot fail");
    out
}

/// Something that can sign identity records: the identity key itself, or a member device.
pub trait Issuer {
    /// `None` for the identity key (records then use their original form).
    fn issuer(&self) -> Option<PublicKey>;
    fn sign(&self, msg: &[u8]) -> Vec<u8>;
}

pub struct Identity {
    signing: SigningKey,
    /// The identity seed, from which the backup key is derived. Never stored by the engine.
    seed: Zeroizing<[u8; 32]>,
}

impl Identity {
    /// Create a new identity and its recovery phrase (show once, never store).
    pub fn generate() -> (Self, Zeroizing<String>) {
        let mut entropy = Zeroizing::new([0u8; 32]);
        OsRng.fill_bytes(entropy.as_mut());
        let phrase = Mnemonic::from_entropy(entropy.as_ref()).expect("32 bytes is valid entropy").to_string();
        (Self::from_entropy(&entropy), Zeroizing::new(phrase))
    }

    pub fn from_recovery_phrase(phrase: &str) -> Result<Self> {
        let m = Mnemonic::parse(phrase).map_err(|_| Error::BadRecoveryPhrase)?;
        let entropy: Zeroizing<[u8; 32]> =
            Zeroizing::new(m.to_entropy().as_slice().try_into().map_err(|_| Error::BadRecoveryPhrase)?);
        Ok(Self::from_entropy(&entropy))
    }

    fn from_entropy(entropy: &[u8; 32]) -> Self {
        let seed = crypto::derive(entropy, IDENTITY_LABEL);
        Self::from_seed(seed.as_bytes())
    }

    /// Rebuild from the signing seed. Only for installs from before devices vouched for each other, which
    /// kept the seed in the key store: the engine reads it once to derive the backup key, then deletes it.
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        Self { signing: SigningKey::from_bytes(seed), seed: Zeroizing::new(*seed) }
    }

    pub fn seed(&self) -> Zeroizing<[u8; 32]> {
        self.seed.clone()
    }

    pub fn public(&self) -> PublicKey {
        self.signing.verifying_key().to_bytes()
    }

    /// The key automatic backups are sealed to. Only someone with the recovery phrase can open them.
    pub fn backup_key(&self) -> BackupKey {
        BackupKey::from_secret(*crypto::derive(&self.seed[..], BACKUP_LABEL).as_bytes())
    }

    /// The signed statement of which key backups go to, for the devices to share.
    pub fn charter(&self, at_ms: u64) -> Charter {
        let mut c = Charter { identity: self.public(), backup: self.backup_key().public(), at_ms, sig: Vec::new() };
        c.sig = self.signing.sign(&c.signing_bytes()).to_bytes().to_vec();
        c
    }
}

impl Issuer for Identity {
    fn issuer(&self) -> Option<PublicKey> {
        None
    }
    fn sign(&self, msg: &[u8]) -> Vec<u8> {
        self.signing.sign(msg).to_bytes().to_vec()
    }
}

impl Issuer for DeviceKey {
    fn issuer(&self) -> Option<PublicKey> {
        Some(self.public())
    }
    fn sign(&self, msg: &[u8]) -> Vec<u8> {
        DeviceKey::sign(self, msg)
    }
}

/// Certify a device: the identity when it is created or restored, a member device when the user approves a
/// join, or the device itself to publish a new name or encryption key (which does not make it a member).
pub fn issue_cert(by: &impl Issuer, identity: PublicKey, device: PublicKey, name: &str, enc: Option<PublicKey>, issued_at_ms: u64) -> DeviceCert {
    let mut cert = DeviceCert { identity, device, name: name.to_owned(), issued_at_ms, issuer: by.issuer(), enc, sig: Vec::new() };
    cert.sig = by.sign(&cert.signing_bytes());
    cert
}

/// Remove a device. `keep` lists the removed device's records the issuer has accepted (its entries, the
/// devices it approved, the removals and names it signed): those stay valid; anything else it signs, before or
/// after, does not. A removed device cannot backdate its way back in.
pub fn revoke(by: &impl Issuer, identity: PublicKey, device: PublicKey, at_ms: u64, keep: Vec<StmtHash>) -> Revocation {
    let mut r = Revocation { identity, device, at_ms, issuer: by.issuer(), keep: Some(keep), sig: Vec::new() };
    r.sig = by.sign(&r.signing_bytes());
    r
}

pub fn sign_name(by: &impl Issuer, identity: PublicKey, name: &str, at_ms: u64) -> IdentityName {
    let mut n = IdentityName { identity, name: clean_identity_name(name), at_ms, issuer: by.issuer(), sig: Vec::new() };
    n.sig = by.sign(&n.signing_bytes());
    n
}

/// The human name of an identity ("Michał", "Family"), signed by the identity or a member device, so peers
/// can tell a genuine rename from a forged one. Newest `at_ms` wins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityName {
    pub identity: PublicKey,
    pub name: String,
    pub at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issuer: Option<PublicKey>,
    pub sig: Vec<u8>,
}

/// Longest name kept (bytes); it travels in an mDNS TXT record.
pub const MAX_IDENTITY_NAME: usize = 60;

impl IdentityName {
    fn signing_bytes(&self) -> Vec<u8> {
        match self.issuer {
            None => cbor(&(&self.identity, &self.name, self.at_ms), b"hush/identity-name/v1"),
            Some(i) => cbor(&(&self.identity, &self.name, self.at_ms, &i), b"hush/identity-name/v2"),
        }
    }

    /// The signature only; whether its signer may rename the identity is for [`crate::membership`].
    pub fn verify(&self, identity: &PublicKey) -> Result<()> {
        if &self.identity != identity {
            return Err(Error::WrongIdentity);
        }
        verify_sig(&self.signer(), &self.signing_bytes(), &self.sig)
    }

    pub fn signer(&self) -> PublicKey {
        self.issuer.unwrap_or(self.identity)
    }

    pub fn hash(&self) -> StmtHash {
        stmt_hash(&self.signing_bytes())
    }

    /// Whether `self` should replace `current` (newer, ties broken by the name so every device agrees).
    pub fn supersedes(&self, current: Option<&IdentityName>) -> bool {
        current.map_or(true, |c| (self.at_ms, &self.name) > (c.at_ms, &c.name))
    }
}

/// Trim and cut a name to `MAX_IDENTITY_NAME` bytes on a character boundary.
pub fn clean_identity_name(name: &str) -> String {
    let t = name.trim();
    let mut end = t.len().min(MAX_IDENTITY_NAME);
    while !t.is_char_boundary(end) {
        end -= 1;
    }
    t[..end].to_owned()
}

/// A signed statement that a device is no longer trusted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revocation {
    pub identity: PublicKey,
    pub device: PublicKey,
    pub at_ms: u64,
    /// The member device that removed it; `None` for the identity key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issuer: Option<PublicKey>,
    /// The removed device's records that stay valid. `None` only in removals from before this list existed:
    /// those keep what it wrote up to `at_ms`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<Vec<StmtHash>>,
    pub sig: Vec<u8>,
}

impl Revocation {
    fn signing_bytes(&self) -> Vec<u8> {
        if self.issuer.is_none() && self.keep.is_none() {
            return cbor(&(&self.identity, &self.device, self.at_ms), b"hush/revocation/v1");
        }
        cbor(&(&self.identity, &self.device, self.at_ms, &self.issuer, &self.keep), b"hush/revocation/v2")
    }

    pub fn verify(&self, identity: &PublicKey) -> Result<()> {
        if &self.identity != identity {
            return Err(Error::WrongIdentity);
        }
        verify_sig(&self.signer(), &self.signing_bytes(), &self.sig)
    }

    pub fn signer(&self) -> PublicKey {
        self.issuer.unwrap_or(self.identity)
    }

    pub fn hash(&self) -> StmtHash {
        stmt_hash(&self.signing_bytes())
    }
}

pub struct DeviceKey {
    signing: SigningKey,
}

impl DeviceKey {
    pub fn generate() -> Self {
        Self { signing: SigningKey::generate(&mut OsRng) }
    }
    pub fn from_bytes(b: &[u8; 32]) -> Self {
        Self { signing: SigningKey::from_bytes(b) }
    }
    pub fn to_bytes(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(self.signing.to_bytes())
    }
    pub fn public(&self) -> PublicKey {
        self.signing.verifying_key().to_bytes()
    }
    pub fn sign(&self, msg: &[u8]) -> Vec<u8> {
        self.signing.sign(msg).to_bytes().to_vec()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCert {
    pub identity: PublicKey,
    pub device: PublicKey,
    pub name: String,
    pub issued_at_ms: u64,
    /// The member device that vouched for it, or the device itself for a new name or key; `None` for the
    /// identity key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issuer: Option<PublicKey>,
    /// The device's X25519 key: vault keys are sealed to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enc: Option<PublicKey>,
    pub sig: Vec<u8>,
}

impl DeviceCert {
    fn signing_bytes(&self) -> Vec<u8> {
        if self.issuer.is_none() && self.enc.is_none() {
            return cbor(&(&self.identity, &self.device, &self.name, self.issued_at_ms), CERT_DOMAIN);
        }
        cbor(&(&self.identity, &self.device, &self.name, self.issued_at_ms, &self.issuer, &self.enc), CERT_DOMAIN_V2)
    }

    /// The signature only: the identity's, or the issuer's. Whether the issuer may vouch is for
    /// [`crate::membership`].
    pub fn verify(&self, identity: &PublicKey) -> Result<()> {
        if &self.identity != identity {
            return Err(Error::WrongIdentity);
        }
        verify_sig(&self.signer(), &self.signing_bytes(), &self.sig)
    }

    pub fn signer(&self) -> PublicKey {
        self.issuer.unwrap_or(self.identity)
    }

    /// Signed by the device itself: a new name or key for a device that is already a member.
    pub fn is_self_issued(&self) -> bool {
        self.issuer == Some(self.device)
    }

    pub fn hash(&self) -> StmtHash {
        stmt_hash(&self.signing_bytes())
    }
}

/// The identity's statement of which key automatic backups are sealed to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Charter {
    pub identity: PublicKey,
    pub backup: PublicKey,
    pub at_ms: u64,
    pub sig: Vec<u8>,
}

impl Charter {
    fn signing_bytes(&self) -> Vec<u8> {
        cbor(&(&self.identity, &self.backup, self.at_ms), b"hush/charter/v1")
    }

    pub fn verify(&self, identity: &PublicKey) -> Result<()> {
        if &self.identity != identity {
            return Err(Error::WrongIdentity);
        }
        verify_sig(identity, &self.signing_bytes(), &self.sig)
    }
}

/// An X25519 key pair for sealing (device encryption keys, the backup key).
pub struct BackupKey {
    secret: Zeroizing<[u8; 32]>,
}

pub type EncKey = BackupKey;

impl BackupKey {
    pub fn generate() -> Self {
        let mut s = [0u8; 32];
        OsRng.fill_bytes(&mut s);
        Self { secret: Zeroizing::new(s) }
    }
    pub fn from_secret(s: [u8; 32]) -> Self {
        Self { secret: Zeroizing::new(s) }
    }
    pub fn secret(&self) -> Zeroizing<[u8; 32]> {
        self.secret.clone()
    }
    pub fn public(&self) -> PublicKey {
        crypto::x25519_public(&self.secret)
    }
    /// Open something sealed to this key with [`crypto::seal_to`].
    pub fn open(&self, label: &[u8], blob: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        crypto::open_sealed(&self.secret, label, blob)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_phrase_rebuilds_same_identity_and_backup_key() {
        let (id, phrase) = Identity::generate();
        assert_eq!(phrase.split_whitespace().count(), 24);
        let again = Identity::from_recovery_phrase(&phrase).unwrap();
        assert_eq!(id.public(), again.public());
        assert_eq!(id.backup_key().public(), again.backup_key().public());
        assert_eq!(Identity::from_seed(&id.seed()).backup_key().public(), id.backup_key().public(), "derivable from the seed too");
    }

    #[test]
    fn identity_name_is_signed_and_newest_wins() {
        let (id, _) = Identity::generate();
        let (other, _) = Identity::generate();
        let a = sign_name(&id, id.public(), "  Michał  ", 10);
        assert_eq!(a.name, "Michał");
        a.verify(&id.public()).unwrap();
        assert!(a.verify(&other.public()).is_err());
        let mut forged = a.clone();
        forged.name = "Mallory".into();
        assert!(forged.verify(&id.public()).is_err());
        let b = sign_name(&id, id.public(), "Family", 11);
        assert!(b.supersedes(Some(&a)) && !a.supersedes(Some(&b)) && a.supersedes(None));
        assert!(clean_identity_name(&"ł".repeat(40)).len() <= MAX_IDENTITY_NAME);
        // A device may sign a name too; the signature is its own.
        let dev = DeviceKey::generate();
        let c = sign_name(&dev, id.public(), "Home", 12);
        c.verify(&id.public()).unwrap();
        assert_eq!(c.signer(), dev.public());
    }

    #[test]
    fn bad_phrase_rejected() {
        assert!(Identity::from_recovery_phrase("not a real phrase").is_err());
    }

    #[test]
    fn certs_verify_against_their_signer() {
        let (id, _) = Identity::generate();
        let (other, _) = Identity::generate();
        let dev = DeviceKey::generate();
        let cert = issue_cert(&id, id.public(), dev.public(), "MacBook", None, 1);
        assert!(cert.verify(&id.public()).is_ok());
        assert_eq!(cert.verify(&other.public()), Err(Error::WrongIdentity));
        // Vouched for by a device: its signature, bound to the identity.
        let phone = DeviceKey::generate();
        let enc = BackupKey::generate().public();
        let v = issue_cert(&dev, id.public(), phone.public(), "Phone", Some(enc), 2);
        assert!(v.verify(&id.public()).is_ok());
        assert_eq!(v.signer(), dev.public());
        let mut swapped = v.clone();
        swapped.issuer = Some(DeviceKey::generate().public());
        assert_eq!(swapped.verify(&id.public()), Err(Error::BadSignature));
        let mut re_keyed = v.clone();
        re_keyed.enc = Some(BackupKey::generate().public());
        assert_eq!(re_keyed.verify(&id.public()), Err(Error::BadSignature));
    }

    #[test]
    fn revocations_verify_and_bind_their_keep_list() {
        let (id, _) = Identity::generate();
        let dev = DeviceKey::generate();
        let target = DeviceKey::generate().public();
        let r = revoke(&dev, id.public(), target, 5, vec![[1; 16]]);
        assert!(r.verify(&id.public()).is_ok());
        let mut grown = r.clone();
        grown.keep = Some(vec![[1; 16], [2; 16]]);
        assert_eq!(grown.verify(&id.public()), Err(Error::BadSignature));
        let mut forged = r.clone();
        forged.device = DeviceKey::generate().public();
        assert_eq!(forged.verify(&id.public()), Err(Error::BadSignature));
    }

    #[test]
    fn records_from_before_issuers_still_verify() {
        // The v1 forms: identity-signed, no issuer, no key, no keep list.
        let (id, _) = Identity::generate();
        let dev = DeviceKey::generate().public();
        let c = issue_cert(&id, id.public(), dev, "Old", None, 1);
        assert!(c.issuer.is_none() && c.enc.is_none());
        let mut bytes = Vec::new();
        ciborium::into_writer(&c, &mut bytes).unwrap();
        let back: DeviceCert = ciborium::from_reader(bytes.as_slice()).unwrap();
        assert!(back.verify(&id.public()).is_ok());
        let mut r = Revocation { identity: id.public(), device: dev, at_ms: 3, issuer: None, keep: None, sig: Vec::new() };
        r.sig = Issuer::sign(&id, &r.signing_bytes());
        assert!(r.verify(&id.public()).is_ok());
    }

    #[test]
    fn the_charter_names_the_backup_key() {
        let (id, _) = Identity::generate();
        let c = id.charter(1);
        c.verify(&id.public()).unwrap();
        assert_eq!(c.backup, id.backup_key().public());
        let mut forged = c.clone();
        forged.backup = BackupKey::generate().public();
        assert!(forged.verify(&id.public()).is_err());
    }
}
