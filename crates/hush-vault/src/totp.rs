//! One-time codes (TOTP, RFC 6238) for a login.
//!
//! The setup secret is stored on the entry as an `otpauth://totp/...` URI, the form QR codes and exports use. A
//! bare base32 secret (what sites show under "can't scan the code?") is accepted and turned into one. Codes are
//! computed on the device from the clock; nothing about a code is ever stored or synced.

use data_encoding::BASE32_NOPAD;
use hmac::{Hmac, Mac};
use zeroize::Zeroizing;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TotpError {
    #[error("not a one-time code setup: paste the otpauth:// link or the secret the site shows")]
    Unrecognised,
    #[error("the secret is not valid base32")]
    BadSecret,
    #[error("only time-based codes (totp) are supported")]
    NotTotp,
    #[error("unsupported algorithm {0}")]
    Algorithm(String),
    #[error("unsupported number of digits {0}")]
    Digits(u32),
    #[error("unsupported period {0}")]
    Period(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Algorithm { Sha1, Sha256, Sha512 }

impl Algorithm {
    fn name(self) -> &'static str { match self { Self::Sha1 => "SHA1", Self::Sha256 => "SHA256", Self::Sha512 => "SHA512" } }
}

/// A parsed setup. The secret is wiped on drop.
#[derive(Clone)]
pub struct Totp {
    secret: Zeroizing<Vec<u8>>,
    pub algorithm: Algorithm,
    pub digits: u32,
    pub period: u64,
    pub issuer: String,
    pub account: String,
}

impl std::fmt::Debug for Totp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Totp").field("issuer", &self.issuer).field("account", &self.account).finish_non_exhaustive()
    }
}

/// A code and how long it stays valid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Code {
    pub code: String,
    pub period: u64,
    /// Seconds until the next code.
    pub remaining: u64,
}

fn decode_secret(s: &str) -> Result<Vec<u8>, TotpError> {
    let clean: String = s.chars().filter(|c| !c.is_whitespace() && *c != '-' && *c != '=').collect::<String>().to_ascii_uppercase();
    if clean.is_empty() { return Err(TotpError::BadSecret); }
    BASE32_NOPAD.decode(clean.as_bytes()).map_err(|_| TotpError::BadSecret)
}

fn pct(s: &str) -> String { percent_encoding::percent_decode_str(s).decode_utf8_lossy().into_owned() }

impl Totp {
    /// An `otpauth://totp/...` URI, or a bare base32 secret (spaces and dashes allowed).
    pub fn parse(input: &str) -> Result<Self, TotpError> {
        let s = input.trim();
        let lower = s.to_ascii_lowercase();
        if lower.starts_with("otpauth://") {
            let rest = &s["otpauth://".len()..];
            let (kind, rest) = rest.split_once('/').ok_or(TotpError::Unrecognised)?;
            if !kind.eq_ignore_ascii_case("totp") { return Err(TotpError::NotTotp); }
            let (label, query) = rest.split_once('?').unwrap_or((rest, ""));
            let label = pct(label);
            let (mut issuer, account) = match label.split_once(':') {
                Some((i, a)) => (i.trim().to_owned(), a.trim().to_owned()),
                None => (String::new(), label.trim().to_owned()),
            };
            let mut t = Totp { secret: Zeroizing::new(Vec::new()), algorithm: Algorithm::Sha1, digits: 6, period: 30, issuer: String::new(), account };
            let mut secret = None;
            for pair in query.split('&').filter(|p| !p.is_empty()) {
                let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
                let v = pct(v);
                match k.to_ascii_lowercase().as_str() {
                    "secret" => secret = Some(decode_secret(&v)?),
                    "issuer" => issuer = v,
                    "algorithm" => t.algorithm = match v.to_ascii_uppercase().as_str() {
                        "SHA1" => Algorithm::Sha1, "SHA256" => Algorithm::Sha256, "SHA512" => Algorithm::Sha512,
                        _ => return Err(TotpError::Algorithm(v)),
                    },
                    "digits" => {
                        let d: u32 = v.parse().map_err(|_| TotpError::Digits(0))?;
                        if !(6..=10).contains(&d) { return Err(TotpError::Digits(d)); }
                        t.digits = d;
                    }
                    "period" => {
                        let p: u64 = v.parse().map_err(|_| TotpError::Period(0))?;
                        if !(1..=3600).contains(&p) { return Err(TotpError::Period(p)); }
                        t.period = p;
                    }
                    _ => {}
                }
            }
            t.secret = Zeroizing::new(secret.ok_or(TotpError::BadSecret)?);
            t.issuer = issuer;
            Ok(t)
        } else if s.contains("://") {
            Err(TotpError::Unrecognised)
        } else {
            Ok(Totp { secret: Zeroizing::new(decode_secret(s)?), algorithm: Algorithm::Sha1, digits: 6, period: 30, issuer: String::new(), account: String::new() })
        }
    }

