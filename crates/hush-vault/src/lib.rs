//! Vault entries and their at-rest/at-sync encryption.
//!
//! An entry is encrypted under the vault key with its id as associated data, so a
//! ciphertext cannot be moved to another entry. The LWW log stores only ciphertext.

use hush_core::crypto::{self, SecretKey};
use hush_core::oplog::EntryId;
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

pub mod totp;
pub mod wifi;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("crypto: {0}")]
    Crypto(#[from] hush_core::Error),
    #[error("malformed entry")]
    Malformed,
    #[error("csv: {0}")]
    Csv(String),
    #[error("wrong passphrase or corrupt export")]
    BadExport,
    #[error("not a Hush export file")]
    NotAnExport,
}

pub type Result<T> = std::result::Result<T, Error>;

/// A login entry. Secrets are wiped on drop.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct Entry {
    pub title: String,
    pub url: String,
    pub username: String,
    pub password: String,
    pub notes: String,
    /// One-time-code setup as an `otpauth://totp/...` URI, empty when the login has none. Entries written before
    /// this field existed decode with it empty.
    #[serde(default)]
    pub otp: String,
    /// Set for a Wi-Fi network: its name and security; `password` is the network's password. Older apps see a
    /// Wi-Fi entry as a login with a title and a password.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wifi: Option<wifi::Wifi>,
}

impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Entry").field("title", &self.title).field("url", &self.url).finish_non_exhaustive()
    }
}

pub fn new_id() -> EntryId {
    let mut id = [0u8; 16];
    OsRng.fill_bytes(&mut id);
    id
}

const ENTRY_LABEL: &[u8] = b"hush/vault-entry/v1";

fn aad(id: &EntryId) -> Vec<u8> {
    let mut a = ENTRY_LABEL.to_vec();
    a.extend_from_slice(id);
    a
}

pub fn seal_entry(key: &SecretKey, id: &EntryId, entry: &Entry) -> Vec<u8> {
    let mut buf = Vec::new();
    ciborium::into_writer(entry, &mut buf).expect("serialising to a Vec cannot fail");
    let out = crypto::seal(key, &aad(id), &buf);
    buf.zeroize();
    out
}

pub fn open_entry(key: &SecretKey, id: &EntryId, blob: &[u8]) -> Result<Entry> {
    let mut pt = crypto::open(key, &aad(id), blob)?;
    let e = ciborium::from_reader(pt.as_slice()).map_err(|_| Error::Malformed);
    pt.zeroize();
    e
}

/// Parse the CSV exported by Apple Passwords (columns Title, URL, Username, Password, Notes, OTPAuth).
/// Other password managers' exports with the same core columns also work. Unknown columns are ignored.
pub fn import_csv(data: &[u8]) -> Result<Vec<Entry>> {
    let mut rdr = csv::ReaderBuilder::new().flexible(true).from_reader(data);
    let headers = rdr.headers().map_err(|e| Error::Csv(e.to_string()))?.clone();
    let col = |name: &str| headers.iter().position(|h| h.eq_ignore_ascii_case(name));
    let (title, url, user, pass, notes, otp) =
        (col("title"), col("url"), col("username"), col("password"), col("notes"), col("otpauth"));
    if pass.is_none() {
        return Err(Error::Csv("no Password column; is this a passwords export?".into()));
    }
    let mut out = Vec::new();
    for rec in rdr.records() {
        let rec = rec.map_err(|e| Error::Csv(e.to_string()))?;
        let get = |i: Option<usize>| i.and_then(|i| rec.get(i)).unwrap_or("").to_owned();
        let mut e = Entry { title: get(title), url: get(url), username: get(user), password: get(pass), notes: get(notes), otp: String::new(), wifi: None };
        // A setup Hush cannot read is kept in the notes rather than lost.
        let raw = get(otp);
        match totp::normalise(&raw, &e.title, &e.username) {
            Ok(u) => e.otp = u,
            Err(_) => e.notes = if e.notes.is_empty() { raw } else { format!("{}\n{raw}", e.notes) },
        }
        if !(e.title.is_empty() && e.url.is_empty() && e.username.is_empty() && e.password.is_empty()) {
            out.push(e);
        }
    }
    Ok(out)
}

const MAGIC: &[u8; 8] = b"HUSHEXP1";

