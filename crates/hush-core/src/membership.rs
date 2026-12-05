//! Who belongs to an identity, decided from every certificate and removal at once.
//!
//! Records only ever accumulate, and [`Membership::evaluate`] is a function of the whole set, so devices that
//! hold the same records agree, whatever order the records arrived in.
//!
//! The rules:
//!
//! * A device is a member if a certificate for it is signed by the identity key, or by a member (it approved
//!   the join). A certificate a device signs for itself (a new name or key) never makes it a member.
//! * A removal counts if the identity key or a member signed it.
//! * A removed device's records (its entries, the devices it vouched for, the removals and names it signed) stay
//!   valid only if a removal of it lists them in `keep`: the remover lists what it had accepted. Anything else
//!   it signs, at any date, is refused, so a removed device cannot backdate its way back in, vouch for a new
//!   device, or remove others. Removals from before `keep` existed keep what it wrote up to their date.
//! * Two devices that removed each other are both removed: nobody can tell who was first, and dates are not
//!   evidence (the device with the stolen key writes them). Their entries stay, so a forged counter-removal
//!   cannot erase an honest device's work. The devices they vouched for still need a listing: accepting them
//!   would also accept devices the stolen one vouched for after its removal, and those would get the vault
//!   keys. So a stolen device that reaches a device which has not heard of its removal can take its remover
//!   (and what the remover approved) out of the network with it: a denial of service, never access.
//!   [`Membership::conflicts`] names such pairs so the apps can say so; a removal signed with the recovery
//!   phrase settles it.

