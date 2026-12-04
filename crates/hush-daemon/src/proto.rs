//! Messages exchanged between devices over an authenticated QUIC connection.

use hush_core::identity::{DeviceCert, PublicKey};
use hush_core::oplog::SignedOp;
use hush_store::{ClipId, ClipMeta};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub enum Req {
    /// From an unknown device asking to join. The only request an untrusted peer may make.
    Join { name: String },
    PullCerts,
    PullOps,
    PushOps(Vec<SignedOp>),
    PushClips(Vec<ClipMeta>),
    ListClips,
    Fetch(ClipId),
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Resp {
    Ok,
    Err(String),
    Certs(Vec<DeviceCert>),
    Ops(Vec<SignedOp>),
    Clips(Vec<ClipMeta>),
    Content(Option<Vec<u8>>),
    Grant(Grant),
    Denied,
}

/// Everything a newly approved device needs. Sent only over the connection whose key
/// the user confirmed with the short code.
#[derive(Serialize, Deserialize)]
pub struct Grant {
    pub identity_pub: PublicKey,
    pub identity_seed: [u8; 32],
    pub vault_key: [u8; 32],
    pub certs: Vec<DeviceCert>,
}

impl std::fmt::Debug for Grant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Grant(..)")
    }
}

impl Drop for Grant {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.identity_seed.zeroize();
        self.vault_key.zeroize();
    }
}
