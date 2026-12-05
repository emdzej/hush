//! Wi-Fi networks as vault entries, and the `WIFI:` QR format every phone camera understands
//! (`WIFI:T:WPA;S:<ssid>;P:<password>;H:true;;`, the ZXing "wifi network config" convention).
//!
//! A Wi-Fi entry is an [`crate::Entry`] with `wifi` set: the network's name is `wifi.ssid` (the entry's title is
//! only a label, the SSID by default) and its password is the entry's `password`.

use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Zeroize)]
pub struct Wifi {
    pub ssid: String,
    #[serde(default)]
    #[zeroize(skip)]
    pub security: Security,
    /// The network does not broadcast its name; joining has to ask for it by name.
    #[serde(default)]
    pub hidden: bool,
}

/// How the network is secured, as far as joining needs to know. WPA covers WPA/WPA2/WPA3 personal: every
/// platform's join API and the QR format treat them alike.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Security {
    #[default]
    Wpa,
    Wep,
    /// An open network: no password.
    None,
}

impl Security {
    pub fn as_str(self) -> &'static str {
        match self {
            Security::Wpa => "wpa",
            Security::Wep => "wep",
            Security::None => "none",
        }
    }
    /// "wpa", "wpa2", "wpa3", "sae", "wep", "none", "nopass", "open" (any case); empty is WPA.
    pub fn parse(s: &str) -> Option<Security> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "wpa" | "wpa2" | "wpa3" | "sae" | "wpa/wpa2" | "wpa2/wpa3" => Some(Security::Wpa),
            "wep" => Some(Security::Wep),
            "none" | "nopass" | "open" => Some(Security::None),
            _ => None,
        }
    }
}

/// The longest SSID: 32 bytes (IEEE 802.11).
pub const MAX_SSID: usize = 32;

/// Check a network before it is stored: a name of 1–32 bytes, a password unless the network is open, and one
/// WPA accepts (8–63 characters, or 64 hex digits).
pub fn validate(w: &Wifi, password: &str) -> Result<(), String> {
    if w.ssid.is_empty() || w.ssid.len() > MAX_SSID {
        return Err(format!("the network name must be 1 to {MAX_SSID} bytes"));
    }
    match w.security {
        Security::None if !password.is_empty() => Err("an open network has no password".into()),
        Security::None => Ok(()),
        Security::Wpa => {
            let hex64 = password.len() == 64 && password.bytes().all(|b| b.is_ascii_hexdigit());
            if (8..=63).contains(&password.chars().count()) || hex64 {
                Ok(())
            } else {
                Err("a WPA password has 8 to 63 characters".into())
            }
        }
        Security::Wep if password.is_empty() => Err("a WEP network needs its password".into()),
        Security::Wep => Ok(()),
    }
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '\\' | ';' | ',' | ':' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The text to put in a QR code so a phone's camera offers to join the network.
pub fn qr_payload(w: &Wifi, password: &str) -> String {
    let mut s = String::from("WIFI:");
    match w.security {
        Security::Wpa => s.push_str("T:WPA;"),
        Security::Wep => s.push_str("T:WEP;"),
        Security::None => s.push_str("T:nopass;"),
    }
    s.push_str("S:");
    s.push_str(&escape(&w.ssid));
    s.push(';');
    if w.security != Security::None {
        s.push_str("P:");
        s.push_str(&escape(password));
        s.push(';');
    }
    if w.hidden {
        s.push_str("H:true;");
    }
    s.push(';');
    s
}

/// Read a scanned `WIFI:` code: the network and its password. None when the text is not one.
pub fn parse_qr(text: &str) -> Option<(Wifi, String)> {
    let body = text.trim().strip_prefix("WIFI:").or_else(|| text.trim().strip_prefix("wifi:"))?;
    let (mut ssid, mut pass, mut sec, mut hidden) = (None, String::new(), None, false);
    let mut chars = body.chars().peekable();
    loop {
        // key up to ':'
        let mut key = String::new();
        for c in chars.by_ref() {
            if c == ':' {
                break;
            }
            key.push(c);
        }
        if key.is_empty() {
            break;
        }
        let mut val = String::new();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    if let Some(n) = chars.next() {
                        val.push(n);
                    }
                }
                ';' => break,
                _ => val.push(c),
            }
        }
        match key.as_str() {
            "S" => ssid = Some(val),
            "P" => pass = val,
            "T" => sec = Some(Security::parse(&val)?),
            "H" => hidden = val.eq_ignore_ascii_case("true"),
            _ => {} // e.g. WPA2-EAP fields: not ours to keep
        }
        if chars.peek() == Some(&';') || chars.peek().is_none() {
            break;
        }
    }
    let ssid = ssid.filter(|s| !s.is_empty())?;
    let security = sec.unwrap_or(if pass.is_empty() { Security::None } else { Security::Wpa });
    let pass = if security == Security::None { String::new() } else { pass };
    Some((Wifi { ssid, security, hidden }, pass))
}

