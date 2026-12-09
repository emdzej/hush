//! Backups only the recovery phrase opens: the vault's entries, sealed to the identity's backup key.
//!
//! Any device can write one, because the charter (signed by the identity) names the public half of the backup key.
//! No device can read one, because the secret half is derived from the 24 words and never stored. That is what
//! makes a backup on a shared drive or a USB stick safe to keep: whoever finds it learns how many bytes it is.
//!
//! File: `MAGIC (8) || identity (32) || at_ms (8, LE) || sealed`, where `sealed` is
//! `seal_to(backup, LABEL || identity || at_ms, json([(id hex, entry)]))`. The label binds the header, so the
//! identity and time shown before opening cannot be swapped for others.

use crate::error::{Error, Result};
use hush_core::identity::{Identity, PublicKey};
use hush_vault::Entry;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"HUSHBK01";
const LABEL: &[u8] = b"hush/backup/v1";
const HEADER: usize = 8 + 32 + 8;
/// File name extension of automatic and manual backups.
pub const EXT: &str = "hushbackup";

fn label(identity: &PublicKey, at_ms: u64) -> Vec<u8> {
    [LABEL, &identity[..], &at_ms.to_le_bytes()].concat()
}

/// Seal `entries` to `backup` (the charter's backup key).
pub fn write(identity: &PublicKey, backup: &PublicKey, at_ms: u64, entries: &[(String, Entry)]) -> Result<Vec<u8>> {
    let pt = Zeroizing::new(serde_json::to_vec(entries).map_err(|e| Error::msg(format!("cannot encode the backup: {e}")))?);
    let sealed = hush_core::crypto::seal_to(backup, &label(identity, at_ms), &pt)?;
    Ok([&MAGIC[..], &identity[..], &at_ms.to_le_bytes(), &sealed].concat())
}

/// The identity and time a backup file says it is from, read without opening it.
pub fn header(bytes: &[u8]) -> Result<(PublicKey, u64)> {
    if bytes.len() < HEADER || &bytes[..8] != MAGIC {
        return Err(Error::msg("not a Hush backup file"));
    }
    let id: PublicKey = bytes[8..40].try_into().expect("32 bytes");
    let at = u64::from_le_bytes(bytes[40..48].try_into().expect("8 bytes"));
    Ok((id, at))
}

/// Open a backup with the identity the recovery phrase rebuilds.
pub fn read(bytes: &[u8], identity: &Identity) -> Result<Vec<(String, Entry)>> {
    let (id, at) = header(bytes)?;
    if id != identity.public() {
        return Err(Error::msg("this backup belongs to a different recovery phrase"));
    }
    let pt = identity
        .backup_key()
        .open(&label(&id, at), &bytes[HEADER..])
        .map_err(|_| Error::msg("this backup is damaged or was changed"))?;
    serde_json::from_slice(&pt).map_err(|_| Error::msg("this backup is damaged"))
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian (Howard Hinnant's `civil_from_days`).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// `Hush backup 2026-12-05 1430.hushbackup` (UTC, so the name sorts by time on every device).
pub fn file_name(at_ms: u64) -> String {
    let secs = (at_ms / 1000) as i64;
    let (y, m, d) = civil(secs.div_euclid(86_400));
    let t = secs.rem_euclid(86_400);
    format!("Hush backup {y:04}-{m:02}-{d:02} {:02}{:02}.{EXT}", t / 3600, t % 3600 / 60)
}

/// Write `bytes` to `path` without ever leaving half a file under that name.
pub fn save(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("part");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// The backups in `dir`, oldest first (by name, which is by time).
pub fn list(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == EXT) && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Hush backup ")))
        .collect();
    v.sort();
    v
}

/// Keep the newest `keep` automatic backups in `dir`; delete the rest.
pub fn prune(dir: &Path, keep: usize) {
    let all = list(dir);
    for p in &all[..all.len().saturating_sub(keep)] {
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(t: &str) -> Entry {
        Entry { title: t.into(), url: String::new(), username: "me".into(), password: "pw".into(), notes: String::new(), otp: String::new(), wifi: None, fields: Vec::new() }
    }

    #[test]
    fn only_the_phrase_opens_a_backup() {
        let (id, _) = Identity::generate();
        let entries = vec![("00".repeat(16), e("github"))];
        let b = write(&id.public(), &id.backup_key().public(), 1_700_000_000_000, &entries).unwrap();
        assert_eq!(header(&b).unwrap(), (id.public(), 1_700_000_000_000));
        let got = read(&b, &id).unwrap();
        assert_eq!(got[0].1.title, "github");
        assert!(!b.windows(6).any(|w| w == b"github"), "nothing readable in the file");

        let (other, _) = Identity::generate();
        assert!(read(&b, &other).is_err(), "another phrase cannot open it");
        let mut t = b.clone();
        t[45] ^= 1; // the time in the header
        assert!(read(&t, &id).is_err(), "the header is bound to the contents");
        let mut t = b.clone();
        *t.last_mut().unwrap() ^= 1;
        assert!(read(&t, &id).is_err());
        assert!(read(b"not a backup", &id).is_err());
    }

    #[test]
    fn names_sort_by_time_and_prune_keeps_the_newest() {
        assert_eq!(file_name(0), "Hush backup 1970-01-01 0000.hushbackup");
        assert_eq!(file_name(1_764_945_000_000), "Hush backup 2025-12-05 1430.hushbackup");
        assert_eq!(file_name(951_782_400_000), "Hush backup 2000-02-29 0000.hushbackup");
        let dir = tempfile::tempdir().unwrap();
        for day in 0..10u64 {
            save(&dir.path().join(file_name(day * 86_400_000)), b"x").unwrap();
        }
        std::fs::write(dir.path().join("notes.txt"), b"mine").unwrap();
        prune(dir.path(), 7);
        let left = list(dir.path());
        assert_eq!(left.len(), 7);
        assert!(left[0].to_string_lossy().ends_with("1970-01-04 0000.hushbackup"));
        assert!(dir.path().join("notes.txt").exists(), "other files are left alone");
    }
}
