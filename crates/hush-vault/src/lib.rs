//! Vault entries and their at-rest/at-sync encryption.
//!
//! An entry is encrypted under the vault key with its id as associated data, so a
//! ciphertext cannot be moved to another entry. The LWW log stores only ciphertext.

use hush_core::crypto::{self, SecretKey};
use hush_core::oplog::EntryId;
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

pub mod site;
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
    #[error("the passphrase must be at least {MIN_PASSPHRASE} characters")]
    WeakPassphrase,
}

/// The shortest passphrase an export accepts. The same rule as the apps; the engine enforces it so no client can skip it.
pub const MIN_PASSPHRASE: usize = 8;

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
    /// Extra labelled values, such as an access key ID and a secret access key. Entries written before this field
    /// existed decode with none; older apps ignore them (see [`Field`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
}

/// One extra value of an entry, under a label the user chose. A secret field is masked and handled like a password.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct Field {
    pub label: String,
    pub value: String,
    #[serde(default)]
    pub secret: bool,
}

impl std::fmt::Debug for Field {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Field").field("label", &self.label).field("secret", &self.secret).finish_non_exhaustive()
    }
}

/// The most extra fields one entry may hold, and the longest label.
pub const MAX_FIELDS: usize = 32;
pub const MAX_FIELD_LABEL: usize = 64;

/// Fields as they are stored: labels trimmed, rows with neither a label nor a value dropped. A value without a label,
/// a label that is too long, two fields with the same label, or too many fields are refused.
pub fn normalise_fields(fields: Vec<Field>) -> std::result::Result<Vec<Field>, String> {
    let mut out: Vec<Field> = Vec::new();
    for f in fields {
        let label = f.label.trim().to_owned();
        if label.is_empty() && f.value.is_empty() {
            continue;
        }
        if label.is_empty() {
            return Err("every field needs a label".into());
        }
        if label.chars().count() > MAX_FIELD_LABEL {
            return Err(format!("a field label can be at most {MAX_FIELD_LABEL} characters"));
        }
        if out.iter().any(|o| o.label.eq_ignore_ascii_case(&label)) {
            return Err(format!("two fields are labelled '{label}'"));
        }
        out.push(Field { label, value: f.value.clone(), secret: f.secret });
    }
    if out.len() > MAX_FIELDS {
        return Err(format!("an entry can have at most {MAX_FIELDS} fields"));
    }
    Ok(out)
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
        let mut e = Entry { title: get(title), url: get(url), username: get(user), password: get(pass), notes: get(notes), otp: String::new(), wifi: None, fields: Vec::new() };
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

const MAGIC_V1: &[u8; 8] = b"HUSHEXP1";
const MAGIC: &[u8; 8] = b"HUSHEXP2";

/// Key derivation settings, written into each export so they can be raised later without breaking old files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Kdf {
    m_kib: u32,
    t: u32,
    p: u32,
}

impl Kdf {
    /// 64 MiB, 3 passes: about a second on a phone, and far costlier to guess at than the library default.
    const CURRENT: Kdf = Kdf { m_kib: 64 * 1024, t: 3, p: 1 };
    /// What `HUSHEXP1` files used (the argon2 crate's defaults).
    const V1: Kdf = Kdf { m_kib: 19 * 1024, t: 2, p: 1 };

    fn bytes(&self) -> [u8; 12] {
        let mut b = [0u8; 12];
        b[..4].copy_from_slice(&self.m_kib.to_le_bytes());
        b[4..8].copy_from_slice(&self.t.to_le_bytes());
        b[8..].copy_from_slice(&self.p.to_le_bytes());
        b
    }

    fn parse(b: &[u8]) -> Result<Kdf> {
        let n = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let k = Kdf { m_kib: n(0), t: n(4), p: n(8) };
        // A file asking for absurd work is refused rather than allowed to exhaust memory or hang.
        if !(8 * 1024..=1024 * 1024).contains(&k.m_kib) || !(1..=16).contains(&k.t) || !(1..=8).contains(&k.p) {
            return Err(Error::NotAnExport);
        }
        Ok(k)
    }

    fn key(&self, passphrase: &str, salt: &[u8; 16]) -> Result<SecretKey> {
        let params = argon2::Params::new(self.m_kib, self.t, self.p, Some(32)).map_err(|_| Error::BadExport)?;
        let mut out = [0u8; 32];
        argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
            .hash_password_into(passphrase.as_bytes(), salt, &mut out)
            .map_err(|_| Error::BadExport)?;
        let k = SecretKey::from_bytes(out);
        out.zeroize();
        Ok(k)
    }
}

/// Whether a passphrase is long enough for an export. Counted in characters, not bytes.
pub fn check_passphrase(passphrase: &str) -> Result<()> {
    if passphrase.chars().count() < MIN_PASSPHRASE {
        return Err(Error::WeakPassphrase);
    }
    Ok(())
}

