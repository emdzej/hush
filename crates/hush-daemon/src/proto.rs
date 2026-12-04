//! Messages exchanged between devices over an authenticated QUIC connection.

use hush_core::identity::{DeviceCert, PublicKey, Revocation};
use hush_core::oplog::SignedOp;
use hush_store::{ClipId, ClipMeta};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub enum Req {
    /// From an unknown device asking to join. The only request an untrusted peer may make.
    Join { name: String },
    PullCerts,
    /// A newly approved device's certificate, so connected peers trust it at once.
    PushCerts(Vec<DeviceCert>),
    PullRevocations,
    PushRevocations(Vec<Revocation>),
    PullOps,
    PushOps(Vec<SignedOp>),
    PushClips(Vec<ClipMeta>),
    ListClips,
    /// Content is moved in ranges so large files do not need one huge message.
    FetchRange { id: ClipId, offset: u64, len: u64 },
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Resp {
    Ok,
    Err(String),
    Certs(Vec<DeviceCert>),
    Revocations(Vec<Revocation>),
    Ops(Vec<SignedOp>),
    Clips(Vec<ClipMeta>),
    Chunk { total: u64, data: Vec<u8> },
    Grant(Grant),
    Denied,
}

/// Bytes per fetch request.
pub const CHUNK: u64 = 4 * 1024 * 1024;

/// Everything a newly approved device needs. Sent only over the connection whose key
/// the user confirmed with the short code.
#[derive(Serialize, Deserialize)]
pub struct Grant {
    pub identity_pub: PublicKey,
    pub identity_seed: [u8; 32],
    /// Entropy behind the recovery phrase, so every device can show it again. Absent when
    /// the approving device never had it (joined before this was shared).
    pub recovery_entropy: Option<[u8; 32]>,
    /// Every vault key epoch, oldest first: `(epoch, key)`.
    pub vault_keys: Vec<(u32, [u8; 32])>,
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
        if let Some(e) = self.recovery_entropy.as_mut() {
            e.zeroize();
        }
        for (_, k) in self.vault_keys.iter_mut() {
            k.zeroize();
        }
    }
}