/// A QR code for `text` as a square of modules, row by row (true = dark), without the quiet zone.
///
/// Always one byte-mode segment, with a UTF-8 ECI marker when the text is not plain ASCII: left to choose,
/// the encoder may split non-ASCII text into Kanji segments, which ZXing (Android) refuses and zbar reads as
/// Shift-JIS ("Café" came out as "Caf矇").
pub fn qr_modules(text: &str) -> Option<(usize, Vec<bool>)> {
    use qrcode::{bits::Bits, EcLevel, Version};
    let ec = EcLevel::M;
    let code = (1..=40).find_map(|v| {
        let mut b = Bits::new(Version::Normal(v));
        if !text.is_ascii() {
            b.push_eci_designator(26).ok()?; // 26 = UTF-8
        }
        b.push_byte_data(text.as_bytes()).ok()?;
        b.push_terminator(ec).ok()?;
        qrcode::QrCode::with_bits(b, ec).ok()
    })?;
    let w = code.width();
    Some((w, code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(ssid: &str, security: Security, hidden: bool) -> Wifi {
        Wifi { ssid: ssid.into(), security, hidden }
    }

    #[test]
    fn payload_escapes_and_round_trips() {
        let w = net(r#"Café;"5G",1:2\x"#, Security::Wpa, true);
        let p = qr_payload(&w, "pa;ss:wo,rd\\");
        assert_eq!(p, r#"WIFI:T:WPA;S:Café\;\"5G\"\,1\:2\\x;P:pa\;ss\:wo\,rd\\;H:true;;"#);
        assert_eq!(parse_qr(&p), Some((w, "pa;ss:wo,rd\\".into())));
    }

    #[test]
    fn open_networks_carry_no_password() {
        let w = net("Library", Security::None, false);
        assert_eq!(qr_payload(&w, ""), "WIFI:T:nopass;S:Library;;");
        assert_eq!(parse_qr("WIFI:S:Library;;"), Some((w, String::new())));
    }

    #[test]
    fn reads_codes_from_other_apps() {
        // Field order varies, and Android writes WPA2-EAP extras we do not keep.
        let (w, p) = parse_qr("WIFI:S:Home;T:WPA;P:hunter22;;").unwrap();
        assert_eq!((w.ssid.as_str(), w.security, w.hidden, p.as_str()), ("Home", Security::Wpa, false, "hunter22"));
        assert_eq!(parse_qr("WIFI:T:SAE;S:New;P:12345678;H:false;;").unwrap().0.security, Security::Wpa);
        assert!(parse_qr("https://example.com").is_none());
        assert!(parse_qr("WIFI:T:WPA;P:x;;").is_none(), "no network name");
    }

    #[test]
    fn validation_matches_what_joining_accepts() {
        assert!(validate(&net("Home", Security::Wpa, false), "12345678").is_ok());
        assert!(validate(&net("Home", Security::Wpa, false), "short").is_err());
        assert!(validate(&net("Home", Security::Wpa, false), &"a".repeat(64)).is_ok(), "64 hex digits is a raw key");
        assert!(validate(&net("Home", Security::Wpa, false), &"z".repeat(64)).is_err());
        assert!(validate(&net("", Security::Wpa, false), "12345678").is_err());
        assert!(validate(&net(&"x".repeat(33), Security::Wpa, false), "12345678").is_err());
        assert!(validate(&net("Open", Security::None, false), "").is_ok());
        assert!(validate(&net("Open", Security::None, false), "x").is_err());
    }

    #[test]
    fn qr_is_square_and_has_finder_patterns() {
        let (w, m) = qr_modules("WIFI:T:WPA;S:Home;P:hunter22;;").unwrap();
        assert_eq!(m.len(), w * w);
        assert!(m[0] && m[6] && m[6 * w] && !m[w + 1], "top-left finder: dark border, light ring");
    }
}