    /// The canonical form stored on the entry. `issuer` / `account` fill in a label the input did not have.
    pub fn uri(&self, issuer: &str, account: &str) -> String {
        use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
        let iss = if self.issuer.is_empty() { issuer } else { &self.issuer };
        let acc = if self.account.is_empty() { account } else { &self.account };
        let enc = |s: &str| utf8_percent_encode(s, NON_ALPHANUMERIC).to_string();
        let label = match (iss.is_empty(), acc.is_empty()) {
            (false, false) => format!("{}:{}", enc(iss), enc(acc)),
            (false, true) => enc(iss),
            _ => enc(acc),
        };
        let mut u = format!("otpauth://totp/{label}?secret={}", BASE32_NOPAD.encode(&self.secret));
        if !iss.is_empty() { u += &format!("&issuer={}", enc(iss)); }
        u += &format!("&algorithm={}&digits={}&period={}", self.algorithm.name(), self.digits, self.period);
        u
    }

    /// The code for a moment (Unix seconds).
    pub fn code_at(&self, unix: u64) -> Code {
        let counter = unix / self.period;
        let msg = counter.to_be_bytes();
        let mac: Vec<u8> = match self.algorithm {
            Algorithm::Sha1 => hmac_bytes::<Hmac<sha1::Sha1>>(&self.secret, &msg),
            Algorithm::Sha256 => hmac_bytes::<Hmac<sha2::Sha256>>(&self.secret, &msg),
            Algorithm::Sha512 => hmac_bytes::<Hmac<sha2::Sha512>>(&self.secret, &msg),
        };
        let off = (mac[mac.len() - 1] & 0x0f) as usize;
        let bin = u32::from_be_bytes([mac[off] & 0x7f, mac[off + 1], mac[off + 2], mac[off + 3]]) as u64;
        let code = bin % 10u64.pow(self.digits);
        Code { code: format!("{code:0width$}", width = self.digits as usize), period: self.period, remaining: self.period - unix % self.period }
    }

    pub fn code_now(&self) -> Code {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        self.code_at(now)
    }
}

fn hmac_bytes<M: Mac + hmac::digest::KeyInit>(key: &[u8], msg: &[u8]) -> Vec<u8> {
    let mut m = <M as hmac::digest::KeyInit>::new_from_slice(key).expect("HMAC takes any key length");
    m.update(msg);
    m.finalize().into_bytes().to_vec()
}

/// Turn what the user pasted (or an importer found) into the stored URI, filling a missing label from the login.
pub fn normalise(input: &str, issuer: &str, account: &str) -> Result<String, TotpError> {
    if input.trim().is_empty() { return Ok(String::new()); }
    Ok(Totp::parse(input)?.uri(issuer, account))
}

#[cfg(test)]
mod tests {
    use super::*;

