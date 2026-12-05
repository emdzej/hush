//! Messages exchanged between devices over an authenticated QUIC connection.

use hush_core::identity::{Charter, DeviceCert, IdentityName, PublicKey, Revocation};
use hush_core::oplog::SignedOp;
use hush_store::{ClipId, ClipMeta};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub enum Req {
    /// The first join exchange, whose code came from the two device keys alone and could be forged by
    /// trying keys. Kept only so such a device gets a clear refusal.
    Join { name: String },
    /// From an unknown device asking to join; with `JoinReveal`, the only requests an untrusted peer may
    /// make. `commit` binds the joiner to a nonce it has not shown yet, so neither side can steer the code.
    JoinBegin {
        name: String,
        commit: [u8; 32],
        /// The joiner's encryption key, put in its certificate so vault keys can be sealed to it.
        enc: Option<PublicKey>,
    },
    /// From a device the other side may not know yet (restored from the recovery phrase): its certificates.
    /// Allowed from untrusted peers; kept only if they make the sender a member.
    Present(Vec<DeviceCert>),
    /// The identity's statement of which key backups are sealed to.
    PullCharter,
    /// The joiner's nonce, sent after it has the approver's. Answered with the grant once a person approves.
    JoinReveal { nonce: [u8; 32] },
    PullCerts,
    /// A newly approved device's certificate, so connected peers trust it at once.
    PushCerts(Vec<DeviceCert>),
    PullRevocations,
    /// The identity's signed name; the newest wins.
    PullName,
    PushName(IdentityName),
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
    Name(Option<IdentityName>),
    Charter(Option<Charter>),
    Ops(Vec<SignedOp>),
    Clips(Vec<ClipMeta>),
    Chunk { total: u64, data: Vec<u8> },
    Grant(Grant),
    /// The approver's nonce, in reply to `JoinBegin`.
    JoinNonce([u8; 32]),
    Denied,
}

/// Bytes per fetch request.
pub const CHUNK: u64 = 4 * 1024 * 1024;

/// Everything a newly approved device needs. Sent only over the connection whose key
/// the user confirmed with the short code. It does not include the identity key: no device holds it.
#[derive(Serialize, Deserialize)]
pub struct Grant {
    pub identity_pub: PublicKey,
    /// Every vault key epoch, oldest first: `(epoch, key)`.
    pub vault_keys: Vec<(u32, [u8; 32])>,
    /// Every certificate and removal the approver holds, including the one that vouches for the new device.
    pub certs: Vec<DeviceCert>,
    pub revocations: Vec<Revocation>,
    pub name: Option<IdentityName>,
    pub charter: Option<Charter>,
}

impl std::fmt::Debug for Grant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Grant(..)")
    }
}

impl Drop for Grant {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        for (_, k) in self.vault_keys.iter_mut() {
            k.zeroize();
        }
    }
}
