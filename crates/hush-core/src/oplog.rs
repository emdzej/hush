//! Signed operations and a last-writer-wins map.
//!
//! Values are opaque, already-encrypted blobs. `apply` is commutative,
//! associative and idempotent, so replicas converge regardless of delivery order.

use crate::hlc::Hlc;
use crate::identity::{stmt_hash, verify_sig, DeviceKey, PublicKey, StmtHash};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub type EntryId = [u8; 16];

const OP_DOMAIN: &[u8] = b"hush/op/v1";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpKind {
    Put(Vec<u8>),
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Op {
    pub entry: EntryId,
    pub hlc: Hlc,
    pub device: PublicKey,
    pub kind: OpKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedOp {
    pub op: Op,
    pub sig: Vec<u8>,
}

impl SignedOp {
    fn bytes(op: &Op) -> Vec<u8> {
        let mut out = OP_DOMAIN.to_vec();
        ciborium::into_writer(op, &mut out).expect("serialising to a Vec cannot fail");
        out
    }

    pub fn sign(op: Op, key: &DeviceKey) -> Self {
        assert_eq!(op.device, key.public(), "op must name the signing device");
        let sig = key.sign(&Self::bytes(&op));
        Self { op, sig }
    }

    pub fn verify(&self) -> Result<()> {
        verify_sig(&self.op.device, &Self::bytes(&self.op), &self.sig)
    }

    /// What a removal lists to keep this op valid (see `membership`).
    pub fn hash(&self) -> StmtHash {
        stmt_hash(&Self::bytes(&self.op))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Slot {
    hlc: Hlc,
    device: PublicKey,
    /// `None` is a tombstone.
    value: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LwwMap {
    slots: BTreeMap<EntryId, Slot>,
}

impl LwwMap {
    pub fn new() -> Self {
        Self::default()
    }

    /// Apply an op from a device in `trusted`. Returns whether state changed.
    pub fn apply(&mut self, signed: &SignedOp, trusted: &HashSet<PublicKey>) -> Result<bool> {
        self.apply_if(signed, |op, _| trusted.contains(&op.device))
    }

    /// Apply an op if `accept(op, hash)` says its writer may write it: a member, or a removed device whose
    /// removal kept this op (`Membership::accepts_op`). Removing a device must not make the entries it wrote
    /// disappear, here or on a device that joins later; and it must not let it write more.
    pub fn apply_if(&mut self, signed: &SignedOp, accept: impl Fn(&Op, StmtHash) -> bool) -> Result<bool> {
        if !accept(&signed.op, signed.hash()) {
            return Err(Error::UntrustedDevice);
        }
        signed.verify()?;
        let op = &signed.op;
        let value = match &op.kind {
            OpKind::Put(v) => Some(v.clone()),
            OpKind::Delete => None,
        };
        // Total order: (hlc, device, value). Including the value keeps replicas
        // convergent even if a faulty device reuses an HLC with different content.
        if let Some(cur) = self.slots.get(&op.entry) {
            if (op.hlc, op.device, &value) <= (cur.hlc, cur.device, &cur.value) {
                return Ok(false);
            }
        }
        self.slots.insert(op.entry, Slot { hlc: op.hlc, device: op.device, value });
        Ok(true)
    }

    pub fn get(&self, id: &EntryId) -> Option<&[u8]> {
        self.slots.get(id)?.value.as_deref()
    }

    pub fn live(&self) -> impl Iterator<Item = (&EntryId, &[u8])> {
        self.slots.iter().filter_map(|(k, s)| s.value.as_deref().map(|v| (k, v)))
    }

    pub fn has_tombstone(&self, id: &EntryId) -> bool {
        matches!(self.slots.get(id), Some(s) if s.value.is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn put(dev: &DeviceKey, entry: u8, wall: u64, v: &[u8]) -> SignedOp {
        SignedOp::sign(
            Op { entry: [entry; 16], hlc: Hlc { wall_ms: wall, counter: 0 }, device: dev.public(), kind: OpKind::Put(v.to_vec()) },
            dev,
        )
    }

    fn del(dev: &DeviceKey, entry: u8, wall: u64) -> SignedOp {
        SignedOp::sign(
            Op { entry: [entry; 16], hlc: Hlc { wall_ms: wall, counter: 0 }, device: dev.public(), kind: OpKind::Delete },
            dev,
        )
    }

    #[test]
    fn newer_wins_older_ignored() {
        let d = DeviceKey::generate();
        let trusted = HashSet::from([d.public()]);
        let mut m = LwwMap::new();
        assert!(m.apply(&put(&d, 1, 10, b"new"), &trusted).unwrap());
        assert!(!m.apply(&put(&d, 1, 5, b"old"), &trusted).unwrap());
        assert_eq!(m.get(&[1; 16]), Some(&b"new"[..]));
    }

    #[test]
    fn delete_is_tombstone_and_blocks_stale_put() {
        let d = DeviceKey::generate();
        let trusted = HashSet::from([d.public()]);
        let mut m = LwwMap::new();
        m.apply(&put(&d, 1, 10, b"v"), &trusted).unwrap();
        m.apply(&del(&d, 1, 20), &trusted).unwrap();
        assert!(m.has_tombstone(&[1; 16]));
        assert!(!m.apply(&put(&d, 1, 15, b"stale"), &trusted).unwrap());
        assert_eq!(m.get(&[1; 16]), None);
    }

    #[test]
    fn untrusted_and_forged_ops_rejected() {
        let (a, b) = (DeviceKey::generate(), DeviceKey::generate());
        let trusted = HashSet::from([a.public()]);
        let mut m = LwwMap::new();
        assert_eq!(m.apply(&put(&b, 1, 1, b"x"), &trusted), Err(Error::UntrustedDevice));
        let mut forged = put(&a, 1, 1, b"x");
        forged.op.kind = OpKind::Put(b"tampered".to_vec());
        assert_eq!(m.apply(&forged, &trusted), Err(Error::BadSignature));
    }

    #[test]
    fn the_acceptance_rule_decides_per_op() {
        let (a, b) = (DeviceKey::generate(), DeviceKey::generate());
        let before = put(&b, 1, 100, b"before");
        let keep = before.hash();
        let mut m = LwwMap::new();
        let rule = |op: &Op, h: StmtHash| op.device == a.public() || h == keep;
        assert!(m.apply_if(&before, rule).unwrap());
        assert_eq!(m.apply_if(&put(&b, 2, 50, b"backdated"), rule), Err(Error::UntrustedDevice));
        assert_eq!(m.apply_if(&del(&b, 1, 101), rule), Err(Error::UntrustedDevice));
        assert_eq!(m.get(&[1; 16]), Some(&b"before"[..]));
        assert_ne!(put(&b, 1, 100, b"before").hash(), put(&b, 1, 100, b"other").hash());
    }

    #[test]
    fn concurrent_writes_tie_break_by_device() {
        let (a, b) = (DeviceKey::generate(), DeviceKey::generate());
        let trusted = HashSet::from([a.public(), b.public()]);
        let (oa, ob) = (put(&a, 1, 10, b"a"), put(&b, 1, 10, b"b"));
        let (mut m1, mut m2) = (LwwMap::new(), LwwMap::new());
        m1.apply(&oa, &trusted).unwrap();
        m1.apply(&ob, &trusted).unwrap();
        m2.apply(&ob, &trusted).unwrap();
        m2.apply(&oa, &trusted).unwrap();
        assert_eq!(m1, m2);
    }

    proptest! {
        /// Any delivery order, including duplicates, yields the same state.
        #[test]
        fn replicas_converge(
            script in prop::collection::vec((0usize..3, 0u8..4, 0u64..20, any::<bool>(), any::<u8>()), 1..30),
            seed in any::<u64>(),
        ) {
            let devs: Vec<DeviceKey> = (0..3).map(|_| DeviceKey::generate()).collect();
            let trusted: HashSet<_> = devs.iter().map(|d| d.public()).collect();
            let ops: Vec<SignedOp> = script.iter().map(|&(d, e, w, is_del, v)| {
                if is_del { del(&devs[d], e, w) } else { put(&devs[d], e, w, &[v]) }
            }).collect();

            let mut a = LwwMap::new();
            for o in &ops { a.apply(o, &trusted).unwrap(); }

            // Deterministic shuffle plus duplicated delivery.
            let mut shuffled = ops.clone();
            shuffled.extend(ops.iter().cloned());
            let mut s = seed | 1;
            for i in (1..shuffled.len()).rev() {
                s ^= s << 13; s ^= s >> 7; s ^= s << 17;
                shuffled.swap(i, (s % (i as u64 + 1)) as usize);
            }
            let mut b = LwwMap::new();
            for o in &shuffled { b.apply(o, &trusted).unwrap(); }

            prop_assert_eq!(a, b);
        }
    }
}
