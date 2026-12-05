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
    /// A digest of every op held, so two devices that already agree skip the transfer.
    OpsDigest,
    /// One page of the op log, by position in the answering device's log.
    PullOpsPage { offset: u64 },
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
    Digest { count: u64, hash: [u8; 32] },
    /// `ops` from `offset`; `more` is false on the last page.
    OpsPage { ops: Vec<SignedOp>, more: bool },
    Clips(Vec<ClipMeta>),
    Chunk { total: u64, data: Vec<u8> },
    Grant(Grant),
    /// The approver's nonce, in reply to `JoinBegin`.
    JoinNonce([u8; 32]),
    Denied,
}

/// Ops per page of the op log. An op is a few hundred bytes, so a page stays far below the message cap.
pub const OPS_PAGE: usize = 2000;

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