use crate::identity::{DeviceCert, PublicKey, Revocation, StmtHash};
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Clone, Debug, Default)]
struct Removed {
    keep: HashSet<StmtHash>,
    /// From removals without a keep list (older installs): what it wrote up to this time stays.
    legacy_at: Option<u64>,
    /// Every removal of it is a counter-removal (it removed its remover).
    only_by_counter: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Membership {
    identity: Option<PublicKey>,
    members: HashSet<PublicKey>,
    /// Devices that were members at some point.
    ever: HashSet<PublicKey>,
    removed: HashMap<PublicKey, Removed>,
    conflicts: BTreeSet<(PublicKey, PublicKey)>,
    /// The device certificates that count: authorised voucher certificates and members' self-issued updates.
    valid_certs: Vec<DeviceCert>,
    valid_revocations: Vec<Revocation>,
}

impl Membership {
    pub fn evaluate(identity: &PublicKey, certs: &[DeviceCert], revs: &[Revocation]) -> Self {
        let certs: Vec<&DeviceCert> = certs.iter().filter(|c| c.verify(identity).is_ok()).collect();
        let revs: Vec<&Revocation> = revs.iter().filter(|r| r.verify(identity).is_ok() && r.device != *identity).collect();
        let by_identity = |s: &PublicKey| s == identity;

        // Whether a record signed by `s` about device `d` counts, given the removals that stand: `s` is not
        // removed, or a removal of it lists the record. Removals of `s` that `d` itself signed are left out, so
        // the two halves of a mutual removal cannot void each other (or the certificate that made `d` a member).
        let judged = |valid: &[&Revocation], s: &PublicKey, d: &PublicKey, h: StmtHash, at: u64| -> bool {
            if by_identity(s) {
                return true;
            }
            let mut against = valid.iter().filter(|r| r.device == *s && r.signer() != *d).peekable();
            if against.peek().is_none() {
                return true;
            }
            against.any(|r| match &r.keep {
                Some(k) => k.contains(&h),
                None => at <= r.at_ms,
            })
        };
        let vouched = |valid: &[&Revocation]| -> HashSet<PublicKey> {
            let mut ever: HashSet<PublicKey> = HashSet::new();
            loop {
                let before = ever.len();
                for c in &certs {
                    if c.is_self_issued() || ever.contains(&c.device) {
                        continue;
                    }
                    let s = c.signer();
                    if (by_identity(&s) || ever.contains(&s)) && judged(valid, &s, &c.device, c.hash(), c.issued_at_ms) {
                        ever.insert(c.device);
                    }
                }
                if ever.len() == before {
                    return ever;
                }
            }
        };

        // Settle who was vouched for and which removals stand, together. Starting from "every removal by anyone
        // ever vouched for", each round drops records that the previous round's removals do not keep. A function
        // of the record set alone, so every device gets the same answer; bounded in case of a pathological set.
        let mut valid: Vec<&Revocation> = {
            let ever = vouched(&[]);
            revs.iter().copied().filter(|r| by_identity(&r.signer()) || ever.contains(&r.signer())).collect()
        };
        let mut ever = vouched(&valid);
        for _ in 0..16 {
            let next: Vec<&Revocation> = revs
                .iter()
                .copied()
                .filter(|r| by_identity(&r.signer()) || (ever.contains(&r.signer()) && judged(&valid, &r.signer(), &r.device, r.hash(), r.at_ms)))
                .collect();
            let next_ever = vouched(&next);
            let same = next.len() == valid.len() && next.iter().zip(&valid).all(|(a, b)| std::ptr::eq(*a, *b)) && next_ever == ever;
            valid = next;
            ever = next_ever;
            if same {
                break;
            }
        }

        let pairs: HashSet<(PublicKey, PublicKey)> = valid.iter().map(|r| (r.signer(), r.device)).collect();
        let mut removed: HashMap<PublicKey, Removed> = HashMap::new();
        let mut conflicts = BTreeSet::new();
        for r in &valid {
            let counter = !by_identity(&r.signer()) && pairs.contains(&(r.device, r.signer()));
            if counter {
                conflicts.insert(if r.device < r.signer() { (r.device, r.signer()) } else { (r.signer(), r.device) });
            }
            let e = removed.entry(r.device).or_insert_with(|| Removed { only_by_counter: true, ..Default::default() });
            e.only_by_counter &= counter;
            match &r.keep {
                Some(k) => e.keep.extend(k.iter().copied()),
                None => e.legacy_at = Some(e.legacy_at.unwrap_or(0).max(r.at_ms)),
            }
        }
        let members: HashSet<PublicKey> = ever.iter().copied().filter(|d| !removed.contains_key(d)).collect();

        let valid_certs = certs
            .iter()
            .filter(|c| {
                if !ever.contains(&c.device) {
                    return false;
                }
                if c.is_self_issued() {
                    return judged(&valid, &c.device, &c.device, c.hash(), c.issued_at_ms);
                }
                let s = c.signer();
                (by_identity(&s) || ever.contains(&s)) && judged(&valid, &s, &c.device, c.hash(), c.issued_at_ms)
            })
            .map(|c| (*c).clone())
            .collect();
        let valid_revocations = valid.iter().map(|r| (*r).clone()).collect();
        Membership { identity: Some(*identity), members, ever, removed, conflicts, valid_certs, valid_revocations }
    }

    pub fn is_member(&self, device: &PublicKey) -> bool {
        self.members.contains(device)
    }

    pub fn members(&self) -> &HashSet<PublicKey> {
        &self.members
    }

    pub fn is_removed(&self, device: &PublicKey) -> bool {
        self.removed.contains_key(device)
    }

    /// Removed, but only by devices it removed in turn (see the module notes): it keeps its entries, and is not
    /// erased, since the counter-removal may be the forged one.
    pub fn removed_only_by_counter(&self, device: &PublicKey) -> bool {
        self.removed.get(device).is_some_and(|r| r.only_by_counter)
    }

    pub fn removed(&self) -> impl Iterator<Item = &PublicKey> {
        self.removed.keys()
    }

    /// Pairs of devices that removed each other.
    pub fn conflicts(&self) -> impl Iterator<Item = &(PublicKey, PublicKey)> {
        self.conflicts.iter()
    }

    /// Whether to accept an entry operation signed by `device` with hash `h`, written at `wall_ms`.
    pub fn accepts_op(&self, device: &PublicKey, h: StmtHash, wall_ms: u64) -> bool {
        if self.members.contains(device) {
            return true;
        }
        if !self.ever.contains(device) {
            return false;
        }
        match self.removed.get(device) {
            Some(r) => r.only_by_counter || r.keep.contains(&h) || r.legacy_at.is_some_and(|t| wall_ms <= t),
            None => false,
        }
    }