    // RFC 6238 appendix B: the seed "12345678901234567890" (longer for SHA-256/512), 8 digits, 30 s.
    fn rfc(alg: &str, seed: &[u8]) -> Totp {
        Totp::parse(&format!("otpauth://totp/x?secret={}&algorithm={alg}&digits=8", BASE32_NOPAD.encode(seed))).unwrap()
    }

    #[test]
    fn rfc6238_vectors() {
        let s1 = rfc("SHA1", b"12345678901234567890");
        let s256 = rfc("SHA256", b"12345678901234567890123456789012");
        let s512 = rfc("SHA512", b"1234567890123456789012345678901234567890123456789012345678901234");
        for (t, a, b, c) in [
            (59u64, "94287082", "46119246", "90693936"),
            (1111111109, "07081804", "68084774", "25091201"),
            (1111111111, "14050471", "67062674", "99943326"),
            (1234567890, "89005924", "91819424", "93441116"),
            (2000000000, "69279037", "90698825", "38618901"),
            (20000000000, "65353130", "77737706", "47863826"),
        ] {
            assert_eq!(s1.code_at(t).code, a, "SHA1 at {t}");
            assert_eq!(s256.code_at(t).code, b, "SHA256 at {t}");
            assert_eq!(s512.code_at(t).code, c, "SHA512 at {t}");
        }
    }

    #[test]
    fn remaining_counts_down_within_the_period() {
        let t = Totp::parse("JBSWY3DPEHPK3PXP").unwrap();
        assert_eq!(t.code_at(60).remaining, 30);
        assert_eq!(t.code_at(89).remaining, 1);
        assert_eq!(t.code_at(60).code.len(), 6);
    }

    #[test]
    fn bare_secrets_accept_spaces_dashes_and_lower_case() {
        let a = Totp::parse("JBSW Y3DP EHPK 3PXP").unwrap().code_at(1000).code;
        assert_eq!(Totp::parse("jbsw-y3dp-ehpk-3pxp").unwrap().code_at(1000).code, a);
        assert_eq!(Totp::parse("JBSWY3DPEHPK3PXP====").unwrap().code_at(1000).code, a);
    }

    #[test]
    fn uri_round_trips_and_keeps_the_label() {
        let u = "otpauth://totp/Example%20Co:alex%40example.com?secret=JBSWY3DPEHPK3PXP&issuer=Example%20Co&period=60&digits=8&algorithm=SHA256";
        let t = Totp::parse(u).unwrap();
        assert_eq!((t.issuer.as_str(), t.account.as_str(), t.digits, t.period, t.algorithm), ("Example Co", "alex@example.com", 8, 60, Algorithm::Sha256));
        let again = Totp::parse(&t.uri("", "")).unwrap();
        assert_eq!(again.code_at(123456).code, t.code_at(123456).code);
        assert_eq!(again.issuer, "Example Co");
    }

    #[test]
    fn a_bare_secret_takes_its_label_from_the_login() {
        let u = normalise("JBSWY3DPEHPK3PXP", "GitHub", "alex").unwrap();
        assert!(u.starts_with("otpauth://totp/GitHub:alex?secret=JBSWY3DPEHPK3PXP&issuer=GitHub"), "{u}");
        assert_eq!(normalise("  ", "a", "b").unwrap(), "");
    }

    #[test]
    fn rejects_what_is_not_a_totp_setup() {
        assert_eq!(Totp::parse("otpauth://hotp/x?secret=JBSWY3DP&counter=1").unwrap_err(), TotpError::NotTotp);
        assert_eq!(Totp::parse("https://example.com").unwrap_err(), TotpError::Unrecognised);
        assert_eq!(Totp::parse("not base32!").unwrap_err(), TotpError::BadSecret);
        assert_eq!(Totp::parse("otpauth://totp/x?issuer=a").unwrap_err(), TotpError::BadSecret);
        assert!(matches!(Totp::parse("otpauth://totp/x?secret=JBSWY3DP&digits=4"), Err(TotpError::Digits(4))));
    }
}
