//! Identity (root key), device keys and device certificates.
//!
//! The identity key is derived from 32 bytes of entropy shown to the user as a
//! 24-word recovery phrase, so it can be rebuilt on a new device.

use crate::{crypto, Error, Result};
use bip39::Mnemonic;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

pub type PublicKey = [u8; 32];

const CERT_DOMAIN: &[u8] = b"hush/device-cert/v1";
const IDENTITY_LABEL: &[u8] = b"hush/identity/ed25519/v1";

pub(crate) fn verify_sig(public: &PublicKey, msg: &[u8], sig: &[u8]) -> Result<()> {
    let vk = VerifyingKey::from_bytes(public).map_err(|_| Error::BadKey)?;
    let sig = Signature::from_slice(sig).map_err(|_| Error::BadSignature)?;
    vk.verify(msg, &sig).map_err(|_| Error::BadSignature)
}

/// The 24 words for 32 bytes of recovery entropy.
pub fn phrase_from_entropy(entropy: &[u8; 32]) -> Zeroizing<String> {
    Zeroizing::new(Mnemonic::from_entropy(entropy).expect("32 bytes is valid entropy").to_string())
}

/// The recovery entropy behind a phrase (checks the word list and checksum).
pub fn entropy_from_phrase(phrase: &str) -> Result<Zeroizing<[u8; 32]>> {
    let m = Mnemonic::parse(phrase).map_err(|_| Error::BadRecoveryPhrase)?;
    Ok(Zeroizing::new(m.to_entropy().as_slice().try_into().map_err(|_| Error::BadRecoveryPhrase)?))
}

pub struct Identity {
    signing: SigningKey,
}

impl Identity {
    /// Create a new identity and its recovery phrase.
    pub fn generate() -> (Self, Zeroizing<String>) {
        let (id, entropy) = Self::generate_with_entropy();
        (id, phrase_from_entropy(&entropy))
    }

    /// Create a new identity and return the entropy behind its recovery phrase, so a device
    /// can keep it in the OS key store and show the phrase again later.
    pub fn generate_with_entropy() -> (Self, Zeroizing<[u8; 32]>) {
        let mut entropy = Zeroizing::new([0u8; 32]);
        OsRng.fill_bytes(entropy.as_mut());
        (Self::from_entropy(&entropy), entropy)
    }

    pub fn from_recovery_phrase(phrase: &str) -> Result<Self> {
        let e = entropy_from_phrase(phrase)?;
        Ok(Self::from_entropy(&e))
    }

    pub fn from_entropy(entropy: &[u8; 32]) -> Self {
        let seed = crypto::derive(entropy, IDENTITY_LABEL);
        Self { signing: SigningKey::from_bytes(seed.as_bytes()) }
    }

    /// Rebuild from the signing seed. Every trusted device holds this so any of them
    /// can approve a new device; it is stored only in the OS key store.
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        Self { signing: SigningKey::from_bytes(seed) }
    }

    pub fn seed(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(self.signing.to_bytes())
    }

    pub fn public(&self) -> PublicKey {
        self.signing.verifying_key().to_bytes()
    }

    /// Sign a revocation: peers that see it stop trusting `device`.
    pub fn revoke(&self, device: PublicKey, at_ms: u64) -> Revocation {
        let mut r = Revocation { identity: self.public(), device, at_ms, sig: Vec::new() };
        r.sig = self.signing.sign(&r.signing_bytes()).to_bytes().to_vec();
        r
    }

    /// Certify a device. Called on an already-trusted device after the user approves a join.
    pub fn issue_cert(&self, device: PublicKey, name: &str, issued_at_ms: u64) -> DeviceCert {
        let mut cert = DeviceCert {
            identity: self.public(),
            device,
            name: name.to_owned(),
            issued_at_ms,
            sig: Vec::new(),
        };
        cert.sig = self.signing.sign(&cert.signing_bytes()).to_bytes().to_vec();
        cert
    }
}