    /// Whether a name, or another record about the identity, signed by `signer` counts.
    pub fn accepts_record(&self, signer: &PublicKey, h: StmtHash, at_ms: u64) -> bool {
        if Some(*signer) == self.identity || self.members.contains(signer) {
            return true;
        }
        self.ever.contains(signer)
            && self.removed.get(signer).is_some_and(|r| r.keep.contains(&h) || r.legacy_at.is_some_and(|t| at_ms <= t))
    }

    /// The certificates that count, for listing devices and sealing keys: one voucher certificate per member,
    /// and the updates members signed for themselves.
    pub fn certs(&self) -> &[DeviceCert] {
        &self.valid_certs
    }

    pub fn revocations(&self) -> &[Revocation] {
        &self.valid_revocations
    }

    /// The newest name and encryption key each member published (its voucher certificate, or a later update it
    /// signed itself).
    pub fn current(&self, device: &PublicKey) -> Option<&DeviceCert> {
        self.valid_certs.iter().filter(|c| c.device == *device).max_by_key(|c| (c.issued_at_ms, c.is_self_issued()))
    }

    /// The newest encryption key a device published, from any certificate that counts.
    pub fn enc_key(&self, device: &PublicKey) -> Option<PublicKey> {
        self.valid_certs.iter().filter(|c| c.device == *device && c.enc.is_some()).max_by_key(|c| c.issued_at_ms).and_then(|c| c.enc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::{issue_cert, revoke, DeviceKey, Identity};

    struct World {
        id: Identity,
        certs: Vec<DeviceCert>,
        revs: Vec<Revocation>,
    }

    impl World {
        fn new() -> Self {
            Self { id: Identity::generate().0, certs: Vec::new(), revs: Vec::new() }
        }
        fn idp(&self) -> PublicKey {
            self.id.public()
        }
        fn first(&mut self) -> DeviceKey {
            let d = DeviceKey::generate();
            self.certs.push(issue_cert(&self.id, self.idp(), d.public(), "first", None, 1));
            d
        }
        fn approve(&mut self, by: &DeviceKey, at: u64) -> DeviceKey {
            let d = DeviceKey::generate();
            self.certs.push(issue_cert(by, self.idp(), d.public(), "dev", None, at));
            d
        }
        fn m(&self) -> Membership {
            Membership::evaluate(&self.idp(), &self.certs, &self.revs)
        }
    }

    #[test]
    fn devices_vouch_for_devices() {
        let mut w = World::new();
        let a = w.first();
        let b = w.approve(&a, 2);
        let c = w.approve(&b, 3);
        let m = w.m();
        for d in [&a, &b, &c] {
            assert!(m.is_member(&d.public()));
        }
        // A stranger's certificate for itself, or one from a stranger, does not count.
        let stranger = DeviceKey::generate();
        w.certs.push(issue_cert(&stranger, w.idp(), stranger.public(), "me", None, 4));
        let s2 = w.approve(&stranger, 5);
        let m = w.m();
        assert!(!m.is_member(&stranger.public()) && !m.is_member(&s2.public()));
        // Certificates for another identity never count.
        let (other, _) = Identity::generate();
        let x = DeviceKey::generate();
        w.certs.push(issue_cert(&other, other.public(), x.public(), "x", None, 6));
        assert!(!w.m().is_member(&x.public()));
    }

    #[test]
    fn a_removed_device_cannot_vouch_or_remove_even_backdated() {
        let mut w = World::new();
        let a = w.first();
        let b = w.approve(&a, 2);
        let r = w.approve(&a, 3);
        let kept_by_r = w.approve(&r, 4); // approved by R before its removal, and A knew of it
        let keep = vec![w.certs.last().unwrap().hash()];
        w.revs.push(revoke(&a, w.idp(), r.public(), 100, keep));
        // After removal, R forges: a device backdated to before its removal, and a removal of B, also backdated.
        let sneaky = w.approve(&r, 1);
        w.revs.push(revoke(&r, w.idp(), b.public(), 1, vec![]));
        let m = w.m();
        assert!(!m.is_member(&r.public()));
        assert!(m.is_member(&kept_by_r.public()), "what A had accepted from R stays");
        assert!(!m.is_member(&sneaky.public()), "a backdated certificate from a removed device does not count");
        assert!(m.is_member(&b.public()), "a removed device cannot remove others");
        assert!(m.is_member(&a.public()));
    }

    #[test]
    fn entries_of_a_removed_device_follow_the_keep_list() {
        let mut w = World::new();
        let a = w.first();
        let r = w.approve(&a, 2);
        w.revs.push(revoke(&a, w.idp(), r.public(), 50, vec![[7; 16]]));
        let m = w.m();
        assert!(m.accepts_op(&r.public(), [7; 16], 10));
        assert!(!m.accepts_op(&r.public(), [8; 16], 10), "not listed: refused, whatever its date");
        assert!(m.accepts_op(&a.public(), [9; 16], 10));
        assert!(!m.accepts_op(&DeviceKey::generate().public(), [7; 16], 10), "strangers never");
    }

    #[test]
    fn removals_without_a_keep_list_keep_what_was_written_before_them() {
        // Installs from before keep lists: identity-signed removals with a date.
        let mut w = World::new();
        let a = w.first();
        let r = DeviceKey::generate();
        w.certs.push(issue_cert(&w.id, w.idp(), r.public(), "old", None, 2));
        let mut rev = Revocation { identity: w.idp(), device: r.public(), at_ms: 50, issuer: None, keep: None, sig: Vec::new() };
        rev.sig = crate::identity::Issuer::sign(&w.id, &{
            let mut out = b"hush/revocation/v1".to_vec();
            ciborium::into_writer(&(&rev.identity, &rev.device, rev.at_ms), &mut out).unwrap();
            out
        });
        w.revs.push(rev);
        let m = w.m();
        assert!(!m.is_member(&r.public()) && m.is_member(&a.public()));
        assert!(m.accepts_op(&r.public(), [1; 16], 50) && !m.accepts_op(&r.public(), [1; 16], 51));
    }

    #[test]
    fn two_devices_that_removed_each_other_are_both_removed_but_keep_their_entries() {
        let mut w = World::new();
        let a = w.first();
        let b = w.approve(&a, 2);
        let c = w.approve(&a, 3);
        w.revs.push(revoke(&a, w.idp(), b.public(), 10, vec![]));
        w.revs.push(revoke(&b, w.idp(), a.public(), 1, vec![])); // B's counter, backdated
        let m = w.m();
        assert!(!m.is_member(&a.public()) && !m.is_member(&b.public()));
        assert_eq!(m.conflicts().count(), 1);
        assert!(m.accepts_op(&a.public(), [3; 16], 5), "an honest device's entries survive a forged counter-removal");
        assert!(m.accepts_op(&b.public(), [3; 16], 5));
        // The cost of refusing to guess: devices A vouched for count only if the counter-removal lists them, so
        // C drops out until the recovery phrase settles the conflict. Accepting them would also accept devices B
        // vouched for after its removal, and those would receive the vault keys.
        assert!(!m.is_member(&c.public()));
        let mut w2 = World { id: Identity::from_seed(&w.id.seed()), certs: w.certs.clone(), revs: Vec::new() };
        w2.revs.push(revoke(&a, w2.idp(), b.public(), 10, vec![]));
        w2.revs.push(revoke(&b, w2.idp(), a.public(), 1, vec![w.certs.iter().find(|x| x.device == c.public()).unwrap().hash()]));
        assert!(w2.m().is_member(&c.public()), "listed: it stays");
    }

    #[test]
    fn the_recovery_phrase_settles_a_mutual_removal() {
        // B is the stolen device: A removed it, and it removed A back. The owner signs a removal of B with the
        // recovery phrase, keeping B's records except its removal of A.
        let mut w = World::new();
        let a = w.first();
        let b = w.approve(&a, 2);
        let c = w.approve(&a, 3);
        w.revs.push(revoke(&a, w.idp(), b.public(), 10, vec![]));
        let counter = revoke(&b, w.idp(), a.public(), 11, vec![]);
        w.revs.push(counter.clone());
        assert_eq!(w.m().conflicts().count(), 1);
        let keep: Vec<_> = w.certs.iter().filter(|x| x.signer() == b.public()).map(|x| x.hash()).collect();
        let settle = revoke(&w.id, w.idp(), b.public(), 12, keep);
        w.revs.push(settle);
        let m = w.m();
        assert!(m.is_member(&a.public()), "A is back");
        assert!(m.is_member(&c.public()), "and so is what A approved");
        assert!(!m.is_member(&b.public()) && !m.removed_only_by_counter(&b.public()), "B is out, for good");
        assert_eq!(m.conflicts().count(), 0);
        assert!(!m.revocations().iter().any(|r| r.hash() == counter.hash()), "B's counter-removal no longer counts");
    }

    #[test]
    fn a_stolen_voucher_gains_nothing_by_countering() {
        // The thief holds A, the device that approved the others. B removes it, keeping what A had signed.
        let mut w = World::new();
        let a = w.first();
        let b = w.approve(&a, 2);
        let c = w.approve(&a, 3);
        let keep: Vec<_> = w.certs.iter().filter(|x| x.signer() == a.public()).map(|x| x.hash()).collect();
        w.revs.push(revoke(&b, w.idp(), a.public(), 10, keep));
        assert!(!w.m().is_member(&a.public()) && w.m().is_member(&b.public()) && w.m().is_member(&c.public()));
        // A counters, and vouches for a device of its own.
        w.revs.push(revoke(&a, w.idp(), b.public(), 1, vec![]));
        let x = w.approve(&a, 1);
        let m = w.m();
        assert!(!m.is_member(&a.public()), "the thief is out");
        assert!(!m.is_member(&x.public()), "and cannot bring in a device of its own");
        assert!(m.is_member(&c.public()), "what B kept stays");
        assert!(!m.is_member(&b.public()), "the counter takes B out too (a denial of service, settled with the phrase)");
    }

    #[test]
    fn the_recovery_phrase_settles_anything() {
        let mut w = World::new();
        let a = w.first();
        let b = w.approve(&a, 2);
        w.revs.push(revoke(&w.id, w.idp(), a.public(), 10, vec![]));
        let m = w.m();
        assert!(!m.is_member(&a.public()));
        // B was vouched for by A, and the identity's removal of A does not list it.
        assert!(!m.is_member(&b.public()));
        // A restored device (certified by the identity) is a member at once.
        let restored = DeviceKey::generate();
        w.certs.push(issue_cert(&w.id, w.idp(), restored.public(), "restored", None, 11));
        assert!(w.m().is_member(&restored.public()));
    }

    #[test]
    fn self_issued_updates_change_name_and_key_not_membership() {
        let mut w = World::new();
        let a = w.first();
        let enc = crate::identity::BackupKey::generate().public();
        w.certs.push(issue_cert(&a, w.idp(), a.public(), "renamed", Some(enc), 5));
        let m = w.m();
        assert_eq!(m.current(&a.public()).unwrap().name, "renamed");
        assert_eq!(m.enc_key(&a.public()), Some(enc));
    }

    #[test]
    fn the_answer_does_not_depend_on_order() {
        let mut w = World::new();
        let a = w.first();
        let b = w.approve(&a, 2);
        let c = w.approve(&b, 3);
        let r = w.approve(&c, 4);
        w.revs.push(revoke(&b, w.idp(), r.public(), 9, vec![]));
        w.revs.push(revoke(&r, w.idp(), c.public(), 1, vec![]));
        let m1 = w.m();
        w.certs.reverse();
        w.revs.reverse();
        let m2 = w.m();
        let mut x: Vec<_> = m1.members().iter().collect();
        let mut y: Vec<_> = m2.members().iter().collect();
        x.sort();
        y.sort();
        assert_eq!(x, y);
        assert!(m2.is_member(&c.public()) && !m2.is_member(&r.public()));
    }
}
