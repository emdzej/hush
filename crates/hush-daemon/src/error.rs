#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Msg(String),
    /// The engine is locked; the client should ask to unlock (`IpcReq::Unlock`) and try again.
    #[error("locked: confirm it is you to continue")]
    Locked,
    #[error("store: {0}")]
    Store(#[from] hush_store::Error),
    #[error("network: {0}")]
    Net(#[from] hush_net::Error),
    #[error("crypto: {0}")]
    Core(#[from] hush_core::Error),
    #[error("vault: {0}")]
    Vault(#[from] hush_vault::Error),
    #[error("key store: {0}")]
    KeyStore(#[from] hush_keystore::KeyStoreError),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

impl Error {
    pub fn msg(s: impl Into<String>) -> Self {
        Error::Msg(s.into())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