/// Identity-signed statement that a device is no longer trusted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revocation {
    pub identity: PublicKey,
    pub device: PublicKey,
    pub at_ms: u64,
    pub sig: Vec<u8>,
}

impl Revocation {
    fn signing_bytes(&self) -> Vec<u8> {
        let mut out = b"hush/revocation/v1".to_vec();
        ciborium::into_writer(&(&self.identity, &self.device, self.at_ms), &mut out).expect("serialising to a Vec cannot fail");
        out
    }

    pub fn verify(&self, identity: &PublicKey) -> Result<()> {
        if &self.identity != identity {
            return Err(Error::WrongIdentity);
        }
        verify_sig(identity, &self.signing_bytes(), &self.sig)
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
    pub sig: Vec<u8>,
}

impl DeviceCert {
    fn signing_bytes(&self) -> Vec<u8> {
        let mut out = CERT_DOMAIN.to_vec();
        ciborium::into_writer(
            &(&self.identity, &self.device, &self.name, self.issued_at_ms),
            &mut out,
        )
        .expect("serialising to a Vec cannot fail");
        out
    }

    /// Verify the cert was signed by `identity`; that is the only root of trust.
    pub fn verify(&self, identity: &PublicKey) -> Result<()> {
        if &self.identity != identity {
            return Err(Error::WrongIdentity);
        }
        verify_sig(identity, &self.signing_bytes(), &self.sig)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_phrase_rebuilds_same_identity() {
        let (id, phrase) = Identity::generate();
        assert_eq!(phrase.split_whitespace().count(), 24);
        let again = Identity::from_recovery_phrase(&phrase).unwrap();
        assert_eq!(id.public(), again.public());
    }

    #[test]
    fn seed_roundtrip_keeps_identity() {
        let (id, _) = Identity::generate();
        assert_eq!(Identity::from_seed(&id.seed()).public(), id.public());
    }

    #[test]
    fn phrase_round_trips_through_entropy() {
        let (id, entropy) = Identity::generate_with_entropy();
        let phrase = phrase_from_entropy(&entropy);
        assert_eq!(*entropy_from_phrase(&phrase).unwrap(), *entropy);
        assert_eq!(Identity::from_recovery_phrase(&phrase).unwrap().public(), id.public());
    }

    #[test]
    fn bad_phrase_rejected() {
        assert!(Identity::from_recovery_phrase("not a real phrase").is_err());
    }

    #[test]
    fn cert_verifies_only_for_issuer() {
        let (id, _) = Identity::generate();
        let (other, _) = Identity::generate();
        let dev = DeviceKey::generate();
        let cert = id.issue_cert(dev.public(), "MacBook", 1);
        assert!(cert.verify(&id.public()).is_ok());
        assert_eq!(cert.verify(&other.public()), Err(Error::WrongIdentity));
    }

    #[test]
    fn revocations_verify_only_for_their_identity() {
        let (id, _) = Identity::generate();
        let (other, _) = Identity::generate();
        let dev = DeviceKey::generate().public();
        let r = id.revoke(dev, 5);
        assert!(r.verify(&id.public()).is_ok());
        assert_eq!(r.verify(&other.public()), Err(Error::WrongIdentity));
        let mut forged = r.clone();
        forged.device = DeviceKey::generate().public();
        assert_eq!(forged.verify(&id.public()), Err(Error::BadSignature));
    }

    #[test]
    fn tampered_cert_rejected() {
        let (id, _) = Identity::generate();
        let mut cert = id.issue_cert(DeviceKey::generate().public(), "MacBook", 1);
        cert.name = "Evil".into();
        assert_eq!(cert.verify(&id.public()), Err(Error::BadSignature));
        let mut swapped = id.issue_cert(DeviceKey::generate().public(), "MacBook", 1);
        swapped.device = DeviceKey::generate().public();
        assert_eq!(swapped.verify(&id.public()), Err(Error::BadSignature));
    }
}
