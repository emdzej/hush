//! Hush transport.
//!
//! Every device presents a self-signed X.509 certificate whose key *is* its Ed25519
//! device key. Trust is key pinning: a [`Policy`] decides whether a peer's key is
//! acceptable, so no CA or hostname is involved. After the handshake the peer's
//! key is available on [`Peer`], and the application layer checks its device
//! certificate chain to the identity.

pub mod frame;
pub mod link;
pub mod node;
pub mod tls;

pub use node::{Node, Peer};
pub use tls::{policy_any, policy_set, Policy};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("tls setup: {0}")]
    Tls(String),
    #[error("connect: {0}")]
    Connect(String),
    #[error("connection: {0}")]
    Connection(#[from] quinn::ConnectionError),
    #[error("io: {0}")]
    Io(String),
    #[error("peer presented no usable certificate")]
    NoPeerCert,
    #[error("message too large")]
    TooLarge,
    #[error("malformed message")]
    Malformed,
}

pub type Result<T> = std::result::Result<T, Error>;