fn export_key(passphrase: &str, salt: &[u8; 16]) -> Result<SecretKey> {
    let mut out = [0u8; 32];
    argon2::Argon2::default()
        .hash_password_into(passphrase.as_bytes(), salt, &mut out)
        .map_err(|_| Error::BadExport)?;
    let k = SecretKey::from_bytes(out);
    out.zeroize();
    Ok(k)
}

/// Passphrase-encrypted export of all entries: `MAGIC || salt || sealed(CBOR)`.
pub fn export_encrypted(entries: &[Entry], passphrase: &str) -> Result<Vec<u8>> {
    let mut salt = [0u8; 16];
    OsRng.fill_bytes(&mut salt);
    let key = export_key(passphrase, &salt)?;
    let mut buf = Vec::new();
    ciborium::into_writer(&entries, &mut buf).map_err(|_| Error::Malformed)?;
    let sealed = crypto::seal(&key, MAGIC, &buf);
    buf.zeroize();
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&salt);
    out.extend_from_slice(&sealed);
    Ok(out)
}

pub fn import_encrypted(data: &[u8], passphrase: &str) -> Result<Vec<Entry>> {
    if data.len() < MAGIC.len() + 16 || &data[..8] != MAGIC {
        return Err(Error::NotAnExport);
    }
    let salt: [u8; 16] = data[8..24].try_into().unwrap();
    let key = export_key(passphrase, &salt)?;
    let mut pt = crypto::open(&key, MAGIC, &data[24..]).map_err(|_| Error::BadExport)?;
    let e = ciborium::from_reader(pt.as_slice()).map_err(|_| Error::Malformed);
    pt.zeroize();
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(t: &str, p: &str) -> Entry {
        Entry { title: t.into(), url: "https://x.test".into(), username: "me".into(), password: p.into(), notes: "n".into(), otp: String::new(), wifi: None }
    }

    #[test]
    fn entry_roundtrip_and_id_binding() {
        let k = SecretKey::generate();
        let id = new_id();
        let blob = seal_entry(&k, &id, &e("a", "pw"));
        assert_eq!(open_entry(&k, &id, &blob).unwrap().password, "pw");
        assert!(open_entry(&k, &new_id(), &blob).is_err(), "ciphertext is bound to its entry id");
        assert!(open_entry(&SecretKey::generate(), &id, &blob).is_err());
    }

    #[test]
    fn imports_apple_passwords_csv() {
        let csv = "Title,URL,Username,Password,Notes,OTPAuth\n\
                   GitHub,https://github.com,me,\"p,w\"\"1\",\"two\nlines\",\n\
                   ,,,,,\n\
                   Bank,https://bank.test,acct,s3cret,,otpauth://totp/x?secret=JBSWY3DPEHPK3PXP\n\
                   Odd,https://odd.test,me,pw,,otpauth://hotp/x?secret=JBSWY3DP\n";
        let v = import_csv(csv.as_bytes()).unwrap();
        assert_eq!(v.len(), 3, "empty rows are skipped");
        assert_eq!(v[0].title, "GitHub");
        assert_eq!(v[0].password, "p,w\"1", "quoting and commas survive");
        assert_eq!(v[0].notes, "two\nlines");
        assert_eq!(v[1].username, "acct");
        assert!(v[1].otp.starts_with("otpauth://totp/Bank:x?secret=JBSWY3DPEHPK3PXP"), "{}", v[1].otp);
        assert_eq!(v[0].otp, "");
        assert_eq!((v[2].otp.as_str(), v[2].notes.as_str()), ("", "otpauth://hotp/x?secret=JBSWY3DP"), "unreadable setups land in notes");
    }

    #[test]
    fn csv_without_password_column_is_rejected() {
        assert!(import_csv(b"Title,URL\nx,y\n").is_err());
    }

    #[test]
    fn encrypted_export_roundtrip() {
        let v = vec![e("a", "one"), e("b", "two")];
        let blob = export_encrypted(&v, "correct horse").unwrap();
        assert!(!blob.windows(3).any(|w| w == b"one"), "no plaintext in the export");
        assert_eq!(import_encrypted(&blob, "correct horse").unwrap(), v);
        assert!(matches!(import_encrypted(&blob, "wrong"), Err(Error::BadExport)));
        assert!(matches!(import_encrypted(b"garbage-garbage-garbage-garbage", "x"), Err(Error::NotAnExport)));
    }
}