/// Passphrase-encrypted export of all entries: `MAGIC || kdf(m_kib, t, p as u32 LE) || salt || sealed(CBOR)`, with the
/// header as associated data.
pub fn export_encrypted(entries: &[Entry], passphrase: &str) -> Result<Vec<u8>> {
    check_passphrase(passphrase)?;
    let mut salt = [0u8; 16];
    OsRng.fill_bytes(&mut salt);
    let kdf = Kdf::CURRENT;
    let key = kdf.key(passphrase, &salt)?;
    let mut header = MAGIC.to_vec();
    header.extend_from_slice(&kdf.bytes());
    header.extend_from_slice(&salt);
    let mut buf = Vec::new();
    ciborium::into_writer(&entries, &mut buf).map_err(|_| Error::Malformed)?;
    let sealed = crypto::seal(&key, &header, &buf);
    buf.zeroize();
    let mut out = header;
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// Reads exports in either format. The passphrase rule is not applied here, so older files with short passphrases
/// still open.
pub fn import_encrypted(data: &[u8], passphrase: &str) -> Result<Vec<Entry>> {
    let (key, ad, body) = if data.len() >= 24 && &data[..8] == MAGIC_V1 {
        let salt: [u8; 16] = data[8..24].try_into().unwrap();
        (Kdf::V1.key(passphrase, &salt)?, &MAGIC_V1[..], &data[24..])
    } else if data.len() >= 36 && &data[..8] == MAGIC {
        let kdf = Kdf::parse(&data[8..20])?;
        let salt: [u8; 16] = data[20..36].try_into().unwrap();
        (kdf.key(passphrase, &salt)?, &data[..36], &data[36..])
    } else {
        return Err(Error::NotAnExport);
    };
    let mut pt = crypto::open(&key, ad, body).map_err(|_| Error::BadExport)?;
    let e = ciborium::from_reader(pt.as_slice()).map_err(|_| Error::Malformed);
    pt.zeroize();
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(t: &str, p: &str) -> Entry {
        Entry { title: t.into(), url: "https://x.test".into(), username: "me".into(), password: p.into(), notes: "n".into(), otp: String::new(), wifi: None, fields: Vec::new() }
    }

    fn field(label: &str, value: &str, secret: bool) -> Field {
        Field { label: label.into(), value: value.into(), secret }
    }

    #[test]
    fn fields_roundtrip_and_stay_compatible() {
        let k = SecretKey::generate();
        let id = new_id();
        let mut s3 = e("S3", "");
        s3.fields = vec![field("Access key ID", "AKIAEXAMPLE", false), field("Secret access key", "wJalrEXAMPLE", true)];
        let blob = seal_entry(&k, &id, &s3);
        assert_eq!(open_entry(&k, &id, &blob).unwrap(), s3);

        // An entry from before fields existed reads with none.
        let old = seal_entry(&k, &id, &e("old", "pw"));
        assert!(open_entry(&k, &id, &old).unwrap().fields.is_empty());

        // An older app's Entry (no fields member) still reads an entry that has them.
        #[derive(Deserialize)]
        #[allow(dead_code)]
        struct OldEntry { title: String, url: String, username: String, password: String, notes: String }
        let mut buf = Vec::new();
        ciborium::into_writer(&s3, &mut buf).unwrap();
        let o: OldEntry = ciborium::from_reader(buf.as_slice()).unwrap();
        assert_eq!(o.title, "S3");
    }

    #[test]
    fn fields_are_normalised() {
        let got = normalise_fields(vec![field("  Access key ID ", "A", false), field("", "", true), field("Secret", "S", true)]).unwrap();
        assert_eq!(got, vec![field("Access key ID", "A", false), field("Secret", "S", true)]);
        assert!(normalise_fields(vec![field("", "value", false)]).is_err());
        assert!(normalise_fields(vec![field("Key", "a", false), field("key", "b", false)]).is_err());
        assert!(normalise_fields(vec![field(&"x".repeat(MAX_FIELD_LABEL + 1), "a", false)]).is_err());
        assert!(normalise_fields((0..=MAX_FIELDS).map(|i| field(&format!("f{i}"), "v", false)).collect()).is_err());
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

    #[test]
    fn short_passphrases_are_refused_by_the_engine() {
        assert!(matches!(export_encrypted(&[], ""), Err(Error::WeakPassphrase)));
        assert!(matches!(export_encrypted(&[], "seven77"), Err(Error::WeakPassphrase)));
        assert!(export_encrypted(&[], "zażółćgę").is_ok(), "counted in characters, not bytes");
    }

    #[test]
    fn the_settings_are_in_the_header_and_bound_to_it() {
        let v = vec![e("a", "one")];
        let blob = export_encrypted(&v, "correct horse").unwrap();
        assert_eq!(&blob[..8], MAGIC);
        assert_eq!(Kdf::parse(&blob[8..20]).unwrap(), Kdf::CURRENT);
        // Lowering the cost in the header breaks the seal instead of making guessing cheaper.
        let mut weaker = blob.clone();
        weaker[8..12].copy_from_slice(&(8 * 1024u32).to_le_bytes());
        assert!(import_encrypted(&weaker, "correct horse").is_err());
        // Absurd settings are refused before any work is done.
        let mut huge = blob;
        huge[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(import_encrypted(&huge, "correct horse"), Err(Error::NotAnExport)));
    }

    #[test]
    fn older_exports_still_open() {
        let v = vec![e("a", "one")];
        let salt = [7u8; 16];
        let key = Kdf::V1.key("pw", &salt).unwrap();
        let mut buf = Vec::new();
        ciborium::into_writer(&v, &mut buf).unwrap();
        let mut old = MAGIC_V1.to_vec();
        old.extend_from_slice(&salt);
        old.extend_from_slice(&crypto::seal(&key, MAGIC_V1, &buf));
        assert_eq!(import_encrypted(&old, "pw").unwrap(), v, "a short passphrase on an old file still opens it");
    }
}
