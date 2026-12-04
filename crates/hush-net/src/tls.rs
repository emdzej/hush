//! Certificates derived from device keys, and the key-pinning verifier.

use crate::{Error, Result};
use hush_core::identity::{DeviceKey, PublicKey};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{ring, verify_tls12_signature, verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{DigitallySignedStruct, DistinguishedName, SignatureScheme};
use std::collections::HashSet;
use std::sync::{Arc, RwLock};
use x509_parser::oid_registry::OID_SIG_ED25519;
use x509_parser::prelude::*;

/// Decides whether a peer's device key is acceptable.
pub type Policy = Arc<dyn Fn(&PublicKey) -> bool + Send + Sync>;

/// Accept any key. Used only for the join flow, where trust is established
/// out of band by comparing a short code; the application must then restrict
/// what such a peer may do.
pub fn policy_any() -> Policy {
    Arc::new(|_| true)
}

/// Accept exactly the keys in a shared, mutable set (the identity's devices).
pub fn policy_set(set: Arc<RwLock<HashSet<PublicKey>>>) -> Policy {
    Arc::new(move |k| set.read().map(|s| s.contains(k)).unwrap_or(false))
}

/// `ring` keeps the build pure Rust on all five platforms, but it has no post-quantum key
/// exchange. Vault data is long-lived, so revisit switching to `aws-lc-rs` (see BRIEF.md, Open).
#[allow(deprecated)]
pub(crate) fn provider() -> Arc<CryptoProvider> {
    Arc::new(ring::default_provider())
}

/// PKCS#8 wrapper around a raw Ed25519 seed (RFC 8410).
fn pkcs8_ed25519(seed: &[u8; 32]) -> Vec<u8> {
    let mut der = vec![
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
    ];
    der.extend_from_slice(seed);
    der
}

/// Self-signed certificate whose subject key is the device key.
pub(crate) fn device_cert(device: &DeviceKey) -> Result<(CertificateDer<'static>, PrivateKeyDer<'static>)> {
    let seed = device.to_bytes();
    let pkcs8 = PrivatePkcs8KeyDer::from(pkcs8_ed25519(&seed));
    let kp = rcgen::KeyPair::from_pkcs8_der_and_sign_algo(&pkcs8, &rcgen::PKCS_ED25519)
        .map_err(|e| Error::Tls(e.to_string()))?;
    let params = rcgen::CertificateParams::new(vec!["hush".to_owned()]).map_err(|e| Error::Tls(e.to_string()))?;
    let cert = params.self_signed(&kp).map_err(|e| Error::Tls(e.to_string()))?;
    Ok((cert.der().clone(), PrivateKeyDer::from(pkcs8)))
}

/// Extract the Ed25519 public key from a certificate, rejecting any other key type.
pub fn cert_public_key(cert: &CertificateDer<'_>) -> Result<PublicKey> {
    let (_, x509) = parse_x509_certificate(cert.as_ref()).map_err(|_| Error::NoPeerCert)?;
    let spki = x509.public_key();
    if spki.algorithm.algorithm != OID_SIG_ED25519 {
        return Err(Error::NoPeerCert);
    }
    spki.subject_public_key.data.as_ref().try_into().map_err(|_| Error::NoPeerCert)
}

#[derive(Debug)]
pub(crate) struct PinVerifier {
    policy: PolicyDebug,
    provider: Arc<CryptoProvider>,
}

struct PolicyDebug(Policy);
impl std::fmt::Debug for PolicyDebug {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Policy")
    }
}

impl PinVerifier {
    pub(crate) fn new(policy: Policy) -> Arc<Self> {
        Arc::new(Self { policy: PolicyDebug(policy), provider: provider() })
    }

    fn check(&self, end_entity: &CertificateDer<'_>) -> std::result::Result<(), rustls::Error> {
        let key = cert_public_key(end_entity)
            .map_err(|_| rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding))?;
        if (self.policy.0)(&key) {
            Ok(())
        } else {
            Err(rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer))
        }
    }
}

impl ServerCertVerifier for PinVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        self.check(end_entity).map(|_| ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct)
        -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct)
        -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

impl ClientCertVerifier for PinVerifier {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(&self, end_entity: &CertificateDer<'_>, _i: &[CertificateDer<'_>], _now: UnixTime)
        -> std::result::Result<ClientCertVerified, rustls::Error> {
        self.check(end_entity).map(|_| ClientCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct)
        -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct)
        -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}
