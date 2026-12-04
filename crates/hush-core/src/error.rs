use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum Error {
    #[error("decryption failed")]
    Decrypt,
    #[error("ciphertext too short")]
    Truncated,
    #[error("invalid signature")]
    BadSignature,
    #[error("invalid key material")]
    BadKey,
    #[error("invalid recovery phrase")]
    BadRecoveryPhrase,
    #[error("device is not trusted")]
    UntrustedDevice,
    #[error("certificate does not belong to this identity")]
    WrongIdentity,
    #[error("encoding error")]
    Encoding,
}
